//! The driver library on this PC.
//!
//! Driver files are found under a list of folders: the shared library folder
//! (`~/.local/share/c4composer/drivers`, where `engine/driver_library.py` keeps every
//! version by content), the Composer drivers folder (`~/Documents/Control4/Drivers`), the
//! standard drivers of a Composer that is installed here, and any folder the user adds. Each file is read once; what was read is kept in an index
//! file next to our settings, keyed by path, size and modified time.
//!
//! The built-in catalog (`data/driver-catalog.json`, written by `engine/driver_db.py`)
//! fills in drivers that are known by name but have no file on this PC.

use crate::driverfile::{self, Summary};
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const CATALOG: &str = include_str!("../data/driver-catalog.json");
const CACHE_KEY: &str = "drivers:library";
/// The driver files on this computer are others now. System Design keeps a list of them too, for its search.
pub(crate) fn changed(ctx: &Ctx) { ctx.invalidate(CACHE_KEY); ctx.invalidate("system:library") }

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Settings {
    /// Folders the user added.
    #[serde(default)]
    folders: Vec<String>,
    /// Built-in folders the user switched off.
    #[serde(default)]
    disabled: Vec<String>,
    /// Pinned driver file names (My Drivers > Pinned).
    #[serde(default)]
    pins: Vec<String>,
    /// Driver folders that are being worked on outside the workshop folder.
    #[serde(default)]
    pub(crate) workshop: Vec<String>,
    /// Driver files this program put on a controller that did not have them. They did not come with its software.
    #[serde(default)]
    pub(crate) put: Vec<Put>,
    /// The folder of the Driver Library, when it is not the usual one.
    #[serde(default)]
    pub(crate) shelf: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Put { pub host: String, pub file: String, pub version: String, pub sha: String }

#[derive(Debug, Deserialize)]
struct CatalogEntry {
    file: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    manufacturer: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    proxy: Option<String>,
    #[serde(default)]
    commands: Vec<Option<String>>,
    #[serde(default)]
    connections: Vec<Option<String>>,
}

/// One driver of the library: the newest file of that name, and every version we hold.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    /// `file` (there is a file on this PC) or `catalog` (known by name only).
    pub source: &'static str,
    /// The newest version.
    #[serde(flatten)]
    pub latest: Summary,
    /// Every version on this PC, newest first.
    pub versions: Vec<VersionRef>,
}

/// One file of a driver.
#[derive(Debug, Clone, Serialize)]
pub struct VersionRef {
    /// Driver version.
    pub version: String,
    /// Full path.
    pub path: String,
    /// Size in bytes.
    pub size: u64,
    /// Modified time of the file.
    pub mtime: i64,
    /// Content hash when known. Told in short.
    #[serde(serialize_with = "told")]
    pub sha: Option<String>,
    /// Where it came from: `online`, `controller`, `import`, `ours`. Empty when nobody wrote it down.
    pub source: String,
    /// The day it was added to the library.
    pub added: String,
    /// In how many places of this computer exactly this file lies.
    pub places: usize,
}

/// A content hash as it is given to others: its beginning. In full it looks like a network key, and those are taken out
/// of everything an AI or the log gets to see, so it could not be handed back.
pub fn short(sha: &str) -> &str { sha.get(..16).unwrap_or(sha) }
fn told<S: serde::Serializer>(sha: &Option<String>, s: S) -> Result<S::Ok, S::Error> { sha.as_deref().map(short).serialize(s) }
/// Whether this is the hash somebody handed back, in short or in full.
pub fn same(sha: &str, given: &str) -> bool { given.len() >= 12 && sha.starts_with(&given.to_ascii_lowercase()) }

/// The whole library, read once and kept.
#[derive(Debug, Default, Serialize)]
pub struct Library {
    /// The folders that were searched.
    pub roots: Vec<Value>,
    /// One entry per driver file name.
    pub drivers: Vec<Entry>,
    /// Files that could not be read: `{ path, error }`.
    pub unreadable: Vec<Value>,
    /// How many files were found.
    pub files: usize,
    /// How long the scan took.
    pub scan_ms: u128,
    /// What was looked at, to see later whether somebody copied a file into a folder by hand.
    #[serde(skip)]
    seen: c4_ctx::Seen,
}

/// Types and makers this program knows from its own catalog: the first questions for a list that is still empty.
pub(crate) fn known_names() -> std::collections::BTreeSet<(String, String)> {
    let all: Vec<CatalogEntry> = serde_json::from_str(CATALOG).unwrap_or_default();
    all.into_iter().flat_map(|e| { let m = e.manufacturer.unwrap_or_default(); e.proxy.unwrap_or_default().split([',', ' ']).map(|p| (p.to_string(), m.clone())).collect::<Vec<_>>() }).collect()
}

fn settings_path(ctx: &Ctx) -> AreaResult<PathBuf> {
    Ok(ctx.data_dir(crate::KEY)?.join("settings.json"))
}

