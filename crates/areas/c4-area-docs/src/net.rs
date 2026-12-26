//! The way to the makers' public pages, as a good guest: only their own sites, only what somebody
//! opened, one request after the other with half a second between, and what `robots.txt` closes stays
//! closed. What a person opens passes what the program looks up by itself ([`Lanes`]). No sign-in, no cookie, and nothing about the person, a customer or a project is sent.

use crate::progress;
use crate::links::{join, known, sign_in, split};
use c4_ctx::c4_core::http::{self, Reply, Request};
use c4_ctx::AreaError;
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// Says that a program reads, and names nobody. The makers' sites answer it like a browser (tried on Dec 23, 2026).
pub(crate) const AGENT: &str = "Mozilla/5.0 (compatible; GuideReader/1.0)";
const PAUSE: Duration = Duration::from_millis(500);
/// A guide may be large and the line slow. It is given up when nothing came for this long, or after all this time.
const QUIET: Duration = Duration::from_secs(25);
const LONG: Duration = Duration::from_secs(20 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// The document. Redirects are followed.
    Get,
    /// Only whether it is there and where it leads. Nothing is followed.
    Head,
    /// A form, sent like the search page of the site does.
    Form(&'static str),
}

#[derive(Debug, Clone, Default)]
pub struct Got {
    pub status: u16,
    /// Every address on the way; the last one gave the answer.
    pub way: Vec<String>,
    /// Where a `Head` would lead.
    pub to: Option<String>,
    /// `application/pdf`, `text/html`...
    pub kind: String,
    pub body: Vec<u8>,
}

/// Why there is no document.
#[derive(Debug, Clone, PartialEq)]
pub enum Miss {
    Offline(String),
    Gone,
    /// The site asks programs to stay out.
    Closed(String),
    SignIn(String),
    /// Not one of the makers' sites.
    Outside(String),
    Odd(String),
}
impl From<Miss> for AreaError {
    fn from(m: Miss) -> AreaError {
        match m {
            Miss::Offline(what) => AreaError::new(502, "offline", format!("There is no way to the makers' site right now ({what}). What is saved on this computer still opens.")),
            Miss::Gone => AreaError::not_found("This guide is not on the maker's site any more."),
            Miss::Closed(host) => AreaError::new(403, "browser", format!("{host} lets only a browser open this page.")),
            Miss::SignIn(host) => AreaError::new(403, "sign_in", format!("{host} shows this page only after a dealer sign-in. It opens in the browser.")),
            Miss::Outside(host) => AreaError::new(403, "browser", format!("{host} is not a site of Control4 or Snap One. It opens in the browser.")),
            Miss::Odd(what) => AreaError::new(502, "refused", format!("The maker's site did not give this guide ({what}). Try again later.")),
        }
    }
}

pub type Ask<'a> = Pin<Box<dyn Future<Output = Result<Got, Miss>> + Send + 'a>>;

/// Where documents come from. Tests bring one of their own.
pub trait Net: Send + Sync {
    fn ask<'a>(&'a self, how: How, url: &'a str) -> Ask<'a>;
}

/// The one way out of this program; everybody waits at the same gate.
pub fn web() -> Arc<dyn Net> {
    static WEB: OnceLock<Arc<Web>> = OnceLock::new();
    WEB.get_or_init(|| Arc::new(Web { gate: Default::default(), lanes: Default::default(), tape: std::env::var_os("C4_DOCS_TAPE").map(PathBuf::from), out: std::env::var_os("C4_DOCS_OFFLINE").is_none() })).clone()
}

/// Who may ask next. One request at a time for what the program looks up by itself, and none of those begins while a
/// person waits for a guide. The person does not wait for a large download that runs already: the two may run side by
/// side, so there are never more than two.
#[derive(Default)]
struct Lanes {
    first: tokio::sync::Mutex<()>,
    later: tokio::sync::Mutex<()>,
    /// Persons who wait or whose request runs.
    persons: AtomicUsize,
    free: tokio::sync::Notify,
}
struct Turn<'a> {
    lanes: &'a Lanes,
    _lane: Option<tokio::sync::MutexGuard<'a, ()>>,
    first: bool,
}
impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if self.first && self.lanes.persons.fetch_sub(1, Relaxed) == 1 {
            self.lanes.free.notify_waiters();
        }
    }
}
impl Lanes {
    async fn turn(&self, first: bool) -> Turn<'_> {
        if first {
            self.persons.fetch_add(1, Relaxed);
            // Made before the wait: who gives up while waiting is counted out again.
            let mut t = Turn { lanes: self, _lane: None, first };
            t._lane = Some(self.first.lock().await);
            return t;
        }
        let lane = self.later.lock().await;
        self.quiet().await;
        Turn { lanes: self, _lane: Some(lane), first }
    }
    /// No person waits for something.
    async fn quiet(&self) {
        loop {
            let free = self.free.notified();
            tokio::pin!(free);
            free.as_mut().enable();
            if self.persons.load(Relaxed) == 0 {
                return;
            }
            free.await;
        }
    }
}
impl Turn<'_> {
    /// Before each single request of a longer way.
    async fn next(&self) {
        if !self.first {
            self.lanes.quiet().await;
        }
    }
}

