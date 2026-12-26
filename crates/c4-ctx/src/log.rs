//! The one log: the last 20,000 things that happened, in memory, and a file on this computer.
//!
//! It holds clicks, ops with their time and result, controller calls and events, session changes,
//! what an AI did, panics and every error shown to the user. Entries that belong together have
//! the same `cause`: the click (or AI call) that started them.
//!
//! Passwords, tokens, keys and certificates never get in: [`Log::push`] is the only way in, and it
//! takes them out first.
//!
//! Other crates just use `tracing`; [`install`] brings that in. [`cause`] is per thread, and goes
//! along with an op through its tracing span.

use chrono::{DateTime, Local};
use std::cell::Cell;
use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, LazyLock, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub use c4_core::redact::{is_secret, json as redact_json, people as redact_people, text as redact, HIDDEN};

/// How bad it is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    /// From its name; `None` when it is not one.
    pub fn parse(s: &str) -> Option<Level> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "debug" | "all" => Level::Debug,
            "info" => Level::Info,
            "warn" | "warning" => Level::Warn,
            "error" => Level::Error,
            _ => return None,
        })
    }
}

/// Where an entry comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Clicks, what was shown to the user.
    Ui,
    /// An op of an area crate.
    Op,
    /// Calls to and events from the controller.
    Director,
    /// Something an AI did.
    Mcp,
    /// The program itself: session, settings, panics.
    App,
}

impl Source {
    /// From its name; `None` when it is not one.
    pub fn parse(s: &str) -> Option<Source> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "ui" => Source::Ui,
            "op" | "api" => Source::Op,
            "director" | "controller" => Source::Director,
            "mcp" | "ai" => Source::Mcp,
            "app" => Source::App,
            _ => return None,
        })
    }
}

/// One line of the log.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Entry {
    /// Number, counting up. Set by [`Log::push`].
    pub seq: u64,
    /// Milliseconds since 1970. Set by [`Log::push`].
    pub ms: u64,
    /// How bad it is.
    pub level: Level,
    /// Where it comes from.
    pub source: Source,
    /// The area it belongs to, or empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub area: String,
    /// The op, the Director method or event, or the kind of click.
    pub op: String,
    /// Milliseconds it took.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub took: Option<u32>,
    /// What happened, without secrets.
    pub text: String,
    /// The click (or AI call) that led here. 0: none.
    #[serde(skip_serializing_if = "is_zero")]
    pub cause: u64,
    /// The same thing this many times in a row.
    #[serde(skip_serializing_if = "is_one")]
    pub count: u32,
}
fn is_zero(n: &u64) -> bool {
    *n == 0
}
fn is_one(n: &u32) -> bool {
    *n == 1
}

impl Entry {
    /// An entry with the cause of this thread. Number and time are set when it is pushed.
    pub fn new(level: Level, source: Source, op: &str, text: &str) -> Entry {
        Entry {
            seq: 0,
            ms: 0,
            level,
            source,
            area: String::new(),
            op: op.into(),
            took: None,
            text: text.into(),
            cause: cause(),
            count: 1,
        }
    }
    /// Say which area it belongs to.
    pub fn area(mut self, a: &str) -> Self {
        self.area = a.into();
        self
    }
    /// One line, as in the file.
    pub fn line(&self) -> String {
        let t = DateTime::from_timestamp_millis(self.ms as i64)
            .unwrap_or_default()
            .with_timezone(&Local);
        format!(
            "{} {:5} {:8} #{} <{} {}{}{} {}{}",
            t.format("%Y-%m-%d %H:%M:%S%.3f"),
            format!("{:?}", self.level),
            format!("{:?}", self.source),
            self.seq,
            self.cause,
            self.area,
            if self.area.is_empty() { "" } else { "/" },
            self.op,
            self.text.replace('\n', " "),
            self.took.map(|t| format!(" ({t} ms)")).unwrap_or_default()
        )
    }
}