pub(crate) fn load_settings(ctx: &Ctx) -> Settings {
    settings_path(ctx)
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub(crate) fn save_settings(ctx: &Ctx, s: &Settings) -> AreaResult<()> {
    let p = settings_path(ctx)?;
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    std::fs::rename(&tmp, &p)?;
    Ok(())
}

fn builtin_roots() -> Vec<(PathBuf, &'static str)> {
    const HERE: &str = "Drivers on this computer (every version kept)";
    // A copy with data of its own finds the usual ones too, and never writes there.
    let mut v: Vec<_> = c4_ctx::c4_core::place::drivers().into_iter().map(|d| (d, HERE)).collect();
    if let Some(d) = dirs::document_dir().or_else(|| dirs::home_dir().map(|h| h.join("Documents"))) {
        v.push((d.join("Control4").join("Drivers"), "Composer drivers folder"));
    }
    v.extend(composers().into_iter().map(|d| (d, "Drivers that came with Composer")));
    v
}

/// Control4's own drivers (its dimmers, keypads, controllers, modules) are not in the online database: they come with
/// Composer. Where one is installed on this computer, on Windows or in a Windows folder of Wine, they are read there.
fn composers() -> Vec<PathBuf> {
    let mut at: Vec<PathBuf> = ["ProgramFiles(x86)", "ProgramFiles"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect();
    if !cfg!(windows) {
        let mut disks: Vec<PathBuf> = std::env::var_os("WINEPREFIX").into_iter().map(PathBuf::from).collect();
        if let Some(h) = dirs::home_dir() {
            disks.push(h.join(".wine"));
            for inside in ["", "Games", ".cxoffice", ".local/share/wineprefixes", ".local/share/bottles/bottles", ".var/app/com.usebottles.bottles/data/bottles/bottles", "Library/Application Support/CrossOver/Bottles"] {
                for d in folders(&h.join(inside)) { disks.extend([d.join("prefix"), d]) }
            }
        }
        at.extend(disks.into_iter().map(|d| d.join("drive_c")).filter(|d| d.is_dir()).flat_map(|d| [d.join("Program Files (x86)"), d.join("Program Files")]));
    }
    let mut v: Vec<PathBuf> = at.iter().flat_map(|p| folders(&p.join("Control4").join("Shared"))).map(|d| d.join("Drivers").join("Virtual")).filter(|d| d.is_dir()).collect();
    v.sort();
    v.dedup();
    v
}
fn folders(p: &Path) -> Vec<PathBuf> { std::fs::read_dir(p).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect() }

fn version_key(v: &str) -> Vec<u64> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in v.chars() {
        if ch.is_ascii_digit() {
            cur.push(ch);
        } else if !cur.is_empty() {
            out.push(cur.parse().unwrap_or(0));
            cur.clear();
        }
    }
    if !cur.is_empty() {
        out.push(cur.parse().unwrap_or(0));
    }
    if out.is_empty() {
        out.push(0);
    }
    out
}

/// Compare two driver versions the way `driver_library.py` does (by their numbers).
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    version_key(a).cmp(&version_key(b))
}

fn sha_from_path(p: &Path) -> Option<String> {
    let dir = p.parent()?.file_name()?.to_str()?;
    if dir.len() == 64 && dir.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(dir.to_ascii_lowercase())
    } else {
        None
    }
}

/// The hash of a driver file: from the folder our own library keeps it in, else from its contents. Without it a version
/// could not be told from another one of the same name, and "take version 7" would take the newest.
fn sha_of(p: &Path) -> Option<String> { sha_from_path(p).or_else(|| std::fs::read(p).ok().map(|b| sha256_hex(&b))) }

