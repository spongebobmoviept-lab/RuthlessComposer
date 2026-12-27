//! The Driver Library: every driver of the online database as a list on this computer, and the ones that were downloaded.
//!
//! A folder holds it, the same that `engine/driver_library.py` makes: `catalog.jsonl` (one line for each driver, as the
//! database gives it) and each file under the hash of its content (`ab/abcd.../name.c4z`). A folder that was filled
//! elsewhere is used as it is.
//!
//! The database is asked slowly, one thing after the other: it refuses who asks too fast. It never gives more than the
//! first 10,000 drivers of one question, so the whole list is put together from many smaller ones.

use crate::{driverfile, library, online};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};

const LIST: &str = "catalog.jsonl";
/// The most the database gives of one question, and of one page.
const REACH: usize = 10_000;
const PAGE: usize = 200;

/// One driver of the list, with what the page shows of it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Raw { filename: String, sha256: String, name: String, manufacturer: String, model: String, version: Value, creator: String, primary_proxy: String, proxy: Vec<String>, is_agent: bool, certified: bool, is_beta: bool, #[serde(rename = "minimumOSVersion")] min_os: Value, date_last_modified: Value }
#[derive(Debug, Clone, Default)]
struct Line { raw: Raw, version: String, hay: String }
impl Line {
    fn of(raw: Raw) -> Option<Line> {
        // The hash is a folder name here: nothing else may pass for one.
        if raw.sha256.len() != 64 || !raw.sha256.bytes().all(|b| b.is_ascii_hexdigit()) || !driverfile::is_driver_name(&raw.filename) || raw.filename.contains(['/', '\\']) { return None }
        let version = words(&raw.version);
        let hay = [&raw.filename, &raw.name, &raw.manufacturer, &raw.model, &raw.creator, &raw.proxy.join(" ")].map(|s| s.to_lowercase()).join(" ");
        Some(Line { version, hay, raw: Raw { sha256: raw.sha256.to_lowercase(), ..raw } })
    }
    fn at(&self, folder: &Path) -> PathBuf { place(folder, &self.raw.sha256, &self.raw.filename) }
}
fn words(v: &Value) -> String { v.as_str().map_or_else(|| if v.is_null() { String::new() } else { v.to_string() }, str::to_string) }
fn place(folder: &Path, sha: &str, file: &str) -> PathBuf { folder.join(&sha[..2]).join(sha).join(file) }

/// The library as it was read.
struct Shelf {
    folder: PathBuf,
    /// When the list was made.
    at: Option<SystemTime>,
    lines: Vec<Line>,
    /// What is on this computer: the hash, and the size.
    here: Mutex<HashMap<String, u64>>,
    /// Files that are here and are not on the list: older versions of its drivers, by file name.
    older: HashMap<String, Vec<String>>,
}
impl Shelf {
    fn here(&self) -> MutexGuard<'_, HashMap<String, u64>> { self.here.lock().unwrap_or_else(|e| e.into_inner()) }
    /// Reads list and folder. The big one, 25,000 drivers, takes some seconds.
    fn read(folder: PathBuf) -> Shelf {
        use std::io::BufRead;
        let list = folder.join(LIST);
        let at = std::fs::metadata(&list).and_then(|m| m.modified()).ok();
        let mut lines: Vec<Line> = vec![];
        let mut known: HashSet<String> = HashSet::new();
        if let Ok(f) = std::fs::File::open(&list) {
            for l in std::io::BufReader::with_capacity(1 << 20, f).lines().map_while(Result::ok) {
                if let Some(l) = serde_json::from_str::<Raw>(&l).ok().and_then(Line::of) { if known.insert(l.raw.filename.to_lowercase()) { lines.push(l) } }
            }
        }
        lines.sort_by_cached_key(|l| (l.raw.name.to_lowercase(), l.raw.filename.to_lowercase()));
        let here: HashMap<String, u64> = lines.iter().filter_map(|l| Some((l.raw.sha256.clone(), std::fs::metadata(l.at(&folder)).ok()?.len()))).collect();
        let on: HashSet<&str> = lines.iter().map(|l| l.raw.sha256.as_str()).collect();
        let mut older: HashMap<String, Vec<String>> = HashMap::new();
        let dirs = |p: &Path| std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().to_string(), e.path())).collect::<Vec<_>>();
        for (_, p) in dirs(&folder).into_iter().filter(|(n, _)| n.len() == 2) {
            for (sha, p) in dirs(&p).into_iter().filter(|(n, _)| n.len() == 64 && !on.contains(n.as_str())) {
                for (f, _) in dirs(&p).into_iter().filter(|(n, _)| driverfile::is_driver_name(n)) { older.entry(f.to_lowercase()).or_default().push(sha.clone()) }
            }
        }
        Shelf { folder, at, lines, here: Mutex::new(here), older }
    }
    fn state(&self, l: &Line) -> &'static str {
        if self.here().contains_key(&l.raw.sha256) { "here" } else if self.older.contains_key(&l.raw.filename.to_lowercase()) { "newer" } else { "missing" }
    }
}