struct Web {
    gate: Mutex<Gate>,
    lanes: Lanes,
    /// For work on this program: answers are kept in this folder and given again, so that trying
    /// things out never asks a site twice.
    tape: Option<PathBuf>,
    /// `C4_DOCS_OFFLINE=1`: nothing goes out, as on a job without internet.
    out: bool,
}
#[derive(Default)]
struct Gate {
    last: Option<Instant>,
    robots: HashMap<String, Vec<(bool, String)>>,
}

fn offline(e: impl std::fmt::Display) -> Miss {
    Miss::Offline(e.to_string())
}

/// A connection that counts what comes in.
struct Counted<S> {
    line: S,
    came: Arc<AtomicU64>,
    /// Who waits for it, and the head of the answer as long as it is not all here.
    way: Option<Arc<progress::Way>>,
    head: Option<Vec<u8>>,
}
impl<S> Counted<S> {
    /// The guide itself comes after the head, which says how long it is.
    fn tell(&mut self, new: &[u8]) {
        let Some(way) = &self.way else { return };
        let Some(head) = &mut self.head else { return way.came(new.len() as u64) };
        head.extend(new);
        let Some(end) = head.windows(4).position(|w| w == b"\r\n\r\n") else { return };
        let says = String::from_utf8_lossy(&head[..end]).to_ascii_lowercase();
        if let Some(n) = says.lines().find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok()) {
            way.long(n);
        }
        way.came((head.len() - end - 4) as u64);
        self.head = None;
    }
}
impl<S: AsyncRead + Unpin> AsyncRead for Counted<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let had = buf.filled().len();
        let r = Pin::new(&mut self.line).poll_read(cx, buf);
        self.came.fetch_add((buf.filled().len() - had) as u64, Relaxed);
        self.tell(&buf.filled()[had..]);
        r
    }
}
impl<S: AsyncWrite + Unpin> AsyncWrite for Counted<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.line).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.line).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.line).poll_shutdown(cx)
    }
}
/// Wait for `work` as long as something still comes in.
async fn patient<T>(came: &AtomicU64, quiet: Duration, work: impl Future<Output = Result<T, Miss>>) -> Result<T, Miss> {
    tokio::pin!(work);
    let (start, mut last) = (Instant::now(), 0);
    loop {
        if let Ok(r) = tokio::time::timeout(quiet, &mut work).await {
            return r;
        }
        let now = came.load(Relaxed);
        if now == last || start.elapsed() > LONG {
            return Err(offline("no answer in time"));
        }
        last = now;
    }
}

