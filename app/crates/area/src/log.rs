//! The one log: the last 20,000 things that happened, in memory, and a file on this computer.
//!
//! It holds clicks, ops with their time and result, Director calls and events, session changes,
//! panics and every error shown to the user. Entries that belong together have the same `cause`:
//! the click that started them.
//!
//! Passwords, tokens, keys and certificates never get in: [`Log::push`] is the only way in, and
//! it takes them out first.
use crate::Value;
use regex::Regex;
use std::cell::Cell;
use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level { Debug, Info, Warn, Error }
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Clicks, typed values, what was shown to the user.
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

#[derive(Clone, Debug, serde::Serialize)]
pub struct Entry {
    pub seq: u64,
    /// Milliseconds since 1970.
    pub ms: u64,
    pub level: Level,
    pub source: Source,
    pub area: String,
    /// The op, the Director method or event, or the kind of click.
    pub op: String,
    /// Milliseconds it took.
    pub took: Option<u32>,
    pub text: String,
    /// The click (or AI call) that led here. 0: none.
    pub cause: u64,
    /// The same thing this many times in a row.
    pub count: u32,
}
impl Entry {
    pub fn new(level: Level, source: Source, op: &str, text: &str) -> Entry { Entry { seq: 0, ms: 0, level, source, area: String::new(), op: op.into(), took: None, text: text.into(), cause: cause(), count: 1 } }
    pub fn area(mut self, a: &str) -> Self { self.area = a.into(); self }
    /// One line, as in the file.
    pub fn line(&self) -> String {
        let t = chrono::DateTime::from_timestamp_millis(self.ms as i64).unwrap_or_default().with_timezone(&chrono::Local);
        format!("{} {:5} {:8} #{} <{} {}{}{} {}{}", t.format("%Y-%m-%d %H:%M:%S%.3f"), format!("{:?}", self.level), format!("{:?}", self.source), self.seq, self.cause, self.area, if self.area.is_empty() { "" } else { "/" }, self.op, self.text.replace('\n', " "), self.took.map(|t| format!(" ({t} ms)")).unwrap_or_default())
    }
}

/// What to look for. Empty fields match everything.
#[derive(Clone, Debug, Default)]
pub struct Filter { pub since: u64, pub level: Option<Level>, pub source: Option<Source>, pub area: String, pub text: String }

pub const KEEP: usize = 20_000;
#[derive(Default)]
pub struct Log { ring: Mutex<VecDeque<Entry>>, seq: AtomicU64, file: OnceLock<mpsc::Sender<ToFile>>, /** What does not go into the file: everything below this, by its place in [`Level`]. 0: the usual, from Info on. */ least: AtomicU8, watch: OnceLock<egui::Context> }

enum ToFile { Line(String), /** Take out what is older than so many days. */ Older(u32) }
static LOG: LazyLock<Log> = LazyLock::new(Log::default);
/// The log of the program.
pub fn log() -> &'static Log { &LOG }