/// The folder it is in.
fn folder(ctx: &Ctx) -> PathBuf { library::load_settings(ctx).shelf.map_or_else(library::shared_root, PathBuf::from) }
fn read_now() -> MutexGuard<'static, Option<Arc<Shelf>>> {
    static NOW: Mutex<Option<Arc<Shelf>>> = Mutex::new(None);
    NOW.lock().unwrap_or_else(|e| e.into_inner())
}
/// The library, read again when its folder or its list is another one.
async fn open(ctx: &Ctx) -> AreaResult<Arc<Shelf>> {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let f = folder(ctx);
    let at = std::fs::metadata(f.join(LIST)).and_then(|m| m.modified()).ok();
    if let Some(s) = read_now().as_ref().filter(|s| s.folder == f && s.at == at) { return Ok(s.clone()) }
    let s = Arc::new(tokio::task::spawn_blocking(move || Shelf::read(f)).await.map_err(|e| AreaError::internal(e.to_string()))?);
    *read_now() = Some(s.clone());
    Ok(s)
}

/// A file of the library, whole, when it is here.
pub(crate) async fn bytes_of(ctx: &Ctx, file: &str, sha: &str) -> Option<Vec<u8>> {
    let sha = sha.to_lowercase();
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) || file.contains(['/', '\\']) || !driverfile::is_driver_name(file) { return None }
    let b = tokio::fs::read(place(&folder(ctx), &sha, file)).await.ok()?;
    (library::sha256_hex(&b) == sha).then_some(b)
}
/// What the list says of a file, in the words of the database, when the file is here too.
pub(crate) async fn row(ctx: &Ctx, file: &str) -> Option<Value> {
    let s = open(ctx).await.ok()?;
    let l = s.lines.iter().find(|l| l.raw.filename.eq_ignore_ascii_case(file)).filter(|l| s.here().contains_key(&l.raw.sha256))?;
    Some(json!({ "filename": l.raw.filename, "sha256": l.raw.sha256, "version": l.version }))
}

/// The files that are here of drivers of this type, or whose name has the word in it: for the AI of the Workshop, which
/// looks how others did it.
pub(crate) async fn paths(ctx: &Ctx, like: &str) -> Vec<(String, PathBuf)> {
    let Ok(s) = open(ctx).await else { return vec![] };
    let like = like.trim().to_lowercase();
    let here = s.here();
    s.lines.iter().filter(|l| here.contains_key(&l.raw.sha256) && (like.is_empty() || l.raw.primary_proxy == like || l.hay.contains(&like))).map(|l| (l.raw.filename.clone(), l.at(&s.folder))).collect()
}

/// `shelf`: a part of the list, and how much of it is here.
pub async fn list(ctx: &Ctx, a: &Args) -> AreaResult {
    let s = open(ctx).await?;
    let q = a.str_or("q", "")?.to_lowercase();
    let q: Vec<&str> = q.split_whitespace().collect();
    let (show, kind, maker) = (a.str_or("show", "all")?, a.str_or("kind", "")?, a.str_or("maker", "")?);
    let (from, size) = (a.i64_or("from", 0)?.max(0) as usize, a.i64_or("size", 200)?.clamp(1, 100_000) as usize);
    let (mut kinds, mut makers): (BTreeMap<&str, usize>, BTreeMap<&str, usize>) = Default::default();
    let mut hit: Vec<(&Line, &str)> = vec![];
    let (mut count, mut newer) = (0, 0);
    for l in &s.lines {
        let is = s.state(l);
        if is == "here" { count += 1 } else if is == "newer" { newer += 1 }
        if show != "all" && show != is && !(show == "missing" && is == "newer") || !q.iter().all(|w| l.hay.contains(w)) { continue }
        let (k, m) = (if l.raw.is_agent { "agent" } else { l.raw.primary_proxy.as_str() }, l.raw.manufacturer.as_str());
        // Each filter counts what the other one leaves.
        if maker.is_empty() || maker.eq_ignore_ascii_case(m) { *kinds.entry(k).or_default() += 1 }
        if kind.is_empty() || kind == k { *makers.entry(m).or_default() += 1 }
        if (kind.is_empty() || kind == k) && (maker.is_empty() || maker.eq_ignore_ascii_case(m)) { hit.push((l, is)) }
    }
    let bytes: u64 = s.here().values().sum();
    let most = |m: BTreeMap<&str, usize>| { let mut v: Vec<_> = m.into_iter().filter(|x| !x.0.is_empty()).collect(); v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0))); v.into_iter().map(|(n, c)| json!({ "name": n, "n": c })).collect::<Vec<_>>() };
    let shas: Option<Vec<&str>> = a.bool_or("shas", false)?.then(|| hit.iter().filter(|h| h.1 != "here").map(|h| library::short(&h.0.raw.sha256)).collect());
    let missing = hit.iter().filter(|h| h.1 != "here").count();
    Ok(json!({
        "folder": s.folder, "usual": s.folder == library::shared_root(), "exists": s.folder.is_dir(),
        "listed_at": s.at.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs()),
        "known": s.lines.len(), "here": count, "newer": newer, "bytes": bytes, "total": hit.len(), "missing": missing, "kinds": most(kinds), "makers": most(makers), "shas": shas,
        // The database does not say how large its files are: what is here gives an idea of it.
        "about": if count >= 20 { Some(bytes / count as u64) } else { None },
        "left": wanted(ctx, &s.folder).len(),
        "results": hit.iter().skip(from).take(size).map(|(l, is)| { let r = &l.raw; json!({
            "sha": library::short(&r.sha256), "file": r.filename, "name": r.name, "manufacturer": r.manufacturer, "model": r.model, "version": l.version, "creator": r.creator, "proxy": r.primary_proxy, "agent": r.is_agent,
            "certified": r.certified, "beta": r.is_beta, "min_os": words(&r.min_os), "modified": words(&r.date_last_modified).get(..10).unwrap_or("").to_string(), "state": is, "size": s.here().get(&r.sha256),
        }) }).collect::<Vec<_>>(),
    }))
}