/// What to look for. Empty fields match everything.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    /// Only entries after this number.
    pub since: u64,
    /// This bad or worse.
    pub level: Option<Level>,
    /// Only from here.
    pub source: Option<Source>,
    /// Only of this area.
    pub area: String,
    /// Only with these words in the op or the text.
    pub text: String,
}

impl Filter {
    fn hit(&self, e: &Entry, text_lower: &str) -> bool {
        self.level.is_none_or(|l| e.level >= l)
            && self.source.is_none_or(|s| e.source == s)
            && (self.area.is_empty() || e.area == self.area)
            && (text_lower.is_empty() || format!("{} {}", e.op, e.text).to_lowercase().contains(text_lower))
    }
}

/// Errors of one kind, for [`Log::errors`].
#[derive(Clone, Debug, serde::Serialize)]
pub struct ErrorGroup {
    /// How often.
    pub count: u32,
    /// The newest one.
    pub last: Entry,
    /// What led to the newest one: the click or AI call, and the ops with the same cause.
    pub led_by: Vec<Entry>,
}

/// How many entries are kept in memory.
pub const KEEP: usize = 20_000;
type Watcher = Arc<dyn Fn() + Send + Sync>;

/// The log itself. There is one, [`log()`]; tests make their own.
#[derive(Default)]
pub struct Log {
    ring: Mutex<VecDeque<Entry>>,
    seq: AtomicU64,
    file: OnceLock<mpsc::Sender<String>>,
    watch: Mutex<Vec<Watcher>>,
    added: tokio::sync::Notify,
}

static LOG: LazyLock<Log> = LazyLock::new(Log::default);
/// The log of the program.
pub fn log() -> &'static Log {
    &LOG
}

impl Log {
    /// Add an entry. Secrets and mail addresses are taken out here, whoever calls. Returns its number.
    pub fn push(&self, mut e: Entry) -> u64 {
        e.text = redact_people(&redact(&e.text));
        if e.text.len() > 2000 {
            let mut n = 2000;
            while !e.text.is_char_boundary(n) {
                n -= 1;
            }
            e.text.truncate(n);
            e.text.push_str(" ...");
        }
        e.ms = now_ms();
        let mut ring = self.ring.lock().unwrap();
        e.seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let seq = e.seq;
        // The same event over and over counts up instead of pushing everything else out.
        let same = |l: &Entry| {
            l.source == Source::Director && l.op == e.op && l.text == e.text && l.cause == e.cause && l.took == e.took
        };
        match ring.back_mut() {
            Some(l) if e.source == Source::Director && same(l) => {
                l.count += 1;
                l.ms = e.ms;
                l.seq = seq;
            }
            _ => {
                if e.level > Level::Debug {
                    if let Some(f) = self.file.get() {
                        let _ = f.send(e.line());
                    }
                }
                ring.push_back(e);
                if ring.len() > KEEP {
                    ring.pop_front();
                }
            }
        }
        drop(ring);
        self.added.notify_waiters();
        let watchers = self.watch.lock().unwrap().clone();
        for w in watchers {
            w();
        }
        seq
    }

    /// The newest `limit` entries that match, oldest first.
    pub fn find(&self, f: &Filter, limit: usize) -> Vec<Entry> {
        let text = f.text.to_lowercase();
        let ring = self.ring.lock().unwrap();
        let mut out: Vec<Entry> = ring
            .iter()
            .rev()
            .take_while(|e| e.seq > f.since)
            .filter(|e| f.hit(e, &text))
            .take(limit)
            .cloned()
            .collect();
        out.reverse();
        out
    }

    /// Wait until something after `f.since` matches, at most `wait` long.
    pub async fn follow(&self, f: &Filter, limit: usize, wait: std::time::Duration) -> Vec<Entry> {
        let end = tokio::time::Instant::now() + wait;
        loop {
            let more = self.added.notified();
            tokio::pin!(more);
            more.as_mut().enable();
            let hits = self.find(f, limit);
            if !hits.is_empty() || tokio::time::timeout_at(end, more).await.is_err() {
                return hits;
            }
        }
    }