fn scan(roots: Vec<(PathBuf, String, bool)>, index_path: PathBuf) -> Library {
    let origins = read_origins(&index_path.with_file_name("origins.json"));
    let t0 = std::time::Instant::now();
    let old: HashMap<String, Summary> = std::fs::read(&index_path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<Summary>>(&b).ok())
        .map(|v| v.into_iter().map(|s| (s.path.clone(), s)).collect())
        .unwrap_or_default();

    let mut all: Vec<Summary> = Vec::new();
    let mut unreadable: Vec<Value> = Vec::new();
    let mut root_info: Vec<Value> = Vec::new();
    let mut seen_paths: std::collections::HashSet<String> = Default::default();
    let mut reused = 0usize;
    // Rows from before every file had its hash.
    let mut hashed = 0usize;
    let mut seen = c4_ctx::Seen::default();

    for (root, label, builtin) in roots {
        let exists = root.is_dir();
        let mut count = 0usize;
        seen.note(&root);
        if exists {
            for e in walkdir::WalkDir::new(&root).max_depth(8).follow_links(false).into_iter().flatten() {
                if !e.file_type().is_file() {
                    if e.depth() > 0 && e.file_type().is_dir() {
                        seen.note(e.path());
                    }
                    continue;
                }
                let name = e.file_name().to_string_lossy().to_string();
                if !driverfile::is_driver_name(&name) {
                    continue;
                }
                seen.note(e.path());
                let path = e.path().to_string_lossy().to_string();
                if !seen_paths.insert(path.clone()) {
                    continue;
                }
                let meta = match e.metadata() {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                count += 1;
                if let Some(o) = old.get(&path) {
                    if o.size == meta.len() && o.mtime == mtime {
                        let mut s = o.clone();
                        s.root = root.to_string_lossy().to_string();
                        if s.sha.is_none() {
                            s.sha = sha_of(e.path());
                            hashed += 1;
                        }
                        all.push(s);
                        reused += 1;
                        continue;
                    }
                }
                match driverfile::load_path(e.path()).and_then(|l| driverfile::parse(&l.xml).map(|d| (l.kind, d))) {
                    Ok((kind, d)) => {
                        let mut s = driverfile::summarize(&d, &name, kind);
                        s.path = path;
                        s.size = meta.len();
                        s.mtime = mtime;
                        s.sha = sha_of(e.path());
                        s.root = root.to_string_lossy().to_string();
                        all.push(s);
                    }
                    Err(err) => unreadable.push(json!({ "path": path, "file": name, "error": err })),
                }
            }
        }
        root_info.push(json!({
            "path": root.to_string_lossy(),
            "label": label,
            "builtin": builtin,
            "exists": exists,
            "count": count,
        }));
    }

    if reused != all.len() || old.len() != all.len() || hashed > 0 {
        if let Ok(b) = serde_json::to_vec(&all) {
            let tmp = index_path.with_extension("json.tmp");
            if std::fs::write(&tmp, b).is_ok() {
                let _ = std::fs::rename(&tmp, &index_path);
            }
        }
    }

    let files = all.len();
    // group by file name; newest version first
    let mut groups: BTreeMap<String, Vec<Summary>> = BTreeMap::new();
    for s in all {
        groups.entry(s.file.to_ascii_lowercase()).or_default().push(s);
    }
    let mut drivers: Vec<Entry> = Vec::with_capacity(groups.len());
    for (_, mut v) in groups {
        v.sort_by(|a, b| compare_versions(&b.version, &a.version).then(b.mtime.cmp(&a.mtime)));
        // the same content found twice (two folders) is one version
        let mut versions: Vec<VersionRef> = Vec::new();
        for s in &v {
            let (source, added) = s.sha.as_ref().and_then(|h| origins.get(h)).cloned().unwrap_or_default();
            if let Some(sha) = &s.sha {
                if let Some(x) = versions.iter_mut().find(|x| x.sha.as_ref() == Some(sha)) {
                    x.places += 1;
                    continue;
                }
            }
            versions.push(VersionRef { version: s.version.clone(), path: s.path.clone(), size: s.size, mtime: s.mtime, sha: s.sha.clone(), source, added, places: 1 });
        }
        drivers.push(Entry { source: "file", latest: v.remove(0), versions });
    }

    // catalog-only entries
    let have: std::collections::HashSet<String> = drivers.iter().map(|d| d.latest.file.to_ascii_lowercase()).collect();
    if let Ok(cat) = serde_json::from_str::<Vec<CatalogEntry>>(CATALOG) {
        for c in cat {
            if have.contains(&c.file.to_ascii_lowercase()) {
                continue;
            }
            let kind = if c.file.to_ascii_lowercase().ends_with(".c4z") { "c4z" } else { "c4i" };
            drivers.push(Entry {
                source: "catalog",
                latest: Summary {
                    file: c.file,
                    kind: kind.into(),
                    name: c.name.unwrap_or_default(),
                    manufacturer: c.manufacturer.unwrap_or_default(),
                    model: c.model.unwrap_or_default(),
                    proxies: c
                        .proxy
                        .unwrap_or_default()
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect(),
                    n_commands: c.commands.len(),
                    // a command without a name is counted, not listed
                    n_connections: c.connections.len(),
                    commands: c.commands.into_iter().flatten().collect(),
                    connections: c.connections.into_iter().flatten().collect(),
                    ..Default::default()
                },
                versions: Vec::new(),
            });
        }
    }
    drivers.sort_by(|a, b| {
        let ka = (a.latest.name.to_lowercase(), a.latest.file.to_lowercase());
        let kb = (b.latest.name.to_lowercase(), b.latest.file.to_lowercase());
        ka.cmp(&kb)
    });

    Library { roots: root_info, drivers, unreadable, files, scan_ms: t0.elapsed().as_millis(), seen }
}

fn roots_for(s: &Settings) -> Vec<(PathBuf, String, bool)> {
    let mut v: Vec<(PathBuf, String, bool)> = builtin_roots()
        .into_iter()
        .filter(|(p, _)| !s.disabled.contains(&p.to_string_lossy().to_string()))
        .map(|(p, l)| (p, l.to_string(), true))
        .collect();
    for f in &s.folders {
        let p = PathBuf::from(f);
        if !v.iter().any(|(x, _, _)| *x == p) {
            v.push((p, "Added folder".to_string(), false));
        }
    }
    v
}

/// The driver files of one folder as a library of its own.
pub fn of_folder(dir: &Path) -> Library {
    let mut l = scan(vec![(dir.to_path_buf(), String::new(), true)], dir.join("index.json"));
    l.drivers.retain(|d| d.source == "file");
    l
}

/// The library, read from disk at most once per ten minutes (or after `rescan`).
pub async fn get(ctx: &Ctx) -> AreaResult<Arc<Library>> {
    let s = load_settings(ctx);
    let roots = roots_for(&s);
    // The number goes up when the index holds something new about each file.
    let index = ctx.data_dir(crate::KEY)?.join("index-2.json");
    let _ = std::fs::remove_file(index.with_file_name("index.json"));
    ctx.cached(CACHE_KEY, Duration::from_secs(600), || async move {
        tokio::task::spawn_blocking(move || scan(roots, index))
            .await
            .map_err(|e| AreaError::internal(format!("Reading the driver files stopped unexpectedly ({e}).")))
    })
    .await
}

/// `library`: every driver known on this PC, the folders, and the pinned names. Read again when a file came or went since.
pub async fn library(ctx: &Ctx, rescan: bool) -> AreaResult {
    if rescan {
        changed(ctx);
    }
    let mut lib = get(ctx).await?;
    let was = lib.clone();
    if !tokio::task::spawn_blocking(move || was.seen.same()).await.unwrap_or(true) {
        changed(ctx);
        lib = get(ctx).await?;
    }
    let s = load_settings(ctx);
    let on_disk = lib.drivers.iter().filter(|d| d.source == "file").count();
    Ok(json!({
        "roots": lib.roots,
        "drivers": lib.drivers,
        "unreadable": lib.unreadable,
        "pins": s.pins,
        "stats": {
            "drivers": lib.drivers.len(),
            "with_file": on_disk,
            "catalog_only": lib.drivers.len() - on_disk,
            "files": lib.files,
            "scan_ms": lib.scan_ms,
        },
    }))
}

fn hay(s: &Summary) -> String {
    format!("{} {} {} {} {} {} {}", s.file, s.name, s.manufacturer, s.model, s.creator, s.proxies.join(" "), s.categories.join(" "))
        .to_lowercase()
}

/// `search`: find drivers by words and filters. The same matching the UI does, for the API
/// and for an AI.
pub async fn search(ctx: &Ctx, a: &c4_ctx::Args) -> AreaResult {
    let lib = get(ctx).await?;
    let q = a.str_or("q", "")?.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let manufacturer = a.opt_str("manufacturer")?.map(|s| s.to_lowercase());
    let proxy = a.opt_str("proxy")?.map(|s| s.to_lowercase());
    let category = a.opt_str("category")?.map(|s| s.to_lowercase());
    let control = a.opt_str("control")?.map(|s| s.to_lowercase());
    let agents = a.opt_bool("agents")?;
    let with_file = a.bool_or("with_file", false)?;
    let from = a.i64_or("from", 0)?.max(0) as usize;
    let size = a.i64_or("size", 50)?.clamp(1, 500) as usize;

    let mut hits: Vec<(i32, &Entry)> = Vec::new();
    for d in &lib.drivers {
        let s = &d.latest;
        if with_file && d.source != "file" {
            continue;
        }
        if let Some(m) = &manufacturer {
            if s.manufacturer.to_lowercase() != *m {
                continue;
            }
        }
        if let Some(p) = &proxy {
            if !s.proxies.iter().any(|x| x.to_lowercase() == *p) {
                continue;
            }
        }
        if let Some(c) = &category {
            if !s.categories.iter().any(|x| x.to_lowercase() == *c) {
                continue;
            }
        }
        if let Some(c) = &control {
            if s.control.to_lowercase() != *c {
                continue;
            }
        }
        if let Some(ag) = agents {
            if s.agent != ag {
                continue;
            }
        }
        let h = hay(s);
        let name = s.name.to_lowercase();
        let mut score = 0;
        let mut ok = true;
        for w in &words {
            if name.starts_with(w) {
                score += 30;
            } else if name.contains(w) || s.model.to_lowercase().contains(w) {
                score += 20;
            } else if h.contains(w) {
                score += 10;
            } else if s.commands.iter().any(|c| c.to_lowercase().contains(w)) {
                score += 2;
            } else if s.connections.iter().any(|c| c.to_lowercase().contains(w)) {
                score += 1;
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            hits.push((score, d));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0));
    let total = hits.len();
    let results: Vec<Value> = hits.into_iter().skip(from).take(size).map(|(_, d)| {
        let mut v = json!(d);
        // A part of a device, not a device: said before anybody adds it.
        if let Some(why) = c4_core::drivers::no_device_behind(&d.latest.file) { v["no_device"] = json!(why) }
        v
    }).collect();
    Ok(json!({ "total": total, "from": from, "size": size, "results": results }))
}

/// Find one driver of the library by file name (newest version), or `None`.
pub fn find<'a>(lib: &'a Library, file: &str) -> Option<&'a Entry> {
    let f = file.to_ascii_lowercase();
    lib.drivers.iter().find(|d| d.latest.file.to_ascii_lowercase() == f)
}

