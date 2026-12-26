//! The only door to OvrC. Every request of this area goes out in [`Way::send`]: the two locks of
//! `wire.rs`, the token and the key, one request at a time, waiting after a busy answer, no redirect.
//! No other file of this crate names `Transport`, `Https` or a socket.

use crate::control4::RegisterAgain;
use crate::wire::{self, gate, Call, Kind, Line, Next, Secret, Trouble};
use c4_core::cloud::Transport;
use c4_core::http::{Reply, Request};
use c4_ctx::{AreaError, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::{sleep, sleep_until, Instant};

/// Between two starts.
pub const GAP: Duration = Duration::from_millis(150);
/// Between two files of the web app.
const FILE_GAP: Duration = Duration::from_millis(500);
/// How long a read waits before it asks again.
const WAITS: [u64; 3] = [2, 5, 15];

/// What goes along with a call. The token is empty while signing in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub token: Secret,
    pub key: Secret,
    pub device: Option<Secret>,
}

#[derive(Default)]
struct State {
    keys: Option<Keys>,
    /// Goes up when a person signs in or out. A call that began before it does not go out any more.
    turn: u64,
    /// Goes up with every token.
    token: u64,
    /// What this account may not do (403 / 1060): not asked again before a person signs in.
    denied: HashSet<String>,
}

pub struct Way {
    transport: Arc<dyn Transport>,
    state: Mutex<State>,
    /// The line, and when the last request started.
    line: tokio::sync::Mutex<Option<Instant>>,
    /// The new calls whose answer stands in the log already, and the file that remembers it.
    used: Mutex<(Option<PathBuf>, HashMap<String, HashSet<String>>)>,
}

/// How often one request may be sent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tries {
    /// A read: again after a busy answer or none.
    Patient,
    /// Once, whatever happens: a change, or a read the answer can do without.
    Once,
}

/// A line that went through both locks. Only this file can make one, in two places: [`Cleared::of`] and,
/// for the one exception, [`Cleared::unregister`].
struct Cleared(Line);
impl Cleared {
    fn of(line: Line) -> Result<Cleared, Trouble> {
        gate(line.method, &line.target).map_err(|e| Trouble::said(Kind::NotSent, e))?;
        Ok(Cleared(line))
    }
    /// The unregister call. [`gate`] refuses it, so it does not go through there; only
    /// [`Way::register_again`] uses this, and sends the registration right after it.
    fn unregister(again: &RegisterAgain) -> Cleared {
        Cleared(Line { method: "DELETE", target: wire::REGISTRATION.into(), body: Some(again.first_body()) })
    }
}

/// How far "Register again" came.
pub enum Again {
    /// OvrC said a clear no to the first call. The second was not sent and nothing was changed.
    Stopped(Trouble),
    /// Both went out. `unregistered`: OvrC said yes to the first.
    Went { unregistered: bool, second: Result<Value, Trouble> },
}

impl Way {
    /// The real way out. In tests, and with the feature `testing`, there is none.
    pub fn real() -> Way {
        #[cfg(not(any(test, feature = "testing")))]
        let t: Arc<dyn Transport> = Arc::new(c4_core::cloud::Https::default());
        #[cfg(any(test, feature = "testing"))]
        let t: Arc<dyn Transport> = Arc::new(crate::testing::Nowhere);
        Way::over(t)
    }

    pub fn over(transport: Arc<dyn Transport>) -> Way {
        Way { transport, state: Mutex::default(), line: tokio::sync::Mutex::new(None), used: Mutex::default() }
    }
    /// Which new calls were seen answered stands in this file: names of calls and numbers, nothing else.
    pub fn remember_in(&self, file: PathBuf) {
        let had = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        *self.used.lock().unwrap() = (Some(file), had);
    }

    /// Did OvrC say yes to this call before, on this computer? Then nobody has to be told that it is the first time.
    pub fn worked(&self, method: &str, target: &str) -> bool {
        let Some(shape) = wire::first_use(method, target) else { return true };
        let begins = format!("{method} {shape} ");
        self.used.lock().unwrap().1.keys().any(|k| k.strip_prefix(&begins).and_then(|r| r.rsplit(' ').next()).is_some_and(|s| s.len() == 3 && s.starts_with('2')))
    }