/// `shelf_folder`: another folder. Nothing is moved.
pub async fn choose(ctx: &Ctx, path: &str) -> AreaResult {
    idle()?;
    let p = crate::workshop::expand_home(path.trim());
    let usual = path.trim().is_empty() || p == library::shared_root();
    if !usual && !p.is_absolute() { return Err(AreaError::bad_request("Give the full path of a folder.")) }
    if !usual && !p.is_dir() { return Err(AreaError::not_found(format!("There is no folder {}.", p.display()))) }
    let mut s = library::load_settings(ctx);
    let was = s.shelf.clone().unwrap_or_default();
    s.shelf = (!usual).then(|| p.to_string_lossy().to_string());
    library::save_settings(ctx, &s)?;
    Ok(json!({ "folder": folder(ctx), "undo": [{ "op": "shelf_folder", "args": { "path": was } }] }))
}

// ---------------------------------------------------------------- the database, or a stand-in for it

type Later<T> = Pin<Box<dyn Future<Output = Result<T, AreaError>> + Send>>;
/// Whom the library asks. The tests have one of their own.
pub trait Site: Send + Sync {
    /// One page of the search.
    fn page(&self, query: Vec<(String, String)>) -> Later<Value>;
    /// The row of one file, with an address that works now.
    fn row(&self, file: String) -> Later<Option<Value>>;
    /// The file of a row, checked against its hash.
    fn body(&self, row: Value) -> Later<Vec<u8>>;
    /// The pause between two questions, and the first one after it was too fast.
    fn pace(&self) -> (Duration, Duration) { (Duration::from_millis(350), Duration::from_secs(60)) }
}
struct Real { os: String }
impl Site for Real {
    fn page(&self, query: Vec<(String, String)>) -> Later<Value> {
        let os = self.os.clone();
        Box::pin(async move { online::page(&os, &query.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>()).await })
    }
    fn row(&self, file: String) -> Later<Option<Value>> { let os = self.os.clone(); Box::pin(async move { online::by_name(&os, &file).await }) }
    fn body(&self, row: Value) -> Later<Vec<u8>> { Box::pin(async move { online::body(&row).await }) }
}

// ---------------------------------------------------------------- the long work

/// What runs, or ran last.
#[derive(Default)]
struct Work { id: u64, what: &'static str, state: &'static str, now: String, done: usize, total: usize, bytes: u64, began: Option<Instant>, took: f64, failed: Vec<(String, String)>, note: String, error: Option<String>, stop: Arc<AtomicBool> }
fn work() -> MutexGuard<'static, Work> {
    static WORK: OnceLock<Mutex<Work>> = OnceLock::new();
    WORK.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}
fn idle() -> AreaResult<()> {
    if work().state == "running" { Err(AreaError::conflict("The Driver Library is still at work. Wait for it, or stop it first.")) } else { Ok(()) }
}
/// `shelf_work`: how far it is.
pub fn state() -> Value {
    let w = work();
    json!({
        "id": w.id, "what": w.what, "state": if w.state.is_empty() { "idle" } else { w.state }, "now": w.now, "done": w.done, "total": w.total, "bytes": w.bytes,
        "seconds": if w.state == "running" { w.began.map_or(0.0, |b| b.elapsed().as_secs_f64()) } else { w.took }, "failed": w.failed.iter().map(|(f, why)| json!({ "file": f, "why": why })).collect::<Vec<_>>(), "note": w.note, "error": w.error,
    })
}
/// `shelf_stop`. It ends after the driver it is at; what is left stays on a list, for later.
pub fn stop() -> Value {
    let w = work();
    w.stop.store(true, Relaxed);
    json!({ "stopping": w.state == "running" })
}