async fn exchange(how: How, host: &str, path: &str) -> Result<Reply, Miss> {
    let came = Arc::new(AtomicU64::new(0));
    let work = async {
        let tcp = tokio::time::timeout(Duration::from_secs(12), tokio::net::TcpStream::connect((host, 443))).await.map_err(|_| offline("no answer"))?.map_err(|_| offline(format!("{host} cannot be reached")))?;
        let s = c4_ctx::c4_core::trust::secure(host, tcp).await.map_err(offline)?;
        let method = match how {
            How::Get => "GET",
            How::Head => "HEAD",
            How::Form(_) => "POST",
        };
        let mut r = Request::new(method, host, path).header("User-Agent", AGENT).header("Accept", "*/*").header("Connection", "close");
        if let How::Form(form) = how {
            r = r.header("X-Requested-With", "XMLHttpRequest").header("Content-Type", "application/x-www-form-urlencoded").body(form.as_bytes().to_vec());
        }
        http::send(&mut Counted { line: s, came: came.clone(), way: progress::way(), head: Some(Vec::new()) }, &r).await.map_err(|_| offline("the connection broke off"))
    };
    patient(&came, QUIET, work).await
}

impl Web {
    /// Half a second after the last request, whoever made it.
    async fn pause(&self) {
        loop {
            let wait = {
                let mut gate = self.gate.lock().unwrap();
                let wait = gate.last.and_then(|l| PAUSE.checked_sub(l.elapsed())).filter(|w| !w.is_zero());
                if wait.is_none() {
                    gate.last = Some(Instant::now());
                }
                wait
            };
            match wait {
                Some(w) => tokio::time::sleep(w).await,
                None => return,
            }
        }
    }

    /// One request. The caller has its turn.
    async fn once(&self, how: How, url: &str) -> Result<Reply, Miss> {
        let (host, path) = split(url).ok_or(Miss::Gone)?;
        let kept = self.tape.as_ref().map(|t| {
            use sha2::Digest;
            t.join(hex::encode(&sha2::Sha256::digest(format!("{how:?} {url}"))[..10]))
        });
        if let Some(r) = kept.as_deref().and_then(replay) {
            return Ok(r);
        }
        if !self.out {
            return Err(offline("switched off"));
        }
        self.pause().await;
        progress::at(format!("Asking {host}"));
        let r = exchange(how, &host, &path).await;
        self.gate.lock().unwrap().last = Some(Instant::now());
        match &r {
            Ok(r) => tracing::info!(target: "docs", "{how:?} {host}{path}: {} ({} bytes)", r.status, r.body.len()),
            Err(e) => tracing::info!(target: "docs", "{how:?} {host}{path}: {e:?}"),
        }
        if let (Some(at), Ok(r)) = (kept, &r) {
            record(&at, url, r);
        }
        r
    }

    /// What the site lets programs open. A site that does not say allows it.
    async fn open_to_us(&self, turn: &Turn<'_>, host: &str, path: &str) -> Result<bool, Miss> {
        let known_rules = self.gate.lock().unwrap().robots.contains_key(host);
        if !known_rules {
            let mut at = format!("https://{host}/robots.txt");
            let mut rules = Vec::new();
            for _ in 0..4 {
                turn.next().await;
                let r = self.once(How::Get, &at).await?;
                match (r.status, r.header("Location").and_then(|l| join(&at, l))) {
                    (301..=308, Some(to)) if split(&to).is_some_and(|(h, _)| known(&h)) => at = to,
                    (200, _) => {
                        rules = robots(&r.text());
                        break;
                    }
                    _ => break,
                }
            }
            self.gate.lock().unwrap().robots.insert(host.to_string(), rules);
        }
        Ok(self.gate.lock().unwrap().robots.get(host).is_none_or(|r| allowed(r, path)))
    }
}