    /// Warnings and errors, the same ones together, the most recent kind first, each with what
    /// led to it.
    pub fn errors(&self, f: &Filter, limit: usize) -> Vec<ErrorGroup> {
        let text = f.text.to_lowercase();
        let ring = self.ring.lock().unwrap();
        let worst = f.level.unwrap_or(Level::Warn).max(Level::Warn);
        let mut out: Vec<(String, ErrorGroup)> = Vec::new();
        for e in ring.iter().rev().take_while(|e| e.seq > f.since) {
            if e.level < worst || !f.hit(e, &text) {
                continue;
            }
            // Numbers differ from case to case; the kind of error does not.
            let head: String = e
                .text
                .chars()
                .take(120)
                .map(|c| if c.is_ascii_digit() { '#' } else { c })
                .collect();
            let key = format!("{:?}|{}|{}|{head}", e.source, e.area, e.op);
            let room = out.len() < limit;
            match out.iter_mut().find(|(k, _)| *k == key) {
                Some((_, g)) => g.count += e.count,
                None if room => out.push((
                    key,
                    ErrorGroup {
                        count: e.count,
                        last: e.clone(),
                        led_by: Vec::new(),
                    },
                )),
                None => {}
            }
        }
        for (_, g) in &mut out {
            if g.last.cause == 0 {
                continue;
            }
            g.led_by = ring
                .iter()
                .filter(|e| e.cause == g.last.cause && e.seq < g.last.seq && e.source != Source::Director)
                .take(8)
                .cloned()
                .collect();
        }
        out.into_iter().map(|(_, g)| g).collect()
    }

    /// The number of the last entry. Remember it, and ask for what came after.
    pub fn last(&self) -> u64 {
        self.seq.load(Ordering::Relaxed)
    }

    /// Call this whenever something is added (wake the log window). It must be quick.
    pub fn watch(&self, f: impl Fn() + Send + Sync + 'static) {
        self.watch.lock().unwrap().push(Arc::new(f));
    }