/// Goes through the work: counts, waits between two questions, and notices Stop.
#[derive(Clone)]
struct Pace { gap: Duration, slow: Duration, stop: Arc<AtomicBool> }
const STOPPED: &str = "stopped";
impl Pace {
    fn halted(&self) -> bool { self.stop.load(Relaxed) }
    async fn rest(&self, time: Duration) -> Result<(), AreaError> {
        let end = Instant::now() + time;
        while Instant::now() < end {
            if self.halted() { return Err(AreaError::new(409, STOPPED, "Stopped.")) }
            tokio::time::sleep(Duration::from_millis(200).min(end - Instant::now())).await;
        }
        if self.halted() { Err(AreaError::new(409, STOPPED, "Stopped.")) } else { Ok(()) }
    }
    /// Asks. When it was too fast, or the line was gone for a moment, it waits and asks again, longer each time.
    async fn ask<T>(&self, f: impl Fn() -> Later<T>) -> Result<T, AreaError> {
        let mut wait = self.slow;
        for again in 0..6 {
            self.rest(self.gap).await?;
            match f().await {
                Err(e) if e.code == online::SLOW && again < 5 || e.code == "offline" && again < 2 => {
                    let was = std::mem::replace(&mut work().now, if e.code == online::SLOW { "The online database wants to be asked more slowly. Waiting a moment.".into() } else { "No answer. Trying again in a moment.".into() });
                    let r = self.rest(wait).await;
                    work().now = was;
                    r?;
                    wait = (wait * 2).min(Duration::from_secs(600).max(self.slow));
                }
                r => return r,
            }
        }
        Err(AreaError::new(502, online::SLOW, "The online driver database does not answer us for now. Try again in an hour."))
    }
}

/// Starts work that goes on by itself. `Err(stopped)` is no fault.
fn begin(ctx: &Ctx, what: &'static str, total: usize, site: &dyn Site, run: impl FnOnce(Pace) -> Pin<Box<dyn Future<Output = Result<String, AreaError>> + Send>>) -> AreaResult {
    let (gap, slow) = site.pace();
    let pace = {
        let mut w = work();
        if w.state == "running" { return Err(AreaError::conflict("The Driver Library is still at work. Wait for it, or stop it first.")) }
        *w = Work { id: w.id + 1, what, state: "running", total, began: Some(Instant::now()), ..Work::default() };
        Pace { gap, slow, stop: w.stop.clone() }
    };
    let (job, ctx) = (run(pace), ctx.clone());
    tokio::spawn(async move {
        let _work = c4_ctx::work::begin(if what == "list" { "The Driver Library reads its list" } else { "The Driver Library downloads drivers" });
        let r = job.await;
        {
            let mut w = work();
            w.took = w.began.map_or(0.0, |b| b.elapsed().as_secs_f64());
            w.now.clear();
            match r { Ok(note) => { w.state = "done"; w.note = note } Err(e) if e.code == STOPPED => w.state = "stopped", Err(e) => { w.state = "failed"; w.error = Some(e.message) } }
        }
        ctx.emit(crate::KEY, "shelf", state());
    });
    Ok(state())
}