    /// The first real answer of a call nobody here had sent before goes into the log, once for each status, and again when
    /// a field comes back that was not there before: method and path, the names of what was sent and of what came back. Never
    /// a value. So the first try can be compared with the plan.
    fn first_use(&self, out: &Line, got: Option<&Reply>) {
        let Some(shape) = wire::first_use(out.method, &out.target) else { return };
        let shape = format!("{shape}{}", form(out, shape));
        let status = got.map_or("no answer".to_string(), |r| r.status.to_string());
        let json = got.map(|r| serde_json::from_slice::<Value>(&r.body));
        let names = json.as_ref().and_then(|v| v.as_ref().ok()).map(wire::field_names).unwrap_or_default();
        let mut used = self.used.lock().unwrap();
        let first = !used.1.contains_key(&format!("{} {shape} {status}", out.method));
        let seen = used.1.entry(format!("{} {shape} {status}", out.method)).or_default();
        let known = seen.len();
        seen.extend(names.iter().cloned());
        if !first && seen.len() == known {
            return;
        }
        let back = match json {
            Some(Ok(v)) if v.is_object() || v.is_array() => names.join(", "),
            Some(Ok(_)) => "a single value".into(),
            Some(Err(_)) if got.is_some_and(|r| r.body.is_empty()) => "nothing".into(),
            Some(Err(_)) => "no JSON".into(),
            None => "nothing".into(),
        };
        tracing::info!(target: "ovrc", "first use: {} {shape} | sent: {} | status: {status} | came back: {back}", out.method, out.named().1.join(", "));
        if let Some(file) = &used.0 {
            let _ = crate::write_private(file, serde_json::to_string(&used.1).unwrap_or_default().as_bytes());
        }
    }

    /// There is a token nobody has refused yet.
    pub fn has_token(&self) -> bool {
        self.state.lock().unwrap().keys.is_some()
    }
    /// The number of this sign-in.
    pub fn turn(&self) -> u64 {
        self.state.lock().unwrap().turn
    }
    /// A person signed in, or out. Everything that waits is stopped.
    pub fn set(&self, keys: Option<Keys>) {
        let mut s = self.state.lock().unwrap();
        s.keys = keys;
        s.turn += 1;
        s.token += 1;
        s.denied.clear();
    }
    /// Another token for the same sign-in. What waits goes on with it.
    pub fn renewed(&self, keys: Keys) {
        let mut s = self.state.lock().unwrap();
        s.keys = Some(keys);
        s.token += 1;
    }

    /// Ask with the token of the sign-in that was there at `turn`.
    pub async fn ask(&self, turn: u64, call: &Call, tries: Tries) -> Result<Value, Trouble> {
        let line = call.line();
        let note = note(&line);
        let r = self.with_token(turn, &note, Cleared::of(line), tries, call.changes()).await;
        if call.changes() {
            match call {
                // Names and addresses go along with these: only what the fields are called is written down.
                Call::Change(_) | Call::Register(_) | Call::RegisterNew(_) => written(&names(&call.line()), &r),
                _ => written(&note, &r),
            }
        }
        r
    }

    /// Any method and any path: for the test that shows what does not get out.
    #[cfg(test)]
    pub async fn ask_anything(&self, method: &'static str, target: &str) -> Result<Value, Trouble> {
        self.with_token(self.turn(), "", Cleared::of(Line { method, target: target.into(), body: None }), Tries::Once, method != "GET").await
    }

    async fn with_token(&self, turn: u64, note: &str, line_out: Result<Cleared, Trouble>, tries: Tries, change: bool) -> Result<Value, Trouble> {
        let out = line_out?;
        let mut line = self.line.lock().await;
        let mut waits = WAITS.iter().filter(|_| tries == Tries::Patient && !change);
        loop {
            // Looked up after the waiting: a sign-in that ended meanwhile is not used.
            wait(&mut line, GAP).await;
            let (keys, token) = {
                let s = self.state.lock().unwrap();
                if s.denied.contains(note) {
                    return Err(Trouble::new(Kind::NotAllowed));
                }
                match &s.keys {
                    Some(k) if s.turn == turn => (k.clone(), s.token),
                    _ => return Err(Trouble::new(Kind::SignedOut)),
                }
            };
            let got = match self.send(&mut line, &keys, &out).await {
                Ok(a) if a.status == 429 && !change => Err(Trouble { http: 429, ..Trouble::new(Kind::NoAnswer) }),
                Ok(a) if matches!(a.status, 502..=504) => Err(Trouble { http: a.status, ..Trouble::new(Kind::NoAnswer) }),
                Ok(a) => return self.judged(turn, token, note, wire::read(a.status, &a.body, change)),
                Err(t) => Err(t),
            };
            match waits.next() {
                Some(s) => sleep(Duration::from_secs(*s)).await,
                None => return got,
            }
        }
    }