impl Net for Web {
    fn ask<'a>(&'a self, how: How, url: &'a str) -> Ask<'a> {
        Box::pin(async move {
            let turn = self.lanes.turn(progress::is_first()).await;
            let mut at = url.to_string();
            let mut way = Vec::new();
            for _ in 0..8 {
                let (host, path) = split(&at).ok_or(Miss::Gone)?;
                if sign_in(&host) || path.to_ascii_lowercase().contains("/login") {
                    return Err(Miss::SignIn(host));
                }
                if !known(&host) {
                    return Err(Miss::Outside(host));
                }
                if !self.open_to_us(&turn, &host, &path).await? {
                    return Err(Miss::Closed(host));
                }
                at = format!("https://{host}{path}");
                turn.next().await;
                let r = self.once(how, &at).await?;
                way.push(at.clone());
                let to = r.header("Location").and_then(|l| join(&at, l));
                match (r.status, to) {
                    (301..=303 | 307 | 308, Some(to)) => {
                        if how == How::Head {
                            return Ok(Got { status: r.status, way, to: Some(to), ..Default::default() });
                        }
                        at = to;
                    }
                    (200, _) => {
                        let kind = r.header("Content-Type").unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
                        return Ok(Got { status: 200, way, to: None, kind, body: r.body });
                    }
                    (404 | 410, _) => return Err(Miss::Gone),
                    (401, _) => return Err(Miss::SignIn(host)),
                    (403 | 429 | 503, _) => return Err(Miss::Odd(format!("{host} is busy or keeps programs out"))),
                    (n, _) => return Err(Miss::Odd(format!("answer {n}"))),
                }
            }
            Err(Miss::Odd("the address leads in circles".into()))
        })
    }
}

fn replay(at: &std::path::Path) -> Option<Reply> {
    let raw = std::fs::read(at).ok()?;
    let cut = raw.iter().position(|b| *b == b'\n')?;
    let head: serde_json::Value = serde_json::from_slice(&raw[..cut]).ok()?;
    let headers = head["headers"].as_array()?.iter().filter_map(|h| Some((h[0].as_str()?.to_string(), h[1].as_str()?.to_string()))).collect();
    Some(Reply { status: head["status"].as_u64()? as u16, reason: String::new(), headers, body: raw[cut + 1..].to_vec() })
}
fn record(at: &std::path::Path, url: &str, r: &Reply) {
    let keep: Vec<_> = r.headers.iter().filter(|(k, _)| ["location", "content-type"].contains(&k.to_ascii_lowercase().as_str())).collect();
    let mut out = serde_json::json!({ "url": url, "status": r.status, "headers": keep }).to_string().into_bytes();
    out.push(b'\n');
    out.extend(&r.body);
    let _ = std::fs::write(at, out);
}