/// `shelf_look`: the whole list anew.
pub async fn look(ctx: &Ctx, site: Arc<dyn Site>) -> AreaResult {
    idle()?;
    let s = open(ctx).await?;
    std::fs::create_dir_all(&s.folder)?;
    let s2 = site.clone();
    begin(ctx, "list", s.lines.len(), &*site, move |pace| Box::pin(async move {
        let seeds = s.lines.iter().map(|l| (l.raw.primary_proxy.clone(), l.raw.manufacturer.clone())).chain(library::known_names()).collect();
        let (mut new, missing) = enumerate(&*s2, &pace, seeds).await?;
        new.retain(|_, r| serde_json::from_value::<Raw>(r.clone()).ok().and_then(Line::of).is_some());
        if new.is_empty() { return Err(AreaError::new(502, "offline", "The online database gave an empty list. The old one is kept.")) }
        let (had, folder) = (s.lines.iter().map(|l| (l.raw.filename.to_lowercase(), l.raw.sha256.clone())).collect::<HashMap<_, _>>(), s.folder.clone());
        let fresh = new.iter().filter(|(f, r)| had.get(*f).is_none_or(|h| !h.eq_ignore_ascii_case(r["sha256"].as_str().unwrap_or("")))).count();
        let n = new.len();
        tokio::task::spawn_blocking(move || write_list(&folder, new, missing > 0)).await.map_err(|e| AreaError::internal(e.to_string()))??;
        Ok(format!("{n} drivers are on the list.{}{}", if had.is_empty() { String::new() } else { match fresh { 0 => " Nothing is new.".into(), 1 => " 1 is new or has a new version.".into(), k => format!(" {k} are new or have a new version.") } }, if missing > 0 { format!(" The database says that it has {missing} more, which it did not show.") } else { String::new() }))
    }))
}
type Rows = BTreeMap<String, Value>;
/// Every row of the database, by file name, and how many it did not show.
async fn enumerate(site: &dyn Site, pace: &Pace, seeds: BTreeSet<(String, String)>) -> Result<(Rows, usize), AreaError> {
    let (mut all, mut names) = (Rows::new(), Names::default());
    for (k, m) in seeds { for (v, to) in [(k, &mut names.kinds), (m, &mut names.makers)] { if !v.is_empty() { to.insert(v); } } }
    let mut missing = 0;
    let named = |k: &str, v: &str| (k.to_string(), v.to_string());
    let mut expect = 0;
    for certified in ["true", "false"] { for agent in ["false", "true"] {
        let part = vec![named("certified", certified), named("isAgent", agent)];
        let before = all.len();
        let total = pages(site, pace, &part, &mut all, &mut names).await?;
        expect += total;
        { let mut w = work(); w.total = w.total.max(expect) }
        // More than one question reaches: by its type, and a type that is still too many by its maker. A type or a maker
        // that comes up on the way is asked for as well.
        let (mut did, mut done) = (HashSet::new(), HashSet::new());
        while all.len() - before < total {
            let Some(kind) = names.kinds.iter().find(|k| !did.contains(*k)).cloned() else {
                let Some(maker) = names.makers.iter().find(|m| !done.contains(*m)).cloned() else { break };
                pages(site, pace, &[part.clone(), vec![named("manufacturer", &maker)]].concat(), &mut all, &mut names).await?;
                done.insert(maker);
                continue
            };
            let q = [part.clone(), vec![named("primaryProxy", &kind)]].concat();
            if pages(site, pace, &q, &mut all, &mut names).await? > REACH {
                for m in names.makers.clone() { pages(site, pace, &[q.clone(), vec![named("manufacturer", &m)]].concat(), &mut all, &mut names).await?; }
            }
            did.insert(kind);
        }
        missing += total.saturating_sub(all.len() - before);
    } }
    Ok((all, missing))
}
/// The types and makers to ask for.
#[derive(Default)]
struct Names { kinds: BTreeSet<String>, makers: BTreeSet<String> }
/// One question, page after page. Answers how many it has in all.
async fn pages(site: &dyn Site, pace: &Pace, query: &[(String, String)], all: &mut Rows, names: &mut Names) -> Result<usize, AreaError> {
    let (mut from, mut total) = (0, 0);
    loop {
        let q = [query.to_vec(), vec![("from".to_string(), from.to_string()), ("size".to_string(), PAGE.to_string())]].concat();
        let v = pace.ask(|| site.page(q.clone())).await?;
        let rows = v["results"].as_array().map_or(&[][..], |r| &r[..]);
        total = total.max(v["total"].as_u64().unwrap_or(0) as usize);
        for r in rows {
            for (k, to) in [("primaryProxy", &mut names.kinds), ("manufacturer", &mut names.makers)] { if let Some(v) = r[k].as_str().filter(|v| !v.is_empty()) { if !to.contains(v) { to.insert(v.to_string()); } } }
            if let Some(f) = r["filename"].as_str() { all.insert(f.to_lowercase(), r.clone()); }
        }
        { let mut w = work(); w.done = all.len(); w.now = query.iter().filter(|q| !matches!(&q.0[..], "certified" | "isAgent")).map(|q| q.1.replace('_', " ")).collect::<Vec<_>>().join(", ") }
        from += PAGE;
        if rows.is_empty() || from >= total || from + PAGE > REACH { return Ok(total) }
    }
}
/// Writes the list beside the old one and puts it in its place. `keep`: what only the old one has stays on it.
fn write_list(folder: &Path, mut rows: Rows, keep: bool) -> AreaResult<()> {
    use std::io::{BufRead, Write};
    let list = folder.join(LIST);
    if let Some(f) = if keep { std::fs::File::open(&list).ok() } else { None } {
        for l in std::io::BufReader::new(f).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&l) { if let Some(f) = v["filename"].as_str().map(str::to_lowercase) { rows.entry(f).or_insert(v); } }
        }
    }
    let tmp = folder.join("catalog.jsonl.tmp");
    let mut to = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
    for r in rows.values() { serde_json::to_writer(&mut to, r)?; to.write_all(b"\n")?; }
    to.into_inner().map_err(|e| AreaError::internal(e.to_string()))?.sync_all()?;
    std::fs::rename(&tmp, &list)?;
    Ok(())
}