    fn judged(&self, turn: u64, token: u64, note: &str, r: Result<Value, Trouble>) -> Result<Value, Trouble> {
        if let Err(t) = &r {
            let mut s = self.state.lock().unwrap();
            match t.kind {
                // This token is over. Whoever waits in the line does not try it again.
                Kind::SignedOut if s.token == token => s.keys = None,
                // Whose a device is comes inside of an error, whatever its status: that is no word about the account.
                Kind::NotAllowed if s.turn == turn && !note.starts_with("GET v3/devices/find?") => drop(s.denied.insert(note.to_string())),
                _ => {}
            }
        }
        r
    }

    /// Ask one thing with a sign-in that is not the kept one yet: the proof of what was pasted.
    pub async fn ask_with(&self, keys: &Keys, call: &Call) -> Result<Value, Trouble> {
        let out = Cleared::of(call.line())?;
        let a = self.alone(keys, &out).await?;
        wire::read(a.status, &a.body, call.changes())
    }

    /// One of the three calls of the sign-in, once. Its body and its answer are never written down.
    pub async fn sign(&self, keys: &Keys, call: &Call, secrets: &[&str]) -> (Option<Secret>, Next) {
        let Ok(out) = Cleared::of(call.line()) else { return (None, Next::Strange) };
        match self.alone(keys, &out).await {
            Ok(a) => wire::read_sign_in(a.status, &a.body, secrets),
            Err(_) => (None, Next::NoAnswer),
        }
    }

    async fn alone(&self, keys: &Keys, out: &Cleared) -> Result<Reply, Trouble> {
        let mut line = self.line.lock().await;
        wait(&mut line, GAP).await;
        self.send(&mut line, keys, out).await
    }

    /// "Register again": the unregister call and at once the register call, with nothing between them.
    /// **The only place the unregister call can be sent from.** Run it on a task of its own.
    pub async fn register_again(&self, turn: u64, again: &RegisterAgain) -> Again {
        let register = Call::Register(again.registration().clone()).line();
        let (second_note, second_says) = (note(&register), names(&register));
        let second = match Cleared::of(register) {
            Ok(l) => l,
            Err(t) => return Again::Stopped(t),
        };
        let first = Cleared::unregister(again);
        let (first_note, first_says) = (note(&first.0), names(&first.0));
        let mut line = self.line.lock().await;
        wait(&mut line, GAP).await;
        // The same token for both: a sign-out between the two does not leave the controller without either.
        let (keys, token) = {
            let s = self.state.lock().unwrap();
            match &s.keys {
                Some(k) if s.turn == turn => (k.clone(), s.token),
                _ => return Again::Stopped(Trouble::new(Kind::SignedOut)),
            }
        };
        let said = |a: Result<Reply, Trouble>| a.and_then(|a| if matches!(a.status, 502..=504) { Err(Trouble { http: a.status, ..Trouble::new(Kind::NoAnswer) }) } else { wire::read(a.status, &a.body, true) });
        let r = said(self.send(&mut line, &keys, &first).await);
        written(&first_says, &r);
        let r = self.judged(turn, token, &first_note, r);
        if let Err(t) = &r {
            if t.clear() {
                return Again::Stopped(t.clone());
            }
        }
        let unregistered = r.is_ok();
        wait(&mut line, GAP).await;
        let r = said(self.send(&mut line, &keys, &second).await);
        written(&second_says, &r);
        Again::Went { unregistered, second: self.judged(turn, token, &second_note, r) }
    }