pub(crate) fn check_driver_path(path: &str) -> AreaResult<PathBuf> {
    let p = PathBuf::from(path);
    if !p.is_absolute() {
        return Err(AreaError::bad_request("Give the full path of the driver file."));
    }
    let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if !driverfile::is_driver_name(name) {
        return Err(AreaError::bad_request("Driver files end in .c4i or .c4z."));
    }
    if !p.is_file() {
        let mut found = in_short(&p);
        return match found.len() {
            1 => Ok(found.remove(0)),
            0 => Err(AreaError::not_found(format!("There is no file at {path}."))),
            n => Err(AreaError::bad_request(format!("{n} versions of {name} fit that path. Put the sha of the one you want in the place of {}.", c4_core::redact::HIDDEN))),
        };
    }
    Ok(p)
}
/// The library keeps every version in a folder with its hash as the name. An AI gets such a path with that folder
/// hidden, or knows the hash in short: the files it can mean.
fn in_short(p: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else { return vec![] };
    let given = dir.file_name().and_then(|d| d.to_str()).unwrap_or("");
    let all = dir.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path().join(name));
    all.filter(|f| sha_from_path(f).is_some_and(|s| given == c4_core::redact::HIDDEN || same(&s, given)) && f.is_file()).collect()
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(bytes))
}

/// Read documentation for a loaded driver: from the archive, or the inline text.
/// How much text a reader would see in an HTML page (tags, styles and scripts left out).
fn visible_len(html: &str) -> usize {
    let mut t = html.to_string();
    for pat in [r"(?is)<(style|noscript|head)\b.*?</(style|noscript|head)\s*>", r"(?s)<[^>]*>"] {
        if let Ok(re) = regex::Regex::new(pat) {
            t = re.replace_all(&t, " ").into_owned();
        }
    }
    t.split_whitespace().map(|w| w.len()).sum()
}