    /// Also write to `composer.log` in this folder, everything from [`Level::Info`] up. Five
    /// files of 8 MB are kept, readable by this user only.
    pub fn to_file(&self, dir: PathBuf) -> std::io::Result<()> {
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("composer.log");
        let open = |path: &std::path::Path| {
            let mut o = std::fs::OpenOptions::new();
            o.create(true).append(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
            o.open(path)
        };
        let mut f = open(&path)?;
        let (tx, rx) = mpsc::channel::<String>();
        let _ = self.file.set(tx);
        std::thread::Builder::new().name("log".into()).spawn(move || {
            let mut size = f.metadata().map_or(0, |m| m.len());
            for line in rx {
                if size > 8 << 20 {
                    for i in (1..4).rev() {
                        let _ = std::fs::rename(
                            dir.join(format!("composer.{i}.log")),
                            dir.join(format!("composer.{}.log", i + 1)),
                        );
                    }
                    let _ = std::fs::rename(&path, dir.join("composer.1.log"));
                    match open(&path) {
                        Ok(n) => {
                            f = n;
                            size = 0;
                        }
                        Err(_) => return,
                    }
                }
                size += line.len() as u64 + 1;
                let _ = writeln!(f, "{line}");
            }
        })?;
        Ok(())
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

thread_local! { static CAUSE: Cell<u64> = const { Cell::new(0) }; }
static CAUSES: AtomicU64 = AtomicU64::new(0);
/// The click being handled on this thread, or 0.
pub fn cause() -> u64 {
    CAUSE.get()
}
/// A new cause number, without making it the cause of this thread (async code: ops carry it).
pub fn next_cause() -> u64 {
    CAUSES.fetch_add(1, Ordering::Relaxed) + 1
}
/// Everything on this thread until the next call belongs to this new cause.
pub fn new_cause() -> u64 {
    let c = next_cause();
    CAUSE.set(c);
    c
}
/// What happens now on this thread was not started by a click.
pub fn no_cause() {
    CAUSE.set(0)
}

// ---------------------------------------------------------------- tracing

/// Brings what other crates report with `tracing` into the log, with the click that caused it.
/// Events with the target `c4::wire` (one per Director call: `method`, `bytes`, `ms`) are shown as
/// Director calls.
pub struct Layer;
struct Cause(u64, String);
#[derive(Default)]
struct Fields {
    message: String,
    method: String,
    area: String,
    event: String,
    ms: Option<u32>,
    cause: u64,
    rest: String,
}
impl tracing::field::Visit for Fields {
    fn record_u64(&mut self, f: &tracing::field::Field, v: u64) {
        match f.name() {
            "ms" => self.ms = Some(v as u32),
            "cause" => self.cause = v,
            n => self.rest += &format!(" {n}={v}"),
        }
    }
    fn record_str(&mut self, f: &tracing::field::Field, v: &str) {
        self.put(f.name(), v.to_string())
    }
    fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
        self.put(f.name(), format!("{v:?}"))
    }
}
impl Fields {
    fn put(&mut self, name: &str, v: String) {
        match name {
            "message" => self.message = v,
            "method" => self.method = v,
            "area" => self.area = v,
            "event" => self.event = v,
            "ms" => self.ms = v.parse().ok(),
            "op" => {}
            _ if is_secret(name) => self.rest += &format!(" {name}={HIDDEN}"),
            _ => self.rest += &format!(" {name}={v}"),
        }
    }
}
impl<S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>> tracing_subscriber::Layer<S>
    for Layer
{
    fn on_new_span(
        &self,
        a: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        cx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut f = Fields::default();
        a.record(&mut f);
        if f.cause != 0 {
            if let Some(s) = cx.span(id) {
                s.extensions_mut().insert(Cause(f.cause, f.area));
            }
        }
    }
    fn on_event(&self, e: &tracing::Event<'_>, cx: tracing_subscriber::layer::Context<'_, S>) {
        let t = e.metadata().target();
        if !t.starts_with("c4") && !t.starts_with("composer") {
            return;
        }
        let level = match *e.metadata().level() {
            tracing::Level::ERROR => Level::Error,
            tracing::Level::WARN => Level::Warn,
            tracing::Level::INFO => Level::Info,
            tracing::Level::DEBUG => Level::Debug,
            _ => return,
        };
        let mut f = Fields::default();
        e.record(&mut f);
        let (mut cause, mut area) = (0, f.area.clone());
        if let Some(scope) = cx.event_scope(e) {
            for s in scope {
                if let Some(c) = s.extensions().get::<Cause>() {
                    cause = c.0;
                    if area.is_empty() {
                        area = c.1.clone();
                    }
                    break;
                }
            }
        }
        let wire = t == "c4::wire";
        let (source, op) = match t {
            "c4::wire" => (Source::Director, f.method.as_str()),
            // c4-ctx: one per Director event.
            _ if f.message == "director event" => (Source::Director, f.event.as_str()),
            _ => (Source::App, t),
        };
        let text = if f.message == "director event" {
            format!("event{}", f.rest)
        } else {
            format!("{}{}", f.message, f.rest).trim().to_string()
        };
        let mut n = Entry::new(level, source, op, &text);
        (n.cause, n.area) = (cause, area);
        if wire {
            n.took = f.ms;
        }
        log().push(n);
    }
}

/// Switch it on for the whole program.
pub fn install() {
    use tracing_subscriber::layer::SubscriberExt;
    let _ = tracing::subscriber::set_global_default(tracing_subscriber::registry().with(Layer));
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::layer::SubscriberExt;

    const PLANTED: &str = "hunter2-Zebra";

    #[test]
    fn the_ring_only_holds_clean_entries_and_the_newest() {
        let l = Log::default();
        l.push(Entry::new(
            Level::Info,
            Source::Op,
            "set_property",
            &format!("password={PLANTED}"),
        ));
        assert!(l
            .find(&Filter::default(), 10)
            .iter()
            .all(|e| !e.line().contains(PLANTED)));
        for i in 0..KEEP + 50 {
            l.push(Entry::new(Level::Debug, Source::App, "x", &i.to_string()));
        }
        assert_eq!(l.ring.lock().unwrap().len(), KEEP);
        assert_eq!(l.last(), KEEP as u64 + 51);
    }

    #[test]
    fn events_in_a_row_count_up() {
        let l = Log::default();
        for _ in 0..5 {
            l.push(Entry::new(Level::Debug, Source::Director, "OnVariableChanged", "event"));
        }
        let f = l.find(&Filter::default(), 10);
        assert_eq!((f.len(), f[0].count, f[0].seq), (1, 5, 5));
    }

    #[test]
    fn wire_calls_carry_the_click_that_caused_them() {
        let sub = tracing_subscriber::registry().with(Layer);
        tracing::subscriber::with_default(sub, || {
            let span = tracing::info_span!(target: "c4::op", "op", cause = 991_177u64, area = "system");
            let _g = span.enter();
            tracing::debug!(target: "c4::wire", method = "EditItemName", bytes = 120u64, ms = 9u64, password = PLANTED, "sent");
        });
        let e = log()
            .find(
                &Filter {
                    text: "EditItemName".into(),
                    ..Default::default()
                },
                5,
            )
            .pop()
            .unwrap();
        assert_eq!(
            (e.cause, e.source, e.took, e.area.as_str()),
            (991_177, Source::Director, Some(9), "system")
        );
        assert!(!e.text.contains(PLANTED));
    }

    #[test]
    fn errors_are_grouped_with_what_led_to_them() {
        let l = Log::default();
        let with = |level, source, op: &str, text: &str, cause| {
            let mut e = Entry::new(level, source, op, text);
            e.cause = cause;
            l.push(e);
        };
        with(Level::Info, Source::Ui, "click", "Button \"Rename\"", 7);
        with(Level::Error, Source::Op, "rename", "There is no item 12.", 7);
        with(Level::Info, Source::Ui, "click", "Button \"Rename\" again", 8);
        with(Level::Error, Source::Op, "rename", "There is no item 13.", 8);
        with(Level::Warn, Source::App, "session", "Connection lost", 0);
        let g = l.errors(&Filter::default(), 10);
        assert_eq!(g.len(), 2);
        assert_eq!((g[1].count, g[1].last.text.as_str()), (2, "There is no item 13."));
        assert_eq!(g[1].led_by[0].text, "Button \"Rename\" again");
    }

    #[tokio::test]
    async fn follow_waits_for_the_next_entry() {
        let l = Arc::new(Log::default());
        let f = Filter {
            text: "ready".into(),
            ..Default::default()
        };
        assert!(l.follow(&f, 5, std::time::Duration::from_millis(20)).await.is_empty());
        let l2 = l.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            l2.push(Entry::new(Level::Info, Source::App, "x", "other"));
            l2.push(Entry::new(Level::Info, Source::App, "x", "ready"));
        });
        let got = l.follow(&f, 5, std::time::Duration::from_secs(5)).await;
        assert_eq!(got.len(), 1);
    }

    #[test]
    fn the_file_is_private_and_clean() {
        let dir = std::env::temp_dir().join(format!("c4log-{}", std::process::id()));
        let l = Log::default();
        l.to_file(dir.clone()).unwrap();
        l.push(Entry::new(Level::Info, Source::Op, "set", &format!("token={PLANTED}")));
        let path = dir.join("composer.log");
        for _ in 0..200 {
            if std::fs::metadata(&path).is_ok_and(|m| m.len() > 0) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("token=[hidden]") && !text.contains(PLANTED), "{text}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