    /// One request goes out. Nothing goes to OvrC but from here.
    async fn send(&self, line: &mut Option<Instant>, keys: &Keys, out: &Cleared) -> Result<Reply, Trouble> {
        *line = Some(Instant::now());
        let mut r = Request::new(out.0.method, wire::API, &format!("/{}", out.0.target));
        if !keys.token.is_empty() {
            r = r.header("Authorization", format!("Bearer {}", keys.token.as_str()));
        }
        r = r.header("X-API-KEY", keys.key.as_str().to_string());
        if let Some(d) = &keys.device {
            r = r.header("x-Device-Token", d.as_str().to_string());
        }
        r = r.header("accept", "application/json").header("cache-control", "no-cache");
        if let Some(b) = &out.0.body {
            r = match file_form(b) {
                Some((kind, form)) => r.header("content-type", kind).body(form),
                None => r.header("content-type", "application/json").body(b.to_string()),
            };
        }
        // What went wrong on the way is not shown: it names hosts, not what to do. A redirect is not
        // followed: it is an answer nobody knows.
        let r = self.transport.send(wire::API, r).await;
        self.first_use(&out.0, r.as_ref().ok());
        r.map_err(|_| Trouble::new(Kind::NoAnswer))
    }

    /// A file of the public web app, to look the key up. No secret goes there.
    pub async fn app_file(&self, path: &str) -> Result<String, AreaError> {
        let bad = || AreaError::from(Trouble::new(Kind::NoAnswer));
        if !path.starts_with('/') || path.starts_with("//") || path.bytes().any(|b| b <= b' ' || b >= 127) {
            return Err(AreaError::internal("This is not a file of the web app."));
        }
        let mut line = self.line.lock().await;
        wait(&mut line, FILE_GAP).await;
        *line = Some(Instant::now());
        let a = self.transport.send(wire::APP, Request::new("GET", wire::APP, path).header("accept", "*/*")).await.map_err(|_| bad())?;
        if a.status != 200 {
            return Err(bad());
        }
        Ok(a.text())
    }
}

async fn wait(line: &mut Option<Instant>, gap: Duration) {
    if let Some(last) = *line {
        sleep_until(last + gap).await;
    }
}

/// A body with a file in it goes out as a form, as OvrC's page sends it: `{field: {name, type, bytes}, ..}`, the bytes one
/// character each.
fn file_form(b: &Value) -> Option<(String, Vec<u8>)> {
    let (field, file) = b.as_object()?.iter().find(|(_, v)| v["bytes"].is_string())?;
    let bytes: Vec<u8> = file["bytes"].as_str()?.chars().map(|c| c as u8).collect();
    let quoted = |v: &Value| v.as_str().unwrap_or("").replace(['"', '\r', '\n'], "_");
    let mut mark = "made-by-composer".to_string();
    while bytes.windows(mark.len()).any(|w| w == mark.as_bytes()) {
        mark.push('x');
    }
    let mut out = format!("--{mark}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n", quoted(&file["name"]), quoted(&file["type"])).into_bytes();
    out.extend(bytes);
    for (k, v) in b.as_object()?.iter().filter(|(k, _)| *k != field) {
        out.extend(format!("\r\n--{mark}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{}", quoted(v)).into_bytes());
    }
    out.extend(format!("\r\n--{mark}--\r\n").into_bytes());
    Some((format!("multipart/form-data; boundary={mark}"), out))
}

fn note(l: &Line) -> String {
    format!("{} {} {}", l.method, l.target, l.body.as_ref().map(Value::to_string).unwrap_or_default())
}

/// A call for the log: what the fields are called, never what is in them.
fn names(l: &Line) -> String {
    let (call, names) = l.named();
    format!("{call} ({})", names.join(", "))
}

/// The same call can mean two things by what goes along. Each of them is a first use of its own.
fn form(out: &Line, shape: &str) -> &'static str {
    let Some(b) = &out.body else { return "" };
    match (out.method, shape) {
        ("POST", wire::REGISTRATION) if b.get("csAccountId").is_none() => " (new account)",
        ("POST", "v1/devices/transfer") if b.get("locationId").is_none() => " (to the inventory)",
        ("POST", "v1/devices/confirm") if b.get("attemptId").is_some() => " (ID button)",
        ("POST", "v1/pending-customers") if b["customer"]["id"] == "" => " (new customer)",
        _ => "",
    }
}

/// Every change goes into the program's log: names of fields for what has to do with customers and accounts, ids for a
/// restart and an outlet, never a name of somebody and never a secret.
fn written(note: &str, r: &Result<Value, Trouble>) {
    match r {
        Ok(_) => tracing::info!(target: "ovrc", "sent {note}: taken"),
        Err(t) if matches!(t.kind, Kind::NotSent | Kind::SignedOut) && t.http == 0 => {}
        Err(t) => tracing::warn!(target: "ovrc", "sent {note}: {:?} {}/{}", t.kind, t.http, t.code),
    }
}