fn documentation(d: &Value, members: &[driverfile::Member], member: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Value {
    let doc = match d.get("documentation") {
        Some(v) if !v.is_null() => v,
        _ => return Value::Null,
    };
    let file = doc.get("file").and_then(|x| x.as_str()).unwrap_or("");
    let inline = doc.get("inline").and_then(|x| x.as_str()).unwrap_or("");
    if !file.is_empty() {
        let first = match member(file) {
            Ok(b) => driverfile::shape_doc(file, &b),
            Err(e) => json!({ "kind": "missing", "source": file, "text": e, "html": Value::Null }),
        };
        // A page that is drawn by scripts shows nothing without them. Many drivers also
        // pack a plain copy of the same text: prefer that one.
        let thin = match first["kind"].as_str() {
            Some("html") => visible_len(first["html"].as_str().unwrap_or("")) < 200,
            Some("missing") => true,
            _ => false,
        };
        if thin {
            for cand in ["documentation.md", "documentation.rtf", "documentation.txt", "readme.md", "readme.txt"] {
                let found = members.iter().find(|m| {
                    let n = m.name.to_ascii_lowercase();
                    n == cand || n.ends_with(&format!("/{cand}"))
                });
                if let Some(m) = found {
                    if let Ok(b) = member(&m.name) {
                        return driverfile::shape_doc(&m.name, &b);
                    }
                }
            }
        }
        return first;
    }
    if !inline.is_empty() {
        return driverfile::shape_doc("inside the driver file", inline.as_bytes());
    }
    Value::Null
}

fn lua_listing(d: &Value, members: &[driverfile::Member], member: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Value {
    let script = match d.get("script") {
        Some(v) if !v.is_null() => v,
        _ => return Value::Null,
    };
    let file = script.get("file").and_then(|x| x.as_str()).unwrap_or("");
    let encrypted = script.get("encrypted").and_then(|x| x.as_bool()).unwrap_or(false);
    let lua_files: Vec<&driverfile::Member> = members.iter().filter(|m| m.name.to_ascii_lowercase().contains(".lua")).collect();
    let mut out = json!({
        "file": file,
        "encrypted": encrypted,
        "files": lua_files,
        "source": Value::Null,
        "note": Value::Null,
    });
    if encrypted {
        out["note"] = json!("The Lua code of this driver is encrypted by its author and cannot be shown.");
    } else if !file.is_empty() {
        match member(file) {
            Ok(b) => {
                let text = driverfile::decode_text(&b);
                if text.bytes().take(2000).any(|c| c == 0) {
                    out["note"] = json!("The Lua code of this driver is compiled and cannot be shown as text.");
                } else {
                    out["source"] = json!(text);
                }
            }
            Err(e) => out["note"] = json!(e),
        }
    }
    out
}

fn full(name: &str, loaded: driverfile::Loaded, member: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> AreaResult {
    let d = driverfile::parse(&loaded.xml).map_err(AreaError::bad_request)?;
    let summary = driverfile::summarize(&d, name, loaded.kind);
    let doc = documentation(&d, &loaded.members, member);
    let lua = lua_listing(&d, &loaded.members, member);
    let xml = if loaded.xml.len() > 600_000 {
        format!("{}\n<!-- cut: the file is {} bytes long -->", &loaded.xml[..loaded.xml.char_indices().take_while(|(i, _)| *i < 600_000).last().map(|(i, c)| i + c.len_utf8()).unwrap_or(0)], loaded.xml.len())
    } else {
        loaded.xml
    };
    Ok(json!({
        "file": name,
        "kind": loaded.kind,
        "summary": summary,
        "driver": d,
        "members": loaded.members,
        "documentation": doc,
        "lua": lua,
        "xml": xml,
    }))
}

/// `file`: read one driver file on this PC, in full.
pub async fn file(ctx: &Ctx, path: Option<&str>, name: Option<&str>) -> AreaResult {
    let path: String = match (path, name) {
        (Some(p), _) => p.to_string(),
        (None, Some(n)) => {
            let lib = get(ctx).await?;
            let e = find(&lib, n).ok_or_else(|| AreaError::not_found(format!("{n} is not on this computer.")))?;
            if e.source != "file" {
                return Ok(json!({ "file": e.latest.file, "kind": e.latest.kind, "catalog_only": true, "summary": e.latest,
                    "note": "This driver is known by name only: there is no file for it on this PC, so its details cannot be shown." }));
            }
            e.latest.path.clone()
        }
        _ => return Err(AreaError::bad_request("Give a path or a file name.")),
    };
    let p = check_driver_path(&path)?;
    tokio::task::spawn_blocking(move || -> AreaResult {
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
        let loaded = driverfile::load_path(&p).map_err(AreaError::bad_request)?;
        let meta = std::fs::metadata(&p)?;
        let pp = p.clone();
        let member = move |m: &str| driverfile::read_member(&pp, m);
        let mut v = full(&name, loaded, &member)?;
        v["path"] = json!(p.to_string_lossy());
        v["size"] = json!(meta.len());
        if meta.len() <= 64 * 1024 * 1024 {
            if let Ok(b) = std::fs::read(&p) {
                v["sha256"] = json!(sha256_hex(&b));
            }
        }
        Ok(v)
    })
    .await
    .map_err(|e| AreaError::internal(format!("Reading the file stopped unexpectedly ({e}).")))?
}

/// `inspect_upload`: read a driver file sent by the browser (base64).
pub async fn inspect_upload(name: &str, data_b64: &str) -> AreaResult {
    use base64::Engine;
    if !driverfile::is_driver_name(name) {
        return Err(AreaError::bad_request("Driver files end in .c4i or .c4z."));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data_b64.trim())
        .map_err(|_| AreaError::bad_request("The file did not arrive whole. Try again, or open it by its path."))?;
    let name = Path::new(name).file_name().and_then(|s| s.to_str()).unwrap_or(name).to_string();
    tokio::task::spawn_blocking(move || -> AreaResult {
        let loaded = driverfile::load_bytes(&name, &bytes).map_err(AreaError::bad_request)?;
        let b2 = bytes.clone();
        let member = move |m: &str| driverfile::read_member_bytes(&b2, m);
        let mut v = full(&name, loaded, &member)?;
        v["path"] = Value::Null;
        v["size"] = json!(bytes.len());
        v["sha256"] = json!(sha256_hex(&bytes));
        Ok(v)
    })
    .await
    .map_err(|e| AreaError::internal(format!("Reading the file stopped unexpectedly ({e}).")))?
}

/// `browse`: folders and driver files (`all`: every file) in one folder of this PC, for the file picker.
pub async fn browse(path: Option<&str>, all: bool) -> AreaResult {
    let dir = match path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
        _ => dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")),
    };
    if !dir.is_absolute() {
        return Err(AreaError::bad_request("Give the full path of a folder."));
    }
    if !dir.is_dir() {
        return Err(AreaError::not_found(format!("There is no folder at {}.", dir.to_string_lossy())));
    }
    tokio::task::spawn_blocking(move || -> AreaResult {
        let mut folders = Vec::new();
        let mut files = Vec::new();
        let rd = std::fs::read_dir(&dir).map_err(|e| AreaError::bad_request(format!("That folder cannot be opened ({e}).")))?;
        for e in rd.flatten().take(20_000) {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            let is_dir = ft.is_dir() || (ft.is_symlink() && e.path().is_dir());
            if is_dir {
                folders.push(json!({ "name": name, "path": e.path().to_string_lossy() }));
            } else if all || driverfile::is_driver_name(&name) {
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                files.push(json!({ "name": name, "path": e.path().to_string_lossy(), "size": size }));
            }
        }
        let key = |v: &Value| v["name"].as_str().unwrap_or("").to_lowercase();
        folders.sort_by_key(key);
        files.sort_by_key(key);
        Ok(json!({
            "path": dir.to_string_lossy(),
            "parent": dir.parent().map(|p| p.to_string_lossy().to_string()),
            "folders": folders,
            "files": files,
        }))
    })
    .await
    .map_err(|e| AreaError::internal(format!("Listing the folder stopped unexpectedly ({e}).")))?
}

/// `folder_add` / `folder_remove`: change which folders are searched.
pub async fn folder_change(ctx: &Ctx, path: &str, add: bool) -> AreaResult {
    let path = path.trim().trim_end_matches('/').to_string();
    let p = PathBuf::from(&path);
    let mut s = load_settings(ctx);
    let builtin = builtin_roots().into_iter().any(|(b, _)| b == p);
    if add {
        if !p.is_absolute() || !p.is_dir() {
            return Err(AreaError::bad_request(format!("There is no folder at {path}.")));
        }
        if builtin {
            s.disabled.retain(|d| *d != path);
        } else if !s.folders.contains(&path) {
            s.folders.push(path);
        }
    } else if builtin {
        if !s.disabled.contains(&path) {
            s.disabled.push(path);
        }
    } else {
        s.folders.retain(|f| *f != path);
    }
    save_settings(ctx, &s)?;
    changed(ctx);
    library(ctx, false).await
}

/// `pins`: only the short list. Reads one small file, so any page may ask for it at any time.
pub fn pins(ctx: &Ctx) -> AreaResult { Ok(json!({ "pins": load_settings(ctx).pins })) }

/// `pin` / `unpin`: the user's own short list (My Drivers > Pinned).
pub async fn pin_change(ctx: &Ctx, file: &str, pin: bool) -> AreaResult {
    let mut s = load_settings(ctx);
    let key = file.to_ascii_lowercase();
    s.pins.retain(|p| p.to_ascii_lowercase() != key);
    if pin {
        s.pins.push(file.to_string());
    }
    save_settings(ctx, &s)?;
    Ok(json!({ "pins": s.pins }))
}

// ---------------------------------------------------------------------------- adding, copying, backing up

/// Content hash to (where it came from, the day).
type Origins = HashMap<String, (String, String)>;
fn read_origins(p: &Path) -> Origins {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
static ORIGINS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A driver file that is now in the library.
#[derive(Debug, Clone, Serialize)]
pub struct Added {
    /// File name.
    pub file: String,
    /// Driver name.
    pub name: String,
    /// Driver version.
    pub version: String,
    /// Full path in the library.
    pub path: String,
    /// Content hash.
    pub sha: String,
    /// True when exactly this file was there before.
    pub already: bool,
}

/// Where new driver files are kept.
pub(crate) fn shared_root() -> PathBuf { c4_ctx::c4_core::place::drivers().swap_remove(0) }

/// Put one file in the library folder. Kept by content, so two versions of the same name
/// never overwrite each other. The layout is the one of `engine/driver_library.py`.
fn store(root: &Path, file: &str, bytes: &[u8]) -> AreaResult<Added> {
    let file = Path::new(file).file_name().and_then(|n| n.to_str()).filter(|n| driverfile::is_driver_name(n)).ok_or_else(|| AreaError::bad_request("Driver files end in .c4i or .c4z."))?;
    let l = driverfile::load_bytes(file, bytes).map_err(|e| AreaError::bad_request(format!("{file}: {e}")))?;
    let d = driverfile::parse(&l.xml).map_err(|e| AreaError::bad_request(format!("{file}: {e}")))?;
    let sum = driverfile::summarize(&d, file, l.kind);
    let sha = sha256_hex(bytes);
    if !root.is_dir() {
        std::fs::create_dir_all(root)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    let dir = root.join(&sha[..2]).join(&sha);
    let path = dir.join(file);
    let already = std::fs::read(&path).map(|b| sha256_hex(&b) == sha).unwrap_or(false);
    if !already {
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!("{file}.tmp"));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &path)?;
        if sha256_hex(&std::fs::read(&path)?) != sha {
            return Err(AreaError::not_confirmed(format!("{file} was not written whole. Check the free space on this computer.")));
        }
    }
    Ok(Added { file: file.into(), name: sum.name, version: sum.version, path: path.to_string_lossy().into(), sha, already })
}

fn note_origin(ctx: &Ctx, added: &[&Added], source: &str) -> AreaResult<()> {
    let _one = ORIGINS.lock().unwrap_or_else(|e| e.into_inner());
    let p = ctx.data_dir(crate::KEY)?.join("origins.json");
    let mut all = read_origins(&p);
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    for a in added {
        all.entry(a.sha.clone()).or_insert_with(|| (source.to_string(), day.clone()));
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&all)?)?;
    std::fs::rename(&tmp, &p)?;
    Ok(())
}

/// Keep one file in the library.
pub async fn add_bytes(ctx: &Ctx, file: &str, bytes: Vec<u8>, source: &str) -> AreaResult<Added> {
    let (root, file) = (shared_root(), file.to_string());
    let a = tokio::task::spawn_blocking(move || store(&root, &file, &bytes)).await.map_err(|e| AreaError::internal(e.to_string()))??;
    note_origin(ctx, &[&a], source)?;
    changed(ctx);
    Ok(a)
}

/// `import`: driver files, and every driver file in folders, into the library.
pub async fn import(ctx: &Ctx, paths: Vec<String>) -> AreaResult {
    if paths.is_empty() {
        return Err(AreaError::bad_request("Give at least one file or folder."));
    }
    let root = shared_root();
    let (added, failed) = tokio::task::spawn_blocking(move || {
        let (mut added, mut failed): (Vec<Added>, Vec<Value>) = Default::default();
        for p in &paths {
            let top = Path::new(p);
            if !top.is_absolute() || !top.exists() {
                failed.push(json!({ "path": p, "error": "There is nothing at this place." }));
                continue;
            }
            for e in walkdir::WalkDir::new(top).max_depth(12).into_iter().flatten().filter(|e| e.file_type().is_file()) {
                let name = e.file_name().to_string_lossy().to_string();
                if !driverfile::is_driver_name(&name) {
                    if top.is_file() { failed.push(json!({ "path": p, "error": "Driver files end in .c4i or .c4z." })) }
                    continue;
                }
                match std::fs::read(e.path()).map_err(AreaError::from).and_then(|b| store(&root, &name, &b)) {
                    Ok(a) => added.push(a),
                    Err(x) => failed.push(json!({ "path": e.path().to_string_lossy(), "error": x.message })),
                }
            }
        }
        (added, failed)
    })
    .await
    .map_err(|e| AreaError::internal(format!("The import stopped unexpectedly ({e}).")))?;
    note_origin(ctx, &added.iter().collect::<Vec<_>>(), "import")?;
    changed(ctx);
    if added.is_empty() && failed.is_empty() {
        return Err(AreaError::not_found("There are no driver files (.c4i or .c4z) there."));
    }
    let new = added.iter().filter(|a| !a.already).count();
    Ok(json!({ "new": new, "already": added.len() - new, "added": added, "failed": failed }))
}

/// One version of a driver: the one with this hash, or the newest.
pub fn version_of(lib: &Library, file: &str, sha: Option<&str>) -> AreaResult<VersionRef> {
    let e = find(lib, file).filter(|e| e.source == "file").ok_or_else(|| AreaError::not_found(format!("{file} is not on this computer.")))?;
    e.versions.iter().find(|v| sha.is_none_or(|g| v.sha.as_deref().is_some_and(|s| same(s, g)))).cloned().ok_or_else(|| AreaError::not_found(format!("That version of {file} is not on this computer.")))
}

fn folder(to: &str) -> AreaResult<PathBuf> {
    let p = crate::workshop::expand_home(to.trim());
    if !p.is_absolute() {
        return Err(AreaError::bad_request("Give the full path of a folder."));
    }
    Ok(p)
}

/// `copy_out`: one driver file to a folder of this computer.
pub async fn copy_out(ctx: &Ctx, file: &str, sha: Option<&str>, to: &str, replace: bool) -> AreaResult {
    let v = version_of(&*get(ctx).await?, file, sha)?;
    let dir = folder(to)?;
    if !dir.is_dir() {
        return Err(AreaError::not_found(format!("There is no folder at {}.", dir.display())));
    }
    let from = PathBuf::from(&v.path);
    let out = dir.join(from.file_name().unwrap_or_default());
    let bytes = std::fs::read(&from)?;
    if let Ok(there) = std::fs::read(&out) {
        if there == bytes {
            return Ok(json!({ "path": out.to_string_lossy(), "version": v.version, "already": true }));
        }
        if !replace {
            return Err(AreaError::new(409, "needs_confirm", format!("{} is already there with other contents. Copying over it loses that copy.", out.display())));
        }
    }
    let tmp = out.with_extension("tmp-copy");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &out)?;
    if std::fs::read(&out)? != bytes {
        return Err(AreaError::not_confirmed("The copy does not read back the same."));
    }
    Ok(json!({ "path": out.to_string_lossy(), "version": v.version, "already": false }))
}