/// The rules of `robots.txt` that are meant for everybody: allowed or not, and the path.
fn robots(text: &str) -> Vec<(bool, String)> {
    let (mut out, mut ours, mut names) = (Vec::new(), false, false);
    for l in text.lines() {
        let l = l.split('#').next().unwrap_or("").trim();
        let Some((k, v)) = l.split_once(':') else { continue };
        let v = v.trim();
        match k.trim().to_ascii_lowercase().as_str() {
            "user-agent" => {
                // Several names in a row share the rules that follow.
                ours = v == "*" || (names && ours);
                names = true;
            }
            k @ ("allow" | "disallow") => {
                names = false;
                if ours && !v.is_empty() {
                    out.push((k == "allow", v.to_string()));
                }
            }
            _ => {}
        }
    }
    out
}
/// The longest rule that fits decides.
fn allowed(rules: &[(bool, String)], path: &str) -> bool {
    rules.iter().filter(|(_, r)| fits(r, path)).max_by_key(|(yes, r)| (r.len(), *yes)).is_none_or(|(yes, _)| *yes)
}
fn fits(rule: &str, path: &str) -> bool {
    let (rule, end) = match rule.strip_suffix('$') {
        Some(r) => (r, true),
        None => (rule, false),
    };
    let mut parts = rule.split('*');
    let Some(mut rest) = path.strip_prefix(parts.next().unwrap_or("")) else { return false };
    for p in parts {
        match rest.find(p) {
            Some(i) => rest = &rest[i + p.len()..],
            None => return false,
        }
    }
    !end || rest.is_empty() || rule.ends_with('*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_doors_stay_closed() {
        let r = robots("User-agent: *\nDisallow: /private/ # no\nDisallow: /*?z=\nAllow: /private/open\n\nUser-agent: Other\nDisallow: /\n");
        for (path, yes) in [("/a", true), ("/private/x", false), ("/private/open/x", true), ("/a/b?z=1", false), ("/a/b?y=1", true)] {
            assert_eq!(allowed(&r, path), yes, "{path}");
        }
        assert!(allowed(&robots("User-agent: *\nDisallow:\n"), "/x"));
        assert!(!allowed(&robots("User-agent: a\nUser-agent: *\nDisallow: /x$"), "/x"));
        assert!(allowed(&robots("User-agent: *\nDisallow: /x$"), "/xy"));
    }

    #[tokio::test]
    async fn what_a_person_opens_passes_the_rest() {
        let l = Arc::new(Lanes::default());
        let said = Arc::new(Mutex::new(Vec::new()));
        // A large guide of "Save all" is on its way, and more of them wait.
        let running = l.turn(false).await;
        let (l2, s2) = (l.clone(), said.clone());
        let next = tokio::spawn(async move {
            let _t = l2.turn(false).await;
            s2.lock().unwrap().push("saved");
        });
        tokio::task::yield_now().await;
        let person = tokio::time::timeout(Duration::from_secs(5), l.turn(true)).await.expect("a person does not wait for it");
        drop(running);
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(said.lock().unwrap().is_empty(), "nothing new begins while the person waits");
        said.lock().unwrap().push("opened");
        drop(person);
        tokio::time::timeout(Duration::from_secs(5), next).await.expect("then it goes on").unwrap();
        assert_eq!(*said.lock().unwrap(), ["opened", "saved"]);
        // Who gives up while waiting does not stop the rest for good.
        let one = l.turn(true).await;
        assert!(tokio::time::timeout(Duration::from_millis(10), l.turn(true)).await.is_err());
        drop(one);
        tokio::time::timeout(Duration::from_secs(5), l.turn(false)).await.expect("nobody waits any more");
    }

    #[tokio::test]
    async fn the_head_of_an_answer_says_how_much_comes() {
        let o = progress::Opening::new("/nowhere/net-test".into(), "guide/a");
        let mut c = Counted { line: (), came: Default::default(), way: Some(o.way.clone()), head: Some(Vec::new()) };
        c.tell(b"HTTP/1.1 200 OK\r\nContent-Le");
        c.tell(b"ngth: 5000\r\n\r\nabc");
        c.tell(&[0; 997]);
        let v = progress::told("/nowhere/net-test".into(), "guide/a");
        assert_eq!((v["bytes"].as_u64(), v["total"].as_u64()), (Some(1000), Some(5000)));
    }

    #[tokio::test]
    async fn slow_is_not_dead() {
        let (came, quiet) = (AtomicU64::new(0), Duration::from_millis(40));
        // Something comes all the time: it may take longer than the wait.
        let slow = async {
            for _ in 0..12 {
                came.fetch_add(1, Relaxed);
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
            Ok(7)
        };
        assert_eq!(patient(&came, quiet, slow).await, Ok(7));
        came.store(0, Relaxed);
        let dead = async {
            tokio::time::sleep(Duration::from_secs(60)).await;
            Ok(7)
        };
        assert!(matches!(patient(&came, quiet, dead).await, Err(Miss::Offline(_))));
    }

    #[test]
    fn only_the_makers_sites() {
        for (h, ours) in [("docs.control4.com", true), ("ctrl4.co", true), ("help.snapone.com", true), ("control4.com.example.net", false), ("notcontrol4.com", false), ("example.com", false)] {
            assert_eq!(known(h), ours, "{h}");
        }
    }

    #[tokio::test]
    async fn strangers_and_signed_in_pages_are_never_asked() {
        // These end before any connection is made.
        let w = web();
        assert_eq!(w.ask(How::Get, "https://example.com/a").await.unwrap_err(), Miss::Outside("example.com".into()));
        assert_eq!(w.ask(How::Get, "https://tech.control4.com/s/article/Example").await.unwrap_err(), Miss::SignIn("tech.control4.com".into()));
        assert_eq!(w.ask(How::Get, "file:///etc/hosts").await.unwrap_err(), Miss::Gone);
    }
}