/// What was to be downloaded and is not yet, for this folder.
fn wanted(ctx: &Ctx, folder: &Path) -> Vec<String> {
    let v: Value = ctx.data_dir(crate::KEY).ok().and_then(|d| std::fs::read(d.join("shelf-wanted.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if v["folder"] != json!(folder) { return vec![] }
    serde_json::from_value(v["files"].clone()).unwrap_or_default()
}
fn want(ctx: &Ctx, folder: &Path, files: &[String]) -> AreaResult<()> {
    let p = ctx.data_dir(crate::KEY)?.join("shelf-wanted.json");
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, json!({ "folder": folder, "files": files }).to_string())?;
    std::fs::rename(&tmp, &p)?;
    Ok(())
}
/// Puts a file into the folder, whole or not at all.
fn put(folder: &Path, file: &str, sha: &str, body: &[u8]) -> AreaResult<()> {
    if library::sha256_hex(body) != sha { return Err(AreaError::new(502, "damaged_download", format!("{file} did not arrive whole."))) }
    let p = place(folder, sha, file);
    let dir = p.parent().unwrap_or(folder);
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{file}.tmp"));
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, &p)?;
    if std::fs::metadata(&p)?.len() != body.len() as u64 { return Err(AreaError::not_confirmed(format!("{file} was not written whole. Check the free space on this computer."))) }
    Ok(())
}

/// `shelf_get`: chosen ones (`shas`), or what was left of the last time (`go_on`).
pub async fn get(ctx: &Ctx, shas: Vec<String>, go_on: bool, site: Arc<dyn Site>) -> AreaResult {
    idle()?;
    let s = open(ctx).await?;
    let ask: HashSet<String> = shas.iter().map(|x| library::short(x).to_lowercase()).collect();
    let left: HashSet<String> = if go_on { wanted(ctx, &s.folder).into_iter().map(|f| f.to_lowercase()).collect() } else { HashSet::new() };
    let todo: Vec<Line> = s.lines.iter().filter(|l| ask.contains(library::short(&l.raw.sha256)) || left.contains(&l.raw.filename.to_lowercase())).filter(|l| !s.here().contains_key(&l.raw.sha256)).cloned().collect();
    if todo.is_empty() { want(ctx, &s.folder, &[])?; return Err(AreaError::bad_request("There is nothing to download: these drivers are here already.")) }
    std::fs::create_dir_all(&s.folder)?;
    let (ctx2, s2) = (ctx.clone(), site.clone());
    begin(ctx, "get", todo.len(), &*site, move |pace| Box::pin(async move {
        let mut open: Vec<String> = todo.iter().map(|l| l.raw.filename.clone()).collect();
        want(&ctx2, &s.folder, &open)?;
        let (mut newer, mut ended) = (Rows::new(), Ok(()));
        let mut bad = vec![];
        for (i, l) in todo.iter().enumerate() {
            let file = &l.raw.filename;
            work().now = format!("{} {}", l.raw.manufacturer, l.raw.name).trim().to_string();
            match one(&*s2, &pace, &s, l).await {
                Ok((size, row)) => { let mut w = work(); w.done += 1; w.bytes += size; if let Some(r) = row { newer.insert(file.to_lowercase(), r); } }
                Err(e) if e.code == STOPPED || e.code == online::SLOW || e.code == "offline" => { ended = Err(e); break }
                Err(e) => { bad.push(file.clone()); work().failed.push((file.clone(), e.message)) }
            }
            open.retain(|f| f != file);
            if i % 20 == 19 { want(&ctx2, &s.folder, &open)? }
        }
        want(&ctx2, &s.folder, &[bad, open].concat())?;
        // A driver that got a new version since the list was made stands on it with that one.
        if !newer.is_empty() { let f = s.folder.clone(); tokio::task::spawn_blocking(move || write_list(&f, newer, true)).await.map_err(|e| AreaError::internal(e.to_string()))?? }
        ended?;
        let w = work();
        Ok(if w.failed.is_empty() { String::new() } else { format!("{} could not be downloaded.", w.failed.len()) })
    }))
}
/// One driver: how large it is, and its row when the database has a newer version than the list.
async fn one(site: &dyn Site, pace: &Pace, s: &Shelf, l: &Line) -> Result<(u64, Option<Value>), AreaError> {
    let file = &l.raw.filename;
    let row = pace.ask(|| site.row(file.clone())).await?.ok_or_else(|| AreaError::not_found("The online database does not have it any more."))?;
    let sha = row["sha256"].as_str().unwrap_or("").to_lowercase();
    if Line::of(serde_json::from_value(row.clone()).unwrap_or_default()).is_none_or(|l| !l.raw.filename.eq_ignore_ascii_case(file)) { return Err(AreaError::new(502, "strange", "The online database answered with something else.")) }
    let body = pace.ask(|| site.body(row.clone())).await?;
    let (folder, f, h) = (s.folder.clone(), file.clone(), sha.clone());
    let size = body.len() as u64;
    tokio::task::spawn_blocking(move || put(&folder, &f, &h, &body)).await.map_err(|e| AreaError::internal(e.to_string()))??;
    let new = sha != l.raw.sha256;
    s.here().insert(if new { l.raw.sha256.clone() } else { sha }, size);
    Ok((size, new.then_some(row)))
}

/// `shelf_remove`: the files of these drivers off this computer. The list keeps them, so they can be downloaded again.
pub async fn remove(ctx: &Ctx, shas: Vec<String>) -> AreaResult {
    idle()?;
    let s = open(ctx).await?;
    let (mut gone, mut freed, mut failed) = (0, 0, vec![]);
    for l in s.lines.iter().filter(|l| shas.iter().any(|x| library::same(&l.raw.sha256, x))) {
        let Some(size) = s.here().get(&l.raw.sha256).copied() else { continue };
        let p = l.at(&s.folder);
        match std::fs::remove_file(&p) {
            Ok(()) => {
                gone += 1;
                freed += size;
                s.here().remove(&l.raw.sha256);
                if let Some(d) = p.parent() { let _ = std::fs::remove_dir(d); }
            }
            Err(e) => failed.push(json!({ "file": l.raw.filename, "why": e.to_string() })),
        }
    }
    if s.folder == library::shared_root() { ctx.invalidate("drivers:library") }
    Ok(json!({ "removed": gone, "bytes": freed, "failed": failed }))
}

/// Runs an op with the real database.
pub async fn dispatch(op: &str, a: &Args, ctx: &Ctx) -> AreaResult {
    let site = || -> Arc<dyn Site> { Arc::new(Real { os: online::os_of(ctx, None) }) };
    match op {
        "shelf" => list(ctx, a).await,
        "shelf_work" => Ok(state()),
        "shelf_stop" => Ok(stop()),
        "shelf_folder" => choose(ctx, a.str("path")?).await,
        "shelf_look" => look(ctx, site()).await,
        "shelf_get" => get(ctx, if a.has("shas") { a.parse_key("shas")? } else { vec![] }, a.bool_or("go_on", false)?, site()).await,
        "shelf_remove" => remove(ctx, a.parse_key("shas")?).await,
        _ => Err(AreaError::unknown_op(crate::KEY, op)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use c4_ctx::CtxConfig;

    fn body_of(file: &str, version: u32) -> Vec<u8> { format!("<devicedata><name>{file}</name><version>{version}</version></devicedata>").into_bytes() }
    fn row_of(file: &str, version: u32, maker: &str, kind: &str, certified: bool) -> Value {
        json!({ "filename": file, "sha256": library::sha256_hex(&body_of(file, version)), "name": file.trim_end_matches(".c4z"), "manufacturer": maker, "model": "M", "version": version.to_string(), "primaryProxy": kind, "proxy": [kind], "isAgent": false, "certified": certified, "isBeta": false, "dateLastModified": "2026-09-29T10:00:00Z" })
    }
    /// The database as it behaves: the first 10,000 of a question, 200 at a time; refuses once who comes too fast.
    struct Stand { rows: Mutex<Vec<Value>>, asked: Mutex<Vec<String>>, refuse: AtomicBool, slow: Duration }
    impl Site for Stand {
        fn page(&self, q: Vec<(String, String)>) -> Later<Value> {
            self.asked.lock().unwrap().push(format!("{q:?}"));
            let get = |k: &str| q.iter().find(|x| x.0 == k).map(|x| x.1.clone());
            let (from, size): (usize, usize) = (get("from").unwrap().parse().unwrap(), get("size").unwrap().parse().unwrap());
            assert!(from + size <= REACH, "the database refuses that");
            let rows = self.rows.lock().unwrap();
            let hit: Vec<&Value> = rows.iter().filter(|r| ["certified", "isAgent", "primaryProxy", "manufacturer"].iter().all(|k| get(k).is_none_or(|v| words(&r[*k]) == v))).collect();
            let v = json!({ "total": hit.len(), "results": hit.iter().skip(from).take(size).collect::<Vec<_>>() });
            let no = self.refuse.swap(false, Relaxed);
            Box::pin(async move { if no { Err(AreaError::new(502, online::SLOW, "slowly")) } else { Ok(v) } })
        }
        fn row(&self, file: String) -> Later<Option<Value>> {
            self.asked.lock().unwrap().push(file.clone());
            let v = self.rows.lock().unwrap().iter().find(|r| r["filename"] == file.as_str()).cloned();
            Box::pin(async move { Ok(v) })
        }
        fn body(&self, row: Value) -> Later<Vec<u8>> {
            let b = body_of(row["filename"].as_str().unwrap(), row["version"].as_str().unwrap().parse().unwrap());
            Box::pin(async move { if row["model"] == "GONE" { Err(AreaError::new(502, "damaged_download", "It did not arrive whole.")) } else { Ok(b) } })
        }
        fn pace(&self) -> (Duration, Duration) { (Duration::ZERO, self.slow) }
    }
    async fn over() -> Value {
        for _ in 0..3000 { let v = state(); if v["state"] != "running" { return v } tokio::time::sleep(Duration::from_millis(10)).await }
        panic!("it never ended: {}", state());
    }

    // One test: the library and its work are one thing of the program.
    #[tokio::test(flavor = "multi_thread")]
    async fn from_an_empty_folder_to_a_whole_library() {
        let d = tempfile::tempdir().unwrap();
        let ctx = Ctx::new(CtxConfig { auto_connect: false, data_dir: d.path().join("data"), ..Default::default() });
        let own = d.path().join("drivers");
        std::fs::create_dir_all(&own).unwrap();
        let ask = |v: Value| { let ctx = ctx.clone(); async move { list(&ctx, &Args::new(v)).await.unwrap() } };
        assert!(choose(&ctx, "/there/is/nothing").await.is_err());
        choose(&ctx, own.to_str().unwrap()).await.unwrap();
        assert_eq!((&ask(json!({})).await["known"], &ask(json!({})).await["usual"]), (&json!(0), &json!(false)));

        // More televisions than one question reaches, of two makers, and one type that shows up only among the last ones.
        let mut rows: Vec<Value> = (0..10_300).map(|i| row_of(&format!("tv_{i:05}.c4z"), 1, if i % 2 == 0 { "Acme" } else { "Birch" }, "tv", true)).collect();
        rows.push(row_of("last_lamp.c4z", 1, "Zeta", "light_v2", true));
        // Nobody knows to ask for this one: the database shows it to no question, and only its count tells.
        rows.push(row_of("hidden.c4z", 1, "Nobody Knows", "type_nobody_knows", true));
        rows.push(row_of("own_fan.c4z", 3, "Acme", "fan", false));
        rows.push(json!({ "filename": "../evil.c4z", "sha256": "0".repeat(64), "certified": false, "isAgent": false }));
        let site = Arc::new(Stand { rows: Mutex::new(rows), asked: Mutex::default(), refuse: AtomicBool::new(true), slow: Duration::from_millis(1) });
        assert_eq!(look(&ctx, site.clone()).await.unwrap()["state"], "running");
        assert_eq!(choose(&ctx, "").await.unwrap_err().code, "conflict", "not while it works");
        let v = over().await;
        assert_eq!(v["state"], "done", "{v}");
        assert!(v["note"].as_str().unwrap().contains("it has 1 more, which it did not show"), "{v}");
        // A driver whose name leads out of the folder is not on it.
        let v = ask(json!({ "size": 1 })).await;
        assert_eq!((&v["known"], &v["here"], &v["total"], &v["kinds"][0], &v["makers"][0]), (&json!(10_302), &json!(0), &json!(10_302), &json!({ "name": "tv", "n": 10_300 }), &json!({ "name": "Acme", "n": 5151 })), "{v}");
        let v = ask(json!({ "q": "ACME fan", "shas": true })).await;
        assert_eq!((&v["total"], &v["results"][0]["file"], &v["results"][0]["state"]), (&json!(1), &json!("own_fan.c4z"), &json!("missing")));
        let short = v["shas"][0].as_str().unwrap().to_string();
        let fan = library::sha256_hex(&body_of("own_fan.c4z", 3));
        assert_eq!(short, fan[..16], "in full it would be taken for a key, and be hidden from an AI");

        // Download one, and use it without asking anybody.
        get(&ctx, vec![short], false, site.clone()).await.unwrap();
        let v = over().await;
        assert_eq!((&v["state"], &v["done"], &v["failed"]), (&json!("done"), &json!(1), &json!([])), "{v}");
        assert_eq!(bytes_of(&ctx, "own_fan.c4z", &fan).await.unwrap(), body_of("own_fan.c4z", 3));
        assert_eq!(row(&ctx, "OWN_fan.c4z").await.unwrap()["version"], "3");
        assert_eq!(row(&ctx, "tv_00001.c4z").await, None, "it is on the list, but not here");
        assert_eq!(ask(json!({ "show": "here" })).await["results"][0]["size"], json!(body_of("own_fan.c4z", 3).len()));
        assert_eq!(get(&ctx, vec![fan.clone()], false, site.clone()).await.unwrap_err().code, "bad_request", "it is here already");

        // Stopped on the way: what is left goes on later, and nothing is asked for twice.
        let some: Vec<String> = ask(json!({ "q": "tv_0000", "shas": true })).await["shas"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
        assert_eq!(some.len(), 10);
        // The third one is not whole.
        site.rows.lock().unwrap()[2]["model"] = json!("GONE");
        site.asked.lock().unwrap().clear();
        get(&ctx, some, false, site.clone()).await.unwrap();
        while state()["done"].as_u64().unwrap() < 4 && state()["state"] == "running" { tokio::time::sleep(Duration::from_micros(200)).await }
        stop();
        let first = over().await;
        if first["state"] == "stopped" {
            assert!(ask(json!({})).await["left"].as_u64().unwrap() > 0);
            get(&ctx, vec![], true, site.clone()).await.unwrap();
            over().await;
        }
        let v = ask(json!({ "q": "tv_0000", "shas": true })).await;
        assert_eq!((&v["missing"], &v["left"]), (&json!(1), &json!(1)), "the broken one: {v}");
        let asked = site.asked.lock().unwrap().clone();
        // Stop can come between the two questions about one driver: that one is asked again, and no other.
        let times: Vec<usize> = (0..10).filter(|i| *i != 2).map(|i| asked.iter().filter(|a| **a == format!("tv_{i:05}.c4z")).count()).collect();
        assert!(times.iter().all(|n| (1..=2).contains(n)) && times.iter().filter(|n| **n == 2).count() <= usize::from(first["state"] == "stopped"), "{asked:?}");

        // A newer version online: the list says so, the old one stays until the new one is here.
        *site.rows.lock().unwrap().iter_mut().find(|r| r["filename"] == "own_fan.c4z").unwrap() = row_of("own_fan.c4z", 4, "Acme", "fan", false);
        look(&ctx, site.clone()).await.unwrap();
        let v = over().await;
        assert!(v["note"].as_str().unwrap().contains("1 is new or has a new version."), "{v}");
        let v = ask(json!({ "show": "newer", "shas": true })).await;
        assert_eq!((&v["total"], &v["newer"], &v["results"][0]["version"]), (&json!(1), &json!(1), &json!("4")), "{v}");
        assert!(bytes_of(&ctx, "own_fan.c4z", &fan).await.is_some());

        // Off this computer again. The list keeps it.
        let one = library::sha256_hex(&body_of("tv_00001.c4z", 1));
        assert_eq!(remove(&ctx, vec![one.clone(), "../x".into()]).await.unwrap()["removed"], 1);
        let v = ask(json!({ "q": "tv_00001" })).await;
        assert_eq!((&v["results"][0]["state"], bytes_of(&ctx, "tv_00001.c4z", &one).await), (&json!("missing"), None));
        assert_eq!(bytes_of(&ctx, "../../x.c4z", &one).await, None);
    }
}