impl Log {
    /// Add an entry. Secrets and mail addresses are taken out here, whoever calls.
    pub fn push(&self, mut e: Entry) -> u64 {
        e.text = c4_ctx::log::redact_people(&redact(&e.text));
        if e.text.len() > 2000 { let mut n = 2000; while !e.text.is_char_boundary(n) { n -= 1 } e.text.truncate(n); e.text.push_str(" ..."); }
        e.ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let mut ring = self.ring.lock().unwrap();
        e.seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        // The same event over and over counts up instead of pushing everything else out.
        if e.source == Source::Director && let Some(l) = ring.back_mut() && l.source == Source::Director && l.op == e.op && l.text == e.text && l.cause == e.cause { l.count += 1; l.ms = e.ms; l.seq = e.seq; return e.seq }
        if let Some(f) = self.file.get() && e.level >= self.file_level() { let _ = f.send(ToFile::Line(e.line())); }
        let seq = e.seq;
        ring.push_back(e);
        if ring.len() > KEEP { ring.pop_front(); }
        drop(ring);
        if let Some(c) = self.watch.get() { c.request_repaint_after(std::time::Duration::from_millis(100)) }
        seq
    }
    /// The newest `limit` entries that match, oldest first.
    pub fn find(&self, f: &Filter, limit: usize) -> Vec<Entry> {
        let text = f.text.to_lowercase();
        let ring = self.ring.lock().unwrap();
        let mut out: Vec<Entry> = ring.iter().rev().take_while(|e| e.seq > f.since)
            .filter(|e| f.level.is_none_or(|l| e.level >= l) && f.source.is_none_or(|s| e.source == s) && (f.area.is_empty() || e.area == f.area) && (text.is_empty() || format!("{} {}", e.op, e.text).to_lowercase().contains(&text)))
            .take(limit).cloned().collect();
        out.reverse();
        out
    }
    /// The number of the last entry. Remember it, and ask for what came after.
    pub fn last(&self) -> u64 { self.seq.load(Ordering::Relaxed) }
    /// Redraw this window when something is added. Only while the log is on screen.
    pub fn watch(&self, ctx: &egui::Context) { let _ = self.watch.set(ctx.clone()); }
    /// The least that is written into the file. The window of the log always has everything.
    pub fn file_level(&self) -> Level { match self.least.load(Ordering::Relaxed) { 1 => Level::Debug, 3 => Level::Warn, 4 => Level::Error, _ => Level::Info } }
    pub fn set_file_level(&self, l: Level) { self.least.store(l as u8 + 1, Ordering::Relaxed) }
    /// Take out of the files what is older than so many days. 0: nothing.
    pub fn drop_older(&self, days: u32) { if days > 0 && let Some(f) = self.file.get() { let _ = f.send(ToFile::Older(days)); } }
    /// Also write to `composer.log` in this folder; four files of 8 MB are kept.
    pub fn to_file(&self, dir: PathBuf) -> std::io::Result<()> {
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("composer.log");
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        let (tx, rx) = mpsc::channel::<ToFile>();
        let _ = self.file.set(tx);
        std::thread::Builder::new().name("log".into()).spawn(move || {
            let mut size = f.metadata().map_or(0, |m| m.len());
            for what in rx {
                let line = match what {
                    ToFile::Line(l) => l,
                    ToFile::Older(days) => {
                        let from = (chrono::Local::now() - chrono::Duration::days(days as i64)).format("%Y-%m-%d").to_string();
                        for i in 1..=4 { keep_from(&dir.join(format!("composer.{i}.log")), &from, true); }
                        if keep_from(&path, &from, false) { match std::fs::OpenOptions::new().create(true).append(true).open(&path) { Ok(n) => { size = n.metadata().map_or(0, |m| m.len()); f = n } Err(_) => return } }
                        continue;
                    }
                };
                if size > 8 << 20 {
                    for i in (1..4).rev() { let _ = std::fs::rename(dir.join(format!("composer.{i}.log")), dir.join(format!("composer.{}.log", i + 1))); }
                    let _ = std::fs::rename(&path, dir.join("composer.1.log"));
                    match std::fs::File::create(&path) { Ok(n) => { f = n; size = 0 } Err(_) => return }
                }
                size += line.len() as u64 + 1;
                let _ = writeln!(f, "{line}");
            }
        })?;
        Ok(())
    }
}

/// Leaves the lines of this day and later in a file. Every line begins with its day. True: the file is another one now.
fn keep_from(path: &std::path::Path, day: &str, or_gone: bool) -> bool {
    let Ok(all) = std::fs::read(path) else { return false };
    let all = String::from_utf8_lossy(&all);
    let dated = |l: &str| l.len() > 10 && l.as_bytes()[4] == b'-' && l.as_bytes()[7] == b'-' && l.is_char_boundary(10);
    // From the first line that is young enough: they stand in the order they were written.
    let mut at = 0;
    for l in all.split_inclusive('\n') { if dated(l) && &l[..10] >= day { break } at += l.len() }
    if at == 0 { return false }
    if at >= all.len() && or_gone { return std::fs::remove_file(path).is_ok() }
    let part = path.with_extension("part");
    std::fs::write(&part, &all[at..]).and_then(|()| std::fs::rename(&part, path)).is_ok()
}

thread_local! { static CAUSE: Cell<u64> = const { Cell::new(0) }; }
static CAUSES: AtomicU64 = AtomicU64::new(0);
/// The click being handled on this thread, or 0.
pub fn cause() -> u64 { CAUSE.get() }
/// Everything until the next call belongs to this new cause.
pub fn new_cause() -> u64 { let c = CAUSES.fetch_add(1, Ordering::Relaxed) + 1; CAUSE.set(c); c }
pub fn no_cause() { CAUSE.set(0) }