/// `library_backup`: every version of every driver into a new folder, each file read back and
/// checked. Bring it back with `import`.
pub async fn backup(ctx: &Ctx, to: &str) -> AreaResult {
    let lib = get(ctx).await?;
    let dir = folder(to)?;
    if !dir.is_dir() {
        return Err(AreaError::not_found(format!("There is no folder at {}.", dir.display())));
    }
    let out = dir.join(format!("drivers {}", chrono::Local::now().format("%Y-%m-%d %H%M%S")));
    tokio::task::spawn_blocking(move || -> AreaResult {
        std::fs::create_dir(&out)?;
        let (mut list, mut failed, mut bytes) = (Vec::new(), Vec::new(), 0usize);
        for d in lib.drivers.iter().filter(|d| d.source == "file") {
            for v in &d.versions {
                let one = || -> AreaResult<(String, String, usize)> {
                    let b = std::fs::read(&v.path)?;
                    let sha = sha256_hex(&b);
                    if v.sha.as_ref().is_some_and(|s| *s != sha) {
                        return Err(AreaError::internal("This file is damaged on this computer."));
                    }
                    let name = Path::new(&v.path).file_name().unwrap_or_default().to_string_lossy().to_string();
                    let ver: String = v.version.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').take(24).collect();
                    let rel = format!("{name}/{ver}-{}/{name}", &sha[..8]);
                    let p = out.join(&rel);
                    std::fs::create_dir_all(p.parent().unwrap_or(&out))?;
                    std::fs::write(&p, &b)?;
                    if sha256_hex(&std::fs::read(&p)?) != sha {
                        return Err(AreaError::internal("The copy does not read back the same."));
                    }
                    Ok((rel, sha, b.len()))
                };
                match one() {
                    Ok((rel, sha, n)) => { bytes += n; list.push(json!({ "path": rel, "sha256": sha, "version": v.version })) }
                    Err(e) => failed.push(json!({ "path": v.path, "error": e.message })),
                }
            }
        }
        let complete = failed.is_empty();
        std::fs::write(out.join("manifest.json"), serde_json::to_vec_pretty(&json!({ "complete": complete, "files": list, "failed": failed }))?)?;
        Ok(json!({ "path": out.to_string_lossy(), "files": list.len(), "bytes": bytes, "complete": complete, "failed": failed }))
    })
    .await
    .map_err(|e| AreaError::internal(format!("The backup stopped unexpectedly ({e}).")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        use std::cmp::Ordering::*;
        assert_eq!(compare_versions("10", "9"), Greater);
        assert_eq!(compare_versions("1.2.10", "1.2.9"), Greater);
        assert_eq!(compare_versions("", "0"), Equal);
        assert_eq!(compare_versions("315", "315"), Equal);
    }

    #[test]
    fn the_catalog_is_readable() {
        let c: Vec<CatalogEntry> = serde_json::from_str(CATALOG).unwrap();
        assert!(c.len() > 100);
        assert!(c.iter().all(|e| driverfile::is_driver_name(&e.file)));
    }

    #[test]
    fn a_script_only_page_counts_as_empty() {
        assert!(visible_len("<html><head><title>Long title here</title></head><body><noscript>You need to enable JavaScript to run this app.</noscript><div id=\"root\"></div></body></html>") < 10);
        assert!(visible_len("<p>Hello there</p>") == 10);
    }

    #[test]
    fn every_version_is_kept() {
        let d = tempfile::tempdir().unwrap();
        let xml = |v: u32| format!("<devicedata><name>Lamp</name><version>{v}</version></devicedata>");
        let a = store(d.path(), "lamp.c4i", xml(1).as_bytes()).unwrap();
        let b = store(d.path(), "lamp.c4i", xml(2).as_bytes()).unwrap();
        assert!(!a.already && !b.already && a.path != b.path);
        assert!(store(d.path(), "/x/lamp.c4i", xml(1).as_bytes()).unwrap().already);
        assert!(store(d.path(), "lamp.c4i", b"<html/>").is_err() && store(d.path(), "lamp.exe", xml(1).as_bytes()).is_err());
        let lib = scan(vec![(d.path().into(), "t".into(), true)], d.path().join("index.json"));
        let e = find(&lib, "LAMP.c4i").unwrap();
        assert_eq!(e.versions.iter().map(|v| v.version.as_str()).collect::<Vec<_>>(), ["2", "1"]);
        assert_eq!(version_of(&lib, "lamp.c4i", Some(&a.sha)).unwrap().version, "1");
        assert!(version_of(&lib, "lamp.c4i", Some("nope")).is_err() && version_of(&lib, "lamp.c4i", Some("")).is_err());
        // What an AI gets to see of a hash and of a path can be handed back.
        let told = serde_json::to_value(&e.versions[1]).unwrap();
        assert_eq!((told["sha"].as_str().unwrap().len(), c4_core::redact::text(told["sha"].as_str().unwrap())), (16, short(&a.sha).to_string()));
        assert_eq!(version_of(&lib, "lamp.c4i", told["sha"].as_str()).unwrap().path, a.path);
        let seen = c4_core::redact::text(&a.path);
        assert!(seen.contains(c4_core::redact::HIDDEN), "{seen}");
        assert_eq!(check_driver_path(&seen).unwrap().to_str(), Some(a.path.as_str()));
        assert_eq!(check_driver_path(&a.path.replace(&a.sha, short(&a.sha))).unwrap().to_str(), Some(a.path.as_str()));
        assert!(check_driver_path(&a.path.replace(&a.sha, "0000000000000000")).is_err());
    }

    #[test]
    fn a_version_in_an_ordinary_folder_is_the_one_it_says() {
        let d = tempfile::tempdir().unwrap();
        let xml = |v: u32| format!("<devicedata><name>Fan</name><version>{v}</version></devicedata>");
        for (folder, v) in [("old", 7), ("new", 9), ("copy a", 7), ("copy b", 7)] {
            std::fs::create_dir(d.path().join(folder)).unwrap();
            std::fs::write(d.path().join(folder).join("fan.c4i"), xml(v)).unwrap();
        }
        let index = tempfile::tempdir().unwrap();
        let read = || scan(vec![(d.path().into(), "t".into(), true)], index.path().join("index.json"));
        let lib = read();
        let e = find(&lib, "fan.c4i").unwrap();
        // Three folders with the same file are one version.
        assert_eq!(e.versions.iter().map(|v| (v.version.as_str(), v.places)).collect::<Vec<_>>(), [("9", 1), ("7", 3)]);
        let seven = short(e.versions[1].sha.as_deref().unwrap()).to_string();
        assert_eq!(version_of(&lib, "fan.c4i", Some(&seven)).unwrap().version, "7");
        // An index from before, without hashes: they are added, and kept.
        let p = index.path().join("index.json");
        let mut old: Vec<Summary> = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        old.iter_mut().for_each(|s| s.sha = None);
        std::fs::write(&p, serde_json::to_vec(&old).unwrap()).unwrap();
        assert_eq!(version_of(&read(), "fan.c4i", Some(&seven)).unwrap().version, "7");
        let kept: Vec<Summary> = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        assert!(kept.iter().all(|s| s.sha.is_some()));
    }

    #[test]
    fn sha_comes_from_the_library_layout() {
        let p = PathBuf::from(format!("/x/ab/{}/light.c4i", "ab".repeat(32)));
        assert_eq!(sha_from_path(&p).unwrap().len(), 64);
        assert!(sha_from_path(Path::new("/x/Drivers/light.c4i")).is_none());
    }
}