/// Call first in every frame: a press or a key starts a new cause.
pub fn begin_frame(ctx: &egui::Context) {
    let acted = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::PointerButton { .. } | egui::Event::Key { pressed: true, .. } | egui::Event::AccessKitActionRequest(_))));
    if acted { new_cause(); } else { no_cause() }
}
/// Call last in every frame: writes down what was clicked. The text of fields is never logged.
pub fn end_frame(ctx: &egui::Context, area: &str) {
    use egui::output::OutputEvent as O;
    let events = ctx.output(|o| o.events.clone());
    for e in events {
        let (what, w) = match &e { O::Clicked(w) => ("click", w), O::DoubleClicked(w) => ("double click", w), O::ValueChanged(w) => ("change", w), _ => continue };
        let name = w.label.clone().or_else(|| w.hint_text.clone()).unwrap_or_default();
        log().push(Entry::new(Level::Info, Source::Ui, what, &format!("{:?} \"{name}\"{}", w.role, w.selected.map(|s| if s { " on" } else { " off" }).unwrap_or(""))).area(area));
    }
}

// ---------------------------------------------------------------- secrets

const HIDDEN: &str = "[hidden]";
/// Names whose values are never written down.
pub fn is_secret(name: &str) -> bool {
    let low = name.to_lowercase();
    let n: String = low.chars().filter(|c| c.is_alphanumeric()).collect();
    ["password", "passwd", "passphrase", "passcode", "secret", "token", "credential", "privatekey", "apikey", "netkey", "networkkey", "securitykey", "linkkey", "encryptionkey", "sharedkey", "psk", "certificate", "usercode", "accesscode", "lockcode", "pincode", "doorcode", "cookie", "authorization"].iter().any(|s| n.contains(s))
        || matches!(n.as_str(), "pin" | "pwd" | "pass" | "auth" | "cert" | "jwt" | "wpa") || low.ends_with("_key") || low.ends_with(" key") || low.ends_with("-key") || low.ends_with("_pin") || low.ends_with(" pin")
}
static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    let word = r"(?:pass(?:word|wd|phrase|code)|secret|token|credential|private[ _-]?key|api[ _-]?key|(?:net|network|security|link|encryption|shared|zigbee|wi-?fi)[ _-]?key|psk|pwd|(?:user|access|lock|pin|door)[ _-]?code|authorization|cookie|jwt)";
    [
        (r"(?s)-----BEGIN [^-]+-----.*?(?:-----END [^-]+-----|$)".to_string(), HIDDEN),
        // <name>Password</name><value>x</value>, with other tags between them
        (format!(r"(?is)(<name>[^<]*{word}[^<]*</name>(?:\s*<(?:type|readonly|default)[^>]*>[^<]*</[^>]*>)*\s*<value[^>]*>)(.*?)(</value>)"), "${1}[hidden]${3}"),
        // <param name="Password" type="STRING">x</param> and name="Password" value="x"
        (format!(r#"(?is)(name\s*=\s*["'][^"']*{word}[^"']*["'][^>]*?value\s*=\s*["'])([^"']*)"#), "${1}[hidden]"),
        (format!(r#"(?is)(name\s*=\s*["'][^"']*{word}[^"']*["'][^>]*>(?:\s*<(?:value|static)[^>]*>)*)([^<]+)"#), "${1}[hidden]"),
        // <password>x</password>
        (format!(r"(?is)(<[\w:.-]*{word}[\w:.-]*(?:\s[^>]*)?>)([^<]+)(</)"), "${1}[hidden]${3}"),
        // password = x, "password": "x", password="x y"
        (format!(r#"(?i)({word}\w*\\?["']?\s*[:=]\s*)(\[hidden\]|\\?"(?:[^"\\]|\\[^"])*\\?"|'[^']*'|(?:bearer\s+|basic\s+)?[^\s,;&<>}})\]]+)"#), "${1}[hidden]"),
        (r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}".into(), "$1 [hidden]"),
        (r"\beyJ[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]+)*".into(), HIDDEN),
        // Sixteen bytes or more written in hex: a network key.
        (r"(?i)\b(?:[0-9a-f]{2}[ :-]){15,}[0-9a-f]{2}\b|\b(?:0x)?[0-9a-f]{32,}\b".into(), HIDDEN),
        // user:password@host
        (r"(://[^/\s:@]+:)[^@\s/]+@".into(), "${1}[hidden]@"),
    ].into_iter().map(|(r, to)| (Regex::new(&r).expect("rule"), to)).collect()
});
/// Take secrets out of any text.
pub fn redact(s: &str) -> String {
    let mut out = s.to_string();
    for (r, to) in RULES.iter() { if let std::borrow::Cow::Owned(n) = r.replace_all(&out, *to) { out = n } }
    out
}
/// Take secrets out of the arguments or the result of an op: by the name of the field, and where
/// the name is itself a value (`{"name": "Password", "value": "x"}`).
pub fn redact_json(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let named = o.iter().any(|(k, v)| matches!(k.to_lowercase().as_str(), "name" | "property" | "field" | "param" | "key" | "label") && v.as_str().is_some_and(is_secret));
            Value::Object(o.iter().map(|(k, v)| {
                let kl = k.to_lowercase();
                let long_key = kl == "key" && v.as_str().is_some_and(|s| s.len() >= 24 && !s.contains([' ', ':', '_']));
                let hide = !v.is_null() && !v.is_boolean() && (is_secret(k) || long_key || named && matches!(kl.as_str(), "value" | "text" | "data" | "default" | "value2" | "value3"));
                (k.clone(), if hide { Value::String(HIDDEN.into()) } else { redact_json(v) })
            }).collect())
        }
        Value::Array(a) => {
            let mut next = false;
            Value::Array(a.iter().map(|v| { let hide = next && a.len() == 2; next = v.as_str().is_some_and(is_secret); if hide { Value::String(HIDDEN.into()) } else { redact_json(v) } }).collect())
        }
        Value::String(s) => Value::String(redact(s)),
        v => v.clone(),
    }
}

// ---------------------------------------------------------------- tracing

/// Brings what the other crates report with `tracing` into the log, with the click that caused it.
/// Events with the target `c4::wire` (one per Director call: `method`, `bytes`, `ms`) are shown as
/// Director calls.
pub struct Layer;
struct Cause(u64, String);
#[derive(Default)]
struct Fields { message: String, method: String, area: String, ms: Option<u32>, cause: u64, rest: String }
impl tracing::field::Visit for Fields {
    fn record_u64(&mut self, f: &tracing::field::Field, v: u64) { match f.name() { "ms" => self.ms = Some(v as u32), "cause" => self.cause = v, n => self.rest += &format!(" {n}={v}") } }
    fn record_str(&mut self, f: &tracing::field::Field, v: &str) { self.put(f.name(), v.to_string()) }
    fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) { self.put(f.name(), format!("{v:?}")) }
}
impl Fields {
    fn put(&mut self, name: &str, v: String) {
        match name { "message" => self.message = v, "method" => self.method = v, "area" => self.area = v, "ms" => self.ms = v.parse().ok(), "op" => {} _ if is_secret(name) => self.rest += &format!(" {name}={HIDDEN}"), _ => self.rest += &format!(" {name}={v}") }
    }
}
impl<S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>> tracing_subscriber::Layer<S> for Layer {
    fn on_new_span(&self, a: &tracing::span::Attributes<'_>, id: &tracing::span::Id, cx: tracing_subscriber::layer::Context<'_, S>) {
        let mut f = Fields::default();
        a.record(&mut f);
        if f.cause != 0 && let Some(s) = cx.span(id) { s.extensions_mut().insert(Cause(f.cause, f.area)); }
    }
    fn on_event(&self, e: &tracing::Event<'_>, cx: tracing_subscriber::layer::Context<'_, S>) {
        let t = e.metadata().target();
        if !t.starts_with("c4") && !t.starts_with("composer") { return }
        let level = match *e.metadata().level() { tracing::Level::ERROR => Level::Error, tracing::Level::WARN => Level::Warn, tracing::Level::INFO => Level::Info, tracing::Level::DEBUG => Level::Debug, _ => return };
        let mut f = Fields::default();
        e.record(&mut f);
        // c4-ctx says "director event" for each one; the bridge logs those already.
        if f.message == "director event" { return }
        let (mut cause, mut area) = (0, f.area.clone());
        if let Some(scope) = cx.event_scope(e) { for s in scope { if let Some(c) = s.extensions().get::<Cause>() { cause = c.0; if area.is_empty() { area = c.1.clone() } break } } }
        let wire = t == "c4::wire";
        let mut n = Entry::new(level, if wire { Source::Director } else { Source::App }, if wire { &f.method } else { t }, format!("{}{}", f.message, f.rest).trim());
        (n.cause, n.area, n.took) = (cause, area, f.ms);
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
    use crate::json;
    use tracing_subscriber::layer::SubscriberExt;

    const PLANTED: &str = "hunter2-Zebra";
    #[test]
    fn old_lines_leave_the_file() {
        let p = std::env::temp_dir().join(format!("composer-log-{}.log", std::process::id()));
        std::fs::write(&p, "2026-01-01 10:00:00 a\n2026-01-02 10:00:00 b\n2026-01-03 10:00:00 c\n").unwrap();
        assert!(!keep_from(&p, "2025-12-31", true), "all of it is young enough");
        assert!(keep_from(&p, "2026-01-02", true));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "2026-01-02 10:00:00 b\n2026-01-03 10:00:00 c\n");
        assert!(keep_from(&p, "2027-01-01", true) && !p.exists(), "nothing left of it: the file goes too");
    }
    #[test]
    fn the_file_gets_from_info_on_unless_told_otherwise() {
        let l = Log::default();
        assert_eq!(l.file_level(), Level::Info);
        for v in [Level::Debug, Level::Info, Level::Warn, Level::Error] { l.set_file_level(v); assert_eq!(l.file_level(), v) }
    }
    #[test]
    fn no_secret_survives_in_text() {
        for s in [
            "password=hunter2-Zebra", "Password: hunter2-Zebra, next", "{\"password\":\"hunter2-Zebra\"}", "{\\\"wifi_passphrase\\\":\\\"hunter2-Zebra x\\\"}", "token = 'hunter2-Zebra'",
            "<password>hunter2-Zebra</password>", "<name>Admin Password</name><type>STRING</type><value>hunter2-Zebra</value>", "<param name=\"Password\" type=\"STRING\">hunter2-Zebra</param>",
            "<param name=\"PASSWORD\"><value type=\"STRING\"><static>hunter2-Zebra</static></value></param>", "<x name='api key' value='hunter2-Zebra'/>",
            "Authorization: Bearer hunter2-Zebra-abcdef", "rtsp://admin:hunter2-Zebra@192.0.2.4/live", "-----BEGIN PRIVATE KEY-----\nhunter2-Zebra\n-----END PRIVATE KEY-----", "Zigbee key: hunter2-Zebra", "user_code=hunter2-Zebra",
        ] {
            let r = redact(s);
            assert!(!r.contains(PLANTED), "{s}  ->  {r}");
        }
        for s in ["00112233445566778899aabbccddeeff", "00:11:22:33:44:55:66:77:88:99:aa:bb:cc:dd:ee:ff"] { assert_eq!(redact(&format!("net {s} end")), "net [hidden] end") }
        assert!(!redact("sent eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abcdef").contains("eyJ"));
    }
    #[test]
    fn ordinary_text_stays() {
        for s in ["renamed 12 to Kitchen Keypad", "GetItems 1331204 bytes", "key: cmd:ON", "Press the keypad button twice", "<name>Log Level</name><value>5 - Trace</value>"] { assert_eq!(redact(s), s) }
    }
    #[test]
    fn no_secret_survives_in_arguments() {
        let v = json!({ "id": 7, "name": "Password", "value": PLANTED, "values": { "Wifi Passphrase": PLANTED, "Level": 5 }, "list": [{ "property": "API Key", "value": PLANTED }], "pair": ["token", PLANTED], "pin": 4711, "key": "a8f5f167f44f4964e6c998dee827110c" });
        let r = redact_json(&v).to_string();
        assert!(!r.contains(PLANTED) && !r.contains("4711") && !r.contains("a8f5"), "{r}");
        assert!(r.contains("\"Level\":5") && r.contains("\"id\":7"));
        assert_eq!(redact_json(&json!({ "key": "cmd:ON", "name": "Den" })), json!({ "key": "cmd:ON", "name": "Den" }));
    }
    #[test]
    fn the_ring_only_holds_clean_entries() {
        let l = Log::default();
        l.push(Entry::new(Level::Info, Source::Op, "set_property", &format!("password={PLANTED}")));
        for i in 0..KEEP + 50 { l.push(Entry::new(Level::Debug, Source::App, "x", &i.to_string())); }
        assert_eq!(l.ring.lock().unwrap().len(), KEEP);
        let l = Log::default();
        l.push(Entry::new(Level::Info, Source::Op, "set_property", &format!("password={PLANTED}")));
        assert!(l.find(&Filter::default(), 10).iter().all(|e| !e.line().contains(PLANTED)));
    }
    #[test]
    fn events_in_a_row_count_up() {
        let l = Log::default();
        for _ in 0..5 { l.push(Entry::new(Level::Debug, Source::Director, "OnVariableChanged", "event")); }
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
        let e = log().find(&Filter { text: "EditItemName".into(), ..Default::default() }, 5).pop().unwrap();
        assert_eq!((e.cause, e.source, e.took, e.area.as_str()), (991_177, Source::Director, Some(9), "system"));
        assert!(!e.text.contains(PLANTED));
    }
}
