//! Project backup and restore: a port of `engine/backup.py`, `engine/c4p_import.py` and the
//! engine's `restore_project`.
//!
//! A backup is a folder:
//!
//! ```text
//! <data dir>/tools/backups/<YYYYmmdd-HHMMSS>_<system>/
//!   project.xml        the whole project (Upload, flags 32): tree, programming, connections, settings
//!   drivers/           every driver file the project uses, checked against the controller's checksum
//!   agents.json        agent name -> driver file
//!   announcements/, wallpaper/, images/, mm.db, identity.db, nvm.json, meta/
//!                      what stands beside the project, named as in a file saved by Composer (.c4p)
//!   live/              variable values, device addresses, versions (reference; not needed to rebuild)
//!   00_manifest.json   sha256 of every file, counts, what is missing, and `complete`
//! ```
//!
//! Driver files are always part of it. A backup is `complete` only when the project parsed, the
//! programming in it agrees with a second independent read, and every driver file is present with
//! the right checksum. Otherwise the folder name ends in `-INCOMPLETE`.
//!
//! The project comes over the Director session. For the rest the controller packs itself up (`whole`):
//! its Backup agent makes the same file newer versions of Composer save, with the drivers, the media library, the
//! users, sounds and wallpaper, and hands it out over its web service (`c4_core::ControllerRest`); some seconds,
//! proven on a real 3.4.2. A virtual controller refuses that, and a project may lack the agent: then
//! each driver file, sound and wallpaper is fetched by itself, and the manifest says what is not included.
//!
//! **Restore** replaces everything on the controller. It first backs up what is there, then
//! installs the driver files that are missing or different, then sends the project, then reads it
//! back and compares, then puts sounds and wallpaper back. The media library and the users ([`OWN`]) are kept
//! in the backup, but only the controller's own restore puts them back, which is not used here yet.

use c4_ctx::c4_core::{payload, rest::DriverFile, ControllerRest, Director, Element};
use futures_util::{stream, StreamExt};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// What only the controller itself can pack up.
const ONLY_ITSELF: &[&str] = &["media library", "cover art", "users of the screens"];
/// Folders below `/media` on the controller that a person fills. They have the same name in a backup.
const BESIDE: &[&str] = &["announcements", "wallpaper/onscreen/custom", "wallpaper/touchpanel/custom", "wallpaper/user"];
/// Parts of a full backup that stay in it: the controller does not take them back over its web service.
const OWN: &[(&str, &str)] = &[("mm.db", "the media library"), ("identity.db", "the users of the screens"), ("nvm.json", "the Z-Wave network"), ("images/", "cover art"), ("control4_pictures/", "screen saver pictures")];
const MANIFEST: &str = "00_manifest.json";

// ------------------------------------------------------------------ small tools

fn sha256_hex(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

/// MD5 (the controller lists driver files with an MD5 checksum). RFC 1321.
pub fn md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4,
        11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64).map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32).collect();
    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_le_bytes());
    for chunk in msg.chunks_exact(64) {
        let m: Vec<u32> = chunk.chunks_exact(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f2 = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f2.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = Vec::with_capacity(16);
    for v in [a0, b0, c0, d0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    hex::encode(out)
}

fn safe_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    if s.is_empty() { "system".to_string() } else { s }
}

/// The name of a new backup, "20261223-053320_Example_House", and the folder it grows in, made here so that nobody else
/// takes it. A second one within the same second gets a number.
fn place(out_dir: &Path, name: &str) -> std::io::Result<(String, PathBuf)> {
    let base = format!("{}_{name}", chrono::Local::now().format("%Y%m%d-%H%M%S"));
    std::fs::create_dir_all(out_dir)?;
    for n in 1.. {
        let base = if n == 1 { base.clone() } else { format!("{base}-{n}") };
        if ["", "-INCOMPLETE"].iter().any(|e| out_dir.join(format!("{base}{e}")).exists()) {
            continue;
        }
        let work = out_dir.join(format!("{base}.partial"));
        match std::fs::create_dir(&work) {
            Ok(()) => return Ok((base, work)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!("there is always a next number")
}

#[cfg(unix)]
fn private(path: &Path, dir: bool) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(if dir { 0o700 } else { 0o600 }));
}
#[cfg(not(unix))]
fn private(_path: &Path, _dir: bool) {}

// ------------------------------------------------------------------ the project

fn project_items(project: &Element) -> Vec<&Element> {
    match project.child("systemitems") {
        Some(si) => si.iter("item").filter(|i| i.child("type").is_some()).collect(),
        None => Vec::new(),
    }
}

fn child_path<'a>(e: &'a Element, path: &[&str]) -> Option<&'a str> {
    let mut cur = e;
    for p in path {
        cur = cur.child(p)?;
    }
    let t = cur.text.trim();
    if t.is_empty() { None } else { Some(t) }
}

/// Driver files the project uses: each item's own file, and for agents without one, the
/// file the controller lists under the agent's name.
pub fn drivers_used(project: &Element, agents: &BTreeMap<String, String>) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    for i in project_items(project) {
        if let Some(f) = child_path(i, &["itemdata", "config_data_file"]) {
            used.insert(f.to_string());
        } else if i.child_text("type").map(str::trim) == Some("9") {
            let by_data = child_path(i, &["devicedata", "name"]).and_then(|n| agents.get(n));
            let by_name = child_path(i, &["name"]).and_then(|n| agents.get(n));
            if let Some(a) = by_data.or(by_name) {
                used.insert(a.clone());
            }
        }
    }
    used
}

/// Agents that are part of the controller's own software. There is no file of them anywhere, so a project saved by
/// Composer does not hold one either.
fn is_built_in(file: &str) -> bool {
    let f = file.to_lowercase();
    f.starts_with("control4_agent_") && f.ends_with(".c4i") || ["roomdevice.c4i", "update manager.c4i", "z-wave.c4i", "z-wave scenes.c4i"].contains(&f.as_str())
}

/// The steps of all scripts, each with what stands inside it. The controller puts an empty line with the number 0 around the
/// script of every event: that is no step, and an event without a script has nothing but it.
fn steps(project: &Element) -> usize {
    fn within(e: &Element) -> usize {
        let shell = e.child_text("id").is_none_or(|t| t.trim() == "0");
        usize::from(!shell) + e.child("subitems").map_or(0, |s| s.children_named("codeitem").map(within).sum())
    }
    project.iter("event").flat_map(|e| e.children_named("codeitem")).map(within).sum()
}

/// What a project holds.
pub fn project_counts(project: &Element) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    counts.insert("steps".into(), steps(project));
    counts.insert("connections".into(), project.iter("bound").count());
    counts.insert("addresses".into(), project.iter("networkbinding").count());
    for i in project_items(project) {
        let key = match i.child_text("type").map(str::trim) {
            Some("6") => "devices",
            Some("7") => "proxies",
            Some("8") => "rooms",
            Some("9") => "agents",
            _ => "other items",
        };
        *counts.entry(key.to_string()).or_insert(0) += 1;
    }
    counts
}

fn project_name(project: &Element) -> String {
    project_items(project)
        .into_iter()
        .find(|i| i.child_text("type").map(str::trim) == Some("1"))
        .and_then(|i| i.child_text("name"))
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "system".to_string())
}

// ------------------------------------------------------------------ writing a backup

struct Writer {
    work: PathBuf,
    files: BTreeMap<String, Value>,
}

/// The name a part gets on the disk. A controller runs Linux and takes names that Windows refuses ("Movie: Part 1?.jpg",
/// "aux.wav"): one such picture must not end the whole backup. The manifest keeps the real name.
fn on_disk(rel: &str) -> String {
    let part = |p: &str| -> String {
        let last = p.chars().count().saturating_sub(1);
        let mut out: String = p.chars().enumerate().map(|(i, c)| if "<>:\"|?*".contains(c) || c.is_control() || (i == last && matches!(c, '.' | ' ')) { format!("%{:02X}", c as u32) } else { c.to_string() }).collect();
        let stem = out.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        let numbered = |w: &str| stem.strip_prefix(w).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
        if ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || numbered("COM") || numbered("LPT") { out.insert(0, '_') }
        out
    };
    rel.split('/').map(part).collect::<Vec<_>>().join("/")
}
/// Where a part of a backup lies on the disk, by the list of files in its manifest.
fn lies<'a>(files: &'a Value, rel: &'a str) -> &'a str { files[rel]["file"].as_str().filter(|f| f.split('/').all(plain_file)).unwrap_or(rel) }
fn manifest_of(folder: &Path) -> Value { std::fs::read(folder.join(MANIFEST)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
/// The real name of a file on the disk, by the same list.
fn real_names(folder: &Path) -> HashMap<String, String> {
    manifest_of(folder)["files"].as_object().into_iter().flatten().filter_map(|(rel, f)| Some((f["file"].as_str()?.to_string(), rel.clone()))).collect()
}
/// Nothing more can be written: every next file would fail as well.
fn disk_is_full(e: &std::io::Error) -> bool { matches!(e.kind(), std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded) }

/// Give a finished backup its name. Windows refuses to rename a folder for as long as anything has one of its files open,
/// and a virus scanner opens each new file for a moment: wait for it, and copy the files when it does not let go.
fn finish_folder(work: &Path, done: &Path, tries: u32) -> std::io::Result<()> {
    let mut last = None;
    for n in 0..tries.max(1) {
        match std::fs::rename(work, done) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(e),
            Err(e) => last = Some(e),
        }
        std::thread::sleep(Duration::from_millis(100 * u64::from(n + 1).min(10)));
    }
    if done.exists() { return Err(last.unwrap_or_else(|| std::io::ErrorKind::AlreadyExists.into())) }
    copy_all(work, done)?;
    // The first one is of no use any more. What cannot be deleted now is told as interrupted in the list.
    let _ = std::fs::remove_dir_all(work);
    Ok(())
}
fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    private(to, true);
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let there = to.join(e.file_name());
        if e.file_type()?.is_dir() { copy_all(&e.path(), &there)? } else { std::fs::copy(e.path(), &there)?; private(&there, false) }
    }
    Ok(())
}
/// Why nothing could be written, for people: which folder, and what usually is in the way.
fn not_written(folder: &Path, e: &std::io::Error) -> String {
    let what = if disk_is_full(e) { "The disk of this computer is full. Make room, then back up again.".to_string() }
        else if e.kind() == std::io::ErrorKind::PermissionDenied { format!("This computer did not allow writing in {}. A virus scanner can hold a file back for a moment, so try again first. If it stays that way, allow Composer in the virus scanner.", folder.display()) }
        else { format!("A file could not be written in {}.", folder.display()) };
    format!("{what} The computer says: {e}")
}

impl Writer {
    fn save(&mut self, rel: &str, data: &[u8]) -> std::io::Result<()> {
        let mut file = on_disk(rel);
        // "Bell.wav" and "bell.wav" are two files there and one on Windows.
        let taken = |file: &str| self.files.iter().any(|(k, v)| k != rel && v["file"].as_str().unwrap_or(k).eq_ignore_ascii_case(file));
        for n in 2.. {
            if !taken(&file) { break }
            let (dir, name) = on_disk(rel).rsplit_once('/').map(|(d, n)| (format!("{d}/"), n.to_string())).unwrap_or((String::new(), on_disk(rel)));
            file = format!("{dir}{n}~{name}");
        }
        let path = self.work.join(&file);
        if let Some(dir) = path.parent().filter(|d| !d.is_dir()) {
            std::fs::create_dir_all(dir)?;
            private(dir, true);
        }
        std::fs::write(&path, data)?;
        private(&path, false);
        let mut about = json!({ "bytes": data.len(), "sha256": sha256_hex(data) });
        if file != rel { about["file"] = json!(file) }
        self.files.insert(rel.to_string(), about);
        Ok(())
    }
    /// One of many: a file that cannot be written is named and the backup goes on, unless the disk is full.
    fn try_save(&mut self, rel: &str, data: &[u8], problems: &mut Vec<String>) -> std::io::Result<()> {
        match self.save(rel, data) {
            Err(e) if disk_is_full(&e) => Err(e),
            Err(e) => { problems.push(format!("{rel} could not be written on this computer: {}", crate::util::in_words(&e.to_string()))); Ok(()) }
            Ok(()) => Ok(()),
        }
    }
}

/// Re-read every file of a backup against its manifest. Empty list: good.
pub fn verify(folder: &Path) -> Vec<String> {
    let mut bad = Vec::new();
    let manifest: Value = match std::fs::read(folder.join(MANIFEST)).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        Some(m) => m,
        None => return vec![format!("{MANIFEST} is missing or unreadable")],
    };
    if let Some(files) = manifest["files"].as_object() {
        for (rel, meta) in files {
            let ok = std::fs::read(folder.join(lies(&manifest["files"], rel)))
                .map(|b| sha256_hex(&b) == meta["sha256"].as_str().unwrap_or(""))
                .unwrap_or(false);
            if !ok {
                bad.push(rel.clone());
            }
        }
    } else {
        bad.push(format!("{MANIFEST} lists no files"));
    }
    match std::fs::read_to_string(folder.join("project.xml")) {
        Ok(text) if Element::parse(&text).is_ok() => {}
        _ => bad.push("project.xml unreadable".to_string()),
    }
    bad
}

// ------------------------------------------------------------------ the job

#[derive(Debug, Clone, Default, serde::Serialize)]
struct Job {
    id: u64,
    /// `backup`, `restore` or `clear`.
    what: String,
    /// `idle`, `running`, `done`, `failed`.
    state: String,
    stage: String,
    done: usize,
    total: usize,
    started_ms: u64,
    finished_ms: Option<u64>,
    folder: Option<String>,
    name: Option<String>,
    complete: Option<bool>,
    error: Option<String>,
    log: Vec<String>,
}

fn job() -> &'static Mutex<Job> {
    static CELL: OnceLock<Mutex<Job>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(Job { state: "idle".into(), ..Job::default() }))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn update(ctx: &Ctx, f: impl FnOnce(&mut Job)) {
    let snapshot = {
        let mut j = job().lock().unwrap();
        f(&mut j);
        j.clone()
    };
    ctx.emit(crate::KEY, "backup", serde_json::to_value(&snapshot).unwrap_or(Value::Null));
}

fn stage(ctx: &Ctx, text: impl Into<String>) {
    let text = text.into();
    update(ctx, |j| {
        j.stage = text.clone();
        j.log.push(text);
    });
}

fn backups_dir(ctx: &Ctx) -> AreaResult<PathBuf> {
    let dir = ctx.data_dir(crate::KEY)?.join("backups");
    std::fs::create_dir_all(&dir)?;
    private(&dir, true);
    Ok(dir)
}

fn md5_of(d: &DriverFile) -> Option<&str> {
    d.raw["md5sum"].as_str()
}

/// A driver file name never has a path in it. The path-safety bar other areas reuse for a single file name
/// that may come from a file or a controller (`c4-area-plan`'s `extras` for the drawings that ride along).
pub fn plain_file(f: &str) -> bool {
    !(f.is_empty() || f.contains(['/', '\\', '\0']) || f.starts_with('.'))
}

/// A backup in words: "Example House, 14:20", with the person's name for it where there is one. Never its folder.
fn said_of(m: &Value) -> String {
    let word = |k: &str| m[k].as_str().unwrap_or("").trim().to_string();
    let (system, note, made) = (word("system"), word("note"), word("made"));
    let at = made.get(11..16).unwrap_or("").to_string();
    [if note.is_empty() { system } else { format!("{system} ({note})") }, at].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")
}

pub struct Outcome {
    pub folder: PathBuf,
    pub manifest: Value,
}

/// The name of a part that stands beside project and drivers, if it is one. Names in a file are never trusted.
fn beside(name: &str) -> Option<String> {
    let n = name.replace('\\', "/");
    let parts: Vec<&str> = n.split('/').collect();
    let known = n == "meta/manifest.json" || ["announcements/", "wallpaper/"].iter().any(|p| n.starts_with(p)) || OWN.iter().any(|(p, _)| if p.ends_with('/') { n.starts_with(p) } else { n == *p });
    (known && parts.len() <= 8 && parts.iter().all(|p| plain_file(p))).then_some(n)
}
/// Whether the controller takes a part back as a file.
fn goes_back(part: &str) -> bool { part.starts_with("announcements/") || part.starts_with("wallpaper/") }

/// Bytes of a full backup we ask a controller for. Cover art is left out above this.
const PACK_MAX: u64 = 300 << 20;

/// Let the controller pack itself up, as newer versions of Composer do. `Err` says why it cannot: there is no Backup
/// agent in the project, it is a virtual controller, or nothing may be changed on it (this writes a file for a moment).
async fn whole(ctx: &Ctx, d: &Director, rest: &ControllerRest) -> Result<(Vec<u8>, Vec<String>), String> {
    let say = |e: c4_ctx::c4_core::Error| e.to_string();
    let items = ctx.items().await.map_err(|e| e.to_string())?;
    let agent = items.all().iter().find(|n| n.driver_file.as_deref() == Some("control4_agent_backup.c4i")).map(|n| n.id).ok_or("the project has no Backup agent")?;
    let state = || async move {
        let r = d.agent_request(agent, "GET_STATE", &[]).await.and_then(|r| r.check())?;
        let of = |part: &str, what: &str| r.root.iter(part).next().and_then(|e| e.child_text(what)).unwrap_or("").trim().to_string();
        Ok::<_, c4_ctx::c4_core::Error>((of("current_operation", "name"), of("previous_operation", "end_time"), of("previous_operation", "success"), of("previous_operation", "message")))
    };
    let before = state().await.map_err(say)?;
    if before.0 != "Idle" { return Err(format!("its Backup agent is busy ({})", before.0)) }
    let sizes = d.agent_request(agent, "GET_FILE_SIZE_FOR_BACKUP", &[]).await.and_then(|r| r.check()).map_err(say)?;
    let size = |what: &str| sizes.root.iter(what).next().and_then(|e| e.text.trim().parse::<u64>().ok()).unwrap_or(0);
    let most: u64 = ["projects_filesize", "drivers_filesize", "media_filesize", "announcement_filesize", "wallpaper_filesize"].iter().map(|s| size(s)).sum();
    if most > PACK_MAX { return Err("it would be too big for one file".into()) }
    let art = most + size("coverart_filesize") <= PACK_MAX;

    const FOLDER: &str = "/mnt/internal/tmp_backup";
    let name = format!("c4composer-{}.c4p", now_ms());
    let _ = rest.make_folder(FOLDER).await;
    let flags = ["PROJECT_DATA", "PERSONAL_INFO", "DRIVERS", "MEDIA", "COVER_ART", "ANNOUNCEMENTS", "WALLPAPER"];
    let params: String = flags.iter().map(|f| payload::cmd_param(&format!("INCLUDE_{f}"), if *f != "COVER_ART" || art { "True" } else { "False" }, "BOOL")).collect::<String>()
        + &payload::cmd_param("DIRECTORY", FOLDER, "STRING") + &payload::cmd_param("FILE_NAME", &name, "STRING") + &payload::cmd_param("SOURCE", "Composer", "STRING");
    d.send_to_device(agent, "CREATE_AND_SAVE_BACKUP", &params).await.and_then(|r| r.check()).map_err(say)?;
    let started = std::time::Instant::now();
    let done = loop {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let now = state().await.map_err(say)?;
        if now.0 == "Idle" && now.1 != before.1 { break if now.2.eq_ignore_ascii_case("true") { Ok(()) } else { Err(now.3) } }
        // Refused at once: a virtual controller only sends a notice.
        if now.0 == "Idle" && started.elapsed() > Duration::from_secs(3) { break Err("it did not start (a virtual controller cannot do this)".into()) }
        if started.elapsed() > Duration::from_secs(900) { break Err("it took more than 15 minutes".into()) }
    };
    let file = format!("{FOLDER}/{name}");
    let got = match done {
        // Some hundred megabytes over a slow line take longer than any other answer.
        Ok(()) => match ctx.rest().await { Ok(r) => r.timeout(Duration::from_secs(900)).get_file(&file).await.map_err(say), Err(e) => Err(e.to_string()) },
        Err(e) => Err(e),
    };
    // Whatever happened: nothing of ours stays there.
    let _ = rest.delete_file(&file).await;
    Ok((got?, if art { vec![] } else { vec!["cover art".to_string()] }))
}
/// The drivers of such a file (by their name in small letters) and what stands beside them.
fn unpack(c4p: Vec<u8>) -> Result<(HashMap<String, Vec<u8>>, BTreeMap<String, Vec<u8>>), String> {
    let (mut drivers, mut rest) = (HashMap::new(), BTreeMap::new());
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(c4p)).map_err(|e| format!("the file it made is damaged: {e}"))?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| format!("the file it made is damaged: {e}"))?;
        let Ok(name) = f.name().map(|n| n.to_string()) else { continue };
        if f.is_dir() { continue }
        let driver = name.strip_prefix("drivers/").filter(|n| plain_file(n)).map(str::to_lowercase);
        let part = beside(&name);
        if driver.is_none() && part.is_none() { continue }
        let mut data = Vec::new();
        std::io::copy(&mut f, &mut data).map_err(|e| format!("the file it made is damaged ({name}): {e}"))?;
        match (driver, part) { (Some(n), _) => { drivers.insert(n, data); } (_, Some(n)) => { rest.insert(n, data); } _ => {} }
    }
    Ok((drivers, rest))
}
/// Sounds and wallpaper, file by file, and those that could not be read.
async fn one_by_one(rest: &ControllerRest) -> Result<(BTreeMap<String, Vec<u8>>, Vec<String>), String> {
    let (mut out, mut lost) = (BTreeMap::new(), vec![]);
    for folder in BESIDE {
        for f in rest.files_below(&format!("/media/{folder}")).await.map_err(|e| e.to_string())? {
            let Some(name) = beside(&format!("{folder}/{f}")) else { continue };
            // Seen with a # in the name: the web service cannot be asked for such a file.
            match rest.get_file(&format!("/media/{name}")).await { Ok(data) => { out.insert(name, data); } Err(_) => lost.push(name) }
        }
    }
    Ok((out, lost))
}
/// How many sounds and pictures there are, for people.
fn count_beside<'a>(names: impl Iterator<Item = &'a String> + Clone, counts: &mut BTreeMap<String, usize>) {
    for (part, called) in [("announcements/", "sounds"), ("wallpaper/", "wallpapers"), ("images/", "covers")] {
        let n = names.clone().filter(|f| f.starts_with(part)).count();
        if n > 0 { counts.insert(called.into(), n); }
    }
}

// ------------------------------------------------------------------ composer-extras (our own section)

/// Our own namespaced folder inside a backup and inside a `.c4p`. Real Composer reads the entries it knows and ignores
/// the rest, so data our program keeps that Composer has no concept of — the blueprint and floor plans, the ports map,
/// the Plan — rides along here without making the file one only we can open. Opaque to this crate: it writes and hands
/// back the bytes a caller gives it, nothing more. Never a part that goes to a controller (see [`beside`]/[`goes_back`]).
const EXTRAS: &str = "composer-extras/";

/// A path inside [`EXTRAS`], made safe, or `None` to refuse it: empty, absolute, hidden, too deep, or a part that
/// climbs out (`..`). A name in a file or from a caller is never trusted.
fn extras_sub(sub: &str) -> Option<String> {
    let sub = sub.trim().replace('\\', "/");
    let parts: Vec<&str> = sub.split('/').collect();
    (parts.len() <= 8 && parts.iter().all(|p| plain_file(p))).then(|| parts.join("/"))
}
/// The folder-relative path of an archive entry that is one of our extras, if it is one and it is safe.
fn extras_rel(name: &str) -> Option<String> {
    extras_sub(name.replace('\\', "/").strip_prefix(EXTRAS)?).map(|s| format!("{EXTRAS}{s}"))
}
/// The folder-relative key for an extra a caller hands us by its own name, if that name is safe.
fn extras_key(rel: &str) -> Option<String> {
    extras_sub(rel).map(|s| format!("{EXTRAS}{s}"))
}

/// Decode standard base64 (`+`/`/`, padding optional, ASCII spaces ignored). `None`: not valid base64.
fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let sextet = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0u32);
    for &c in s.as_bytes() {
        if c == b'=' || c.is_ascii_whitespace() {
            continue;
        }
        acc = (acc << 6) | sextet(c)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// One supplied extra: a safe key and its decoded bytes, or why it is refused (by name).
fn one_extra(path: &str, b64: &Value) -> AreaResult<(String, Vec<u8>)> {
    let key = extras_key(path).ok_or_else(|| AreaError::bad_request(format!("extra '{path}' is not a safe name")))?;
    let text = b64.as_str().ok_or_else(|| AreaError::bad_request(format!("extra '{path}' must be base64 text")))?;
    let data = b64_decode(text).ok_or_else(|| AreaError::bad_request(format!("extra '{path}' is not valid base64")))?;
    Ok((key, data))
}

/// The extras a caller supplied on `backup_start`: `extras: [{ path, b64 }]`, or a map `{ path: b64 }` (bytes base64).
/// Each becomes a `composer-extras/<safe path>` entry. Nothing supplied: an empty map, and the backup is byte-for-byte
/// as it was before this existed.
fn extras_from_args(args: &Args) -> AreaResult<BTreeMap<String, Vec<u8>>> {
    let mut out = BTreeMap::new();
    let Some(v) = args.get("extras") else { return Ok(out) };
    match v {
        Value::Array(items) => {
            for it in items {
                let path = it.get("path").and_then(Value::as_str).ok_or_else(|| AreaError::bad_request("each extra needs a 'path'"))?;
                let b64 = it.get("b64").or_else(|| it.get("data")).ok_or_else(|| AreaError::bad_request(format!("extra '{path}' needs 'b64'")))?;
                let (k, d) = one_extra(path, b64)?;
                out.insert(k, d);
            }
        }
        Value::Object(map) => {
            for (path, b64) in map {
                let (k, d) = one_extra(path, b64)?;
                out.insert(k, d);
            }
        }
        _ => return Err(AreaError::bad_request("'extras' must be a list of { path, b64 } or a map of path to base64")),
    }
    Ok(out)
}

/// The extras in a `.c4p` (or any zip of ours), keyed by their path inside [`EXTRAS`] (the prefix stripped). Empty when
/// there are none or the bytes are not a readable zip. Byte for byte what a caller stored.
pub fn read_extras(c4p: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(c4p)) else { return out };
    for i in 0..z.len() {
        let Ok(mut f) = z.by_index(i) else { continue };
        let Some(rel) = f.name().ok().and_then(|n| extras_rel(&n)).filter(|_| !f.is_dir()) else { continue };
        let mut data = Vec::new();
        if std::io::copy(&mut std::io::Read::take(&mut f, MAX_MEMBER + 1), &mut data).is_ok() && data.len() as u64 <= MAX_MEMBER {
            out.insert(rel.strip_prefix(EXTRAS).unwrap_or(&rel).to_string(), data);
        }
    }
    out
}

/// The extras of an opened backup folder (its [`EXTRAS`] subfolder), keyed the same way. Empty when there are none.
/// Reads them from disk, so it works after `backup_open` has written them down.
pub fn folder_extras(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let root = folder.join(EXTRAS.trim_end_matches('/'));
    let (mut files, mut out) = (Vec::new(), BTreeMap::new());
    collect_files(&root, &mut files);
    let real = real_names(folder);
    for p in files {
        if let Ok(rel) = p.strip_prefix(&root) {
            let rel = rel.to_string_lossy().replace('\\', "/");
            let rel = real.get(&format!("{EXTRAS}{rel}")).and_then(|r| r.strip_prefix(EXTRAS)).map(str::to_string).unwrap_or(rel);
            if extras_sub(&rel).is_some() {
                if let Ok(data) = std::fs::read(&p) {
                    out.insert(rel, data);
                }
            }
        }
    }
    out
}
fn collect_files(at: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(at).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_files(&p, out);
        } else {
            out.push(p);
        }
    }
}

// ------------------------------------------------------------------ the job (continued)

/// Make a backup now. The op runs this in the background.
pub async fn run(ctx: &Ctx, d: &Director, rest: Result<&ControllerRest, String>) -> Result<Outcome, String> {
    run_named(ctx, d, rest, "", BTreeMap::new()).await
}
/// The same, with the person's own name for it, and any opaque extras of ours to carry under [`EXTRAS`].
async fn run_named(ctx: &Ctx, d: &Director, rest: Result<&ControllerRest, String>, note: &str, extras: BTreeMap<String, Vec<u8>>) -> Result<Outcome, String> {
    let out_dir = backups_dir(ctx).map_err(|e| e.to_string())?;
    let mut problems: Vec<String> = Vec::new();
    let mut builtin: Vec<String> = Vec::new();

    stage(ctx, "Reading the whole project from the controller");
    let text = d
        .export_project(Some(Duration::from_secs(240)))
        .await
        .map_err(|e| format!("The project could not be read: {e}"))?;
    let project = Element::parse(&text).map_err(|e| format!("The project the controller sent is damaged: {e}"))?;
    let name = project_name(&project);
    let io = |e: std::io::Error| not_written(&out_dir, &e);
    let (final_base, work) = place(&out_dir, &safe_name(&name)).map_err(io)?;
    for sub in ["drivers", "live"] {
        std::fs::create_dir_all(work.join(sub)).map_err(io)?;
        private(&work.join(sub), true);
    }
    private(&work, true);
    let mut w = Writer { work: work.clone(), files: BTreeMap::new() };
    w.save("project.xml", text.as_bytes()).map_err(io)?;

    stage(ctx, "Saving current values, addresses and versions");
    for (file, method) in [
        ("variables", "GetVariables"),
        ("network", "GetNetworkBindings"),
        ("versions", "GetVersionInfo"),
        ("director", "GetDirectorInfo"),
        ("commonname", "GetCommonName"),
    ] {
        match d.call(method, &[]).await {
            Ok(r) => w.save(&format!("live/{file}.xml"), r.raw.as_bytes()).map_err(io)?,
            Err(e) => problems.push(format!("live {file}: {e}")),
        }
    }
    // The project says a script by the numbers of its device and event. Compare wants its words also when the device is gone.
    if let Ok(all) = c4_area_find::words(ctx).await {
        let all: Vec<Value> = all.iter().map(|((d, e), (t, _))| json!({ "device": d, "event": e, "title": t })).collect();
        w.save("live/events.json", json!(all).to_string().as_bytes()).map_err(io)?;
    }
    let mut counts = project_counts(&project);

    // Second, independent read: the exported programming must agree with the live call.
    stage(ctx, "Checking the programming against a second read");
    let exported: BTreeSet<String> = project
        .iter("codeitem")
        .filter_map(|c| c.child_text("id").map(|t| t.trim().to_string()))
        .collect();
    if !exported.is_empty() {
        match d.get_code_items().await {
            Ok(r) => {
                let live: BTreeSet<String> = r
                    .root
                    .iter("codeitem")
                    .filter_map(|c| c.child_text("id").map(|t| t.trim().to_string()))
                    .collect();
                let missing = live.difference(&exported).count();
                if missing > 0 {
                    problems.push(format!("{missing} lines of programming are missing from the export"));
                }
            }
            Err(e) => problems.push(format!("programming could not be read a second time: {e}")),
        }
    }

    // Everything at once if the controller can.
    let mut not_included: Vec<String> = Vec::new();
    stage(ctx, "Letting the controller pack itself up");
    let packed = match &rest {
        Err(e) => Err(e.clone()),
        Ok(r) => match whole(ctx, d, r).await {
            Ok((file, without)) => { not_included = without; tokio::task::spawn_blocking(move || unpack(file)).await.map_err(|e| e.to_string()).and_then(|r| r) }
            Err(e) => Err(e),
        },
    };
    let (mut packed_drivers, parts) = match packed {
        Ok(p) => p,
        Err(why) => {
            stage(ctx, format!("The controller cannot pack itself up: {why}. Fetching everything one by one"));
            not_included = ONLY_ITSELF.iter().map(|s| s.to_string()).collect();
            let found = match &rest { Ok(r) => one_by_one(r).await, Err(e) => Err(e.clone()) };
            (HashMap::new(), match found {
                Ok((parts, lost)) => { not_included.extend(lost); parts }
                Err(e) => { not_included.push(format!("sounds and wallpaper ({e})")); BTreeMap::new() }
            })
        }
    };
    count_beside(parts.keys(), &mut counts);
    for (name, data) in &parts { w.try_save(name, data, &mut problems).map_err(io)?; }
    drop(parts);

    // Driver files: out of that file when they are the ones the controller lists, else a few at a time, each a
    // connection of its own to the controller.
    let mut agents: BTreeMap<String, String> = BTreeMap::new();
    stage(ctx, "Asking the controller for its driver files");
    // Our own virtual Director has no service that lists or hands out driver bytes, so for it the driver
    // files are listed and read straight off its disk; a real controller is listed over the wire as before.
    let local_dir = virtual_driver_dir(ctx, d).await;
    let listed = match (&local_dir, &rest) {
        (Some(etc), _) => Ok(disk_list(etc)),
        (None, Err(e)) => Err(e.clone()),
        (None, Ok(r)) => r.list_all_drivers().await.map_err(|e| e.to_string()),
    };
    match (listed, rest) {
        (Ok(list), Ok(rest)) => {
            for x in list.iter().filter(|x| x.raw["isAgent"] == true) {
                agents.insert(x.raw["name"].as_str().unwrap_or("").to_string(), x.filename.clone());
            }
            let listing: HashMap<String, &DriverFile> = list.iter().map(|x| (x.filename.to_lowercase(), x)).collect();
            let need: Vec<String> = drivers_used(&project, &agents).into_iter().collect();
            update(ctx, |j| {
                j.total = need.len();
                j.done = 0;
            });
            if local_dir.is_some() {
                stage(ctx, "Reading the virtual Director's driver files from disk");
            }
            stage(ctx, format!("Fetching {} driver files", need.len()));
            let mut todo = vec![];
            for f in &need {
                let known = listing.get(&f.to_lowercase()).copied();
                let packed = packed_drivers.remove(&f.to_lowercase()).filter(|b| known.and_then(md5_of).is_none_or(|m| md5_hex(b).eq_ignore_ascii_case(m)));
                let ld = local_dir.clone();
                todo.push(async move {
                    (f, known, match packed {
                        Some(b) => Ok(b),
                        None => match &ld {
                            Some(dir) => read_local_driver(dir, f, known),
                            None => fetch(rest, f, known).await,
                        },
                    })
                });
            }
            let mut files = stream::iter(todo).buffered(AT_ONCE);
            while let Some((f, known, got)) = files.next().await {
                match got {
                    Ok(b) if plain_file(f) => w.try_save(&format!("drivers/{f}"), &b, &mut problems).map_err(io)?,
                    Ok(_) => problems.push(format!("driver {f}: unsafe file name")),
                    // Compiled into the controller's software: there is no file.
                    Err(e) if known.is_none() && e.contains("404") && f.to_lowercase().ends_with(".c4i") => builtin.push(f.clone()),
                    Err(e) => problems.push(format!("driver {f}: {}", crate::util::in_words(&e))),
                }
                update(ctx, |j| j.done += 1);
            }
        }
        (Err(e), _) => problems.push(format!("The driver files are missing. {} Then back up again.", crate::util::in_words(&e))),
        _ => {}
    }
    w.save("agents.json", serde_json::to_string_pretty(&agents).unwrap_or_default().as_bytes()).map_err(io)?;
    counts.insert("driver files".into(), w.files.keys().filter(|k| k.starts_with("drivers/")).count());

    // Our own section: opaque files the caller handed us (blueprint, ports map, the Plan). Real Composer ignores
    // composer-extras/ on restore, and drops it on its own re-backup; we read it back when the backup is reopened here.
    // Written like any other part, so it lands in the manifest and is read back by `verify`; never pushed to a controller.
    for (rel, data) in &extras {
        w.try_save(rel, data, &mut problems).map_err(io)?;
    }
    if !extras.is_empty() {
        counts.insert("extras".into(), extras.len());
    }

    stage(ctx, "Writing the manifest and reading everything back");
    let complete = problems.is_empty();
    let manifest = json!({
        "complete": complete,
        "system": name,
        "note": note,
        "controller": controller_now(ctx),
        "made": chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        "counts": counts,
        "problems": problems,
        "built_into_controller": builtin,
        "not_included": not_included,
        "files": w.files,
    });
    let manifest_path = work.join(MANIFEST);
    std::fs::write(&manifest_path, serde_json::to_vec_pretty(&manifest).unwrap_or_default()).map_err(io)?;
    private(&manifest_path, false);
    let final_dir = out_dir.join(if complete { final_base.clone() } else { format!("{final_base}-INCOMPLETE") });
    let (from, to) = (work.clone(), final_dir.clone());
    tokio::task::spawn_blocking(move || finish_folder(&from, &to, 25)).await.map_err(|e| e.to_string())?.map_err(io)?;
    let bad = verify(&final_dir);
    if !bad.is_empty() {
        return Err(format!(
            "The backup did not read back correctly: {}",
            bad.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    Ok(Outcome { folder: final_dir, manifest })
}

fn is_local_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    let h = h.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(&h);
    h == "127.0.0.1" || h == "localhost" || h == "::1" || h.starts_with("127.")
}

/// The folder a LOCAL virtual Director keeps its driver files in, or `None` when the open session is not our own
/// local virtual Director. The virtual Director (Control4's Director in emulate mode) answers no driver-file service,
/// so a backup of it reads the bytes from disk. On Windows the files live under `%APPDATA%\Control4\<version>\etc`;
/// `GetDirectorInfo` does not carry the version, so it is read from the one file the lab area wrote when it started
/// the virtual Director — a single, contained coupling. Off Windows there is no installed layout, so `None`.
async fn virtual_driver_dir(ctx: &Ctx, d: &Director) -> Option<PathBuf> {
    if !ctx.target().map(|t| is_local_host(&t.host)).unwrap_or(false) {
        return None;
    }
    let checked = d.director_info().await.and_then(|r| r.check()).ok()?;
    let info = c4_ctx::c4_core::decode::director_info(&checked.root);
    if !crate::update::is_virtual(&info.name, "") {
        return None;
    }
    // The version is not in GetDirectorInfo; it is in the one file the lab area wrote when it started
    // the virtual Director — a single, contained coupling.
    let state = ctx.data_dir("lab").ok()?.join("virtual-director.json");
    let v: Value = serde_json::from_slice(&std::fs::read(state).ok()?).ok()?;
    let version = v["version"].as_str().filter(|s| !s.is_empty())?;
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var_os("APPDATA")?);
    #[cfg(not(windows))]
    let base = wine_appdata()?;
    let dir = base.join("Control4").join(version).join("etc");
    dir.is_dir().then_some(dir)
}

/// Off Windows the virtual Director runs under Wine, so its `%APPDATA%` is inside the Wine prefix. Finds
/// the one real user's `AppData\Roaming` there; the caller still checks the `etc` folder exists, so this
/// returns `None` in practice unless a Wine-hosted Director is really installed.
#[cfg(not(windows))]
fn wine_appdata() -> Option<PathBuf> {
    let prefix = std::env::var_os("WINEPREFIX")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".wine")))?;
    let skip = ["Public", "Default", "Default User", "All Users"];
    std::fs::read_dir(prefix.join("drive_c").join("users"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir() && !p.file_name().and_then(|n| n.to_str()).is_some_and(|n| skip.contains(&n)))
        .map(|u| u.join("AppData").join("Roaming"))
}

/// A driver file read from the virtual Director's own disk folder, checked the same way `fetch` checks a fetched one.
/// A missing file reports like a 404 so a missing `.c4i` is treated as built into the software, as over the wire.
fn read_local_driver(dir: &Path, f: &str, known: Option<&DriverFile>) -> Result<Vec<u8>, String> {
    let b = match std::fs::read(dir.join(sub_for(f)).join(f)) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err("404 not on disk".into()),
        Err(e) => return Err(e.to_string()),
    };
    if f.to_lowercase().ends_with(".c4z") && !b.starts_with(b"PK") {
        return Err("not a driver file".into());
    }
    if let Some(m) = known.and_then(md5_of) {
        if !md5_hex(&b).eq_ignore_ascii_case(m) {
            return Err("checksum does not match".into());
        }
    }
    Ok(b)
}

/// Which subfolder of `etc` a driver file lives in: a `.c4z` in `c4z`, everything else in `c4i`.
fn sub_for(f: &str) -> &'static str {
    if f.to_lowercase().ends_with(".c4z") { "c4z" } else { "c4i" }
}

/// The driver files a LOCAL virtual Director keeps on disk, as a listing like the controller's own
/// service would give. Scans `etc/c4i` for `.c4i` and `etc/c4z` for `.c4z`; each entry carries a
/// computed md5 and, where the driver parses, its version, name and whether it is an agent — the
/// fields [`drivers_to_install`] and the backup's agent map read. The virtual Director serves no
/// driver listing of its own, so this stands in for it.
fn disk_list(etc: &Path) -> Vec<DriverFile> {
    let mut out = vec![];
    for sub in ["c4i", "c4z"] {
        for e in std::fs::read_dir(etc.join(sub)).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !plain_file(&name) || !name.to_lowercase().ends_with(&format!(".{sub}")) {
                continue;
            }
            let Ok(bytes) = std::fs::read(e.path()) else { continue };
            let mut raw = json!({ "filename": name, "md5sum": md5_hex(&bytes) });
            if let Ok(v) = c4_area_drivers::driverfile::load_bytes(&name, &bytes).and_then(|l| c4_area_drivers::driverfile::parse(&l.xml)) {
                raw["version"] = v["version"].clone();
                raw["name"] = v["name"].clone();
                raw["isAgent"] = v["agent"].clone();
            }
            out.push(DriverFile { filename: name, raw });
        }
    }
    out.sort_by_key(|d| d.filename.to_lowercase());
    out
}

/// Install a driver onto a LOCAL virtual Director by dropping the file in its `etc/c4i` or `etc/c4z`
/// folder (written aside and renamed so the Director never sees a half file). The Director picks it up
/// at once and unpacks a `.c4z` itself: no checksum file, no database row, no restart. Name and shape
/// are checked the same way the controller's `put_driver` checks before sending over the wire.
fn disk_write(etc: &Path, f: &str, bytes: &[u8]) -> Result<(), String> {
    if !plain_file(f) {
        return Err("unsafe file name".into());
    }
    let low = f.to_lowercase();
    if !(low.ends_with(".c4i") || low.ends_with(".c4z")) {
        return Err("not a driver file name".into());
    }
    if low.ends_with(".c4z") && !bytes.starts_with(b"PK") {
        return Err("not a driver file".into());
    }
    let dir = etc.join(sub_for(f));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{f}.part"));
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(f)).map_err(|e| e.to_string())
}

/// Take a driver off a LOCAL virtual Director: delete it from `etc/c4i`/`etc/c4z`, and for a `.c4z`
/// also the `etc/c4z/<name>/` folder the Director unpacked it into. A file already gone is no error.
/// Completes the disk store beside [`disk_list`]/[`disk_write`]/[`read_local_driver`]; the project
/// load/backup/restore paths never delete drivers (clearing a project goes through `new_project`), so
/// this is held for the driver-management ops that remove a driver, when those learn the virtual path.
#[allow(dead_code)]
fn disk_remove(etc: &Path, f: &str) -> Result<(), String> {
    if !plain_file(f) {
        return Err("unsafe file name".into());
    }
    let dir = etc.join(sub_for(f));
    let file = dir.join(f);
    if file.exists() {
        std::fs::remove_file(&file).map_err(|e| e.to_string())?;
    }
    if f.to_lowercase().ends_with(".c4z") {
        let _ = std::fs::remove_dir_all(dir.join(&f[..f.len() - 4]));
    }
    Ok(())
}

async fn fetch(rest: &ControllerRest, f: &str, known: Option<&DriverFile>) -> Result<Vec<u8>, String> {
    let mut err = String::new();
    for attempt in 0..3u64 {
        match rest.get_driver(f).await {
            Ok(b) if f.to_lowercase().ends_with(".c4z") && !b.starts_with(b"PK") => err = "not a driver file".into(),
            Ok(b) if known.and_then(md5_of).is_some_and(|m| !md5_hex(&b).eq_ignore_ascii_case(m)) => err = "checksum does not match".into(),
            Ok(b) => return Ok(b),
            Err(e) => {
                err = e.to_string();
                if err.contains("404") {
                    break;
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(1 + attempt)).await;
    }
    Err(err)
}

/// The job as a thing in a sentence.
fn noun(what: &str) -> &str {
    if what == "clear" { "clearing of the project" } else { what }
}

fn begin(what: &str) -> AreaResult<()> {
    let mut j = job().lock().unwrap();
    if j.state == "running" {
        return Err(AreaError::conflict(format!("A {} is already running.", noun(&j.what))));
    }
    *j = Job { id: j.id + 1, what: what.into(), state: "running".into(), stage: "Starting".into(), started_ms: now_ms(), ..Job::default() };
    Ok(())
}
fn end(ctx: &Ctx, result: Result<(PathBuf, bool, String), String>) {
    update(ctx, |j| {
        j.finished_ms = Some(now_ms());
        match result {
            Ok((folder, complete, text)) => {
                j.state = "done".into();
                j.complete = Some(complete);
                j.name = folder.file_name().map(|n| n.to_string_lossy().to_string());
                j.folder = Some(folder.to_string_lossy().to_string());
                j.stage = text.clone();
                j.log.push(text);
            }
            Err(e) => {
                j.state = "failed".into();
                j.stage = format!("The {} failed", noun(&j.what));
                j.log.push(e.clone());
                j.error = Some(e);
            }
        }
    });
}

/// Which controller this program is connected to, the way a backup remembers it. Null without a connection.
fn controller_now(ctx: &Ctx) -> Value {
    let s = ctx.status();
    let d = &s["director"];
    if d.is_null() {
        return Value::Null;
    }
    json!({ "name": d["name"], "address": s["host"], "uuid": d["uuid"], "version": d["version"] })
}

/// A name as it is kept: one line, not endless.
fn tidy(note: &str) -> String {
    note.trim().chars().filter(|c| !c.is_control()).take(80).collect()
}

/// `backup_start`: start a backup in the background. Progress arrives as the message
/// `tools.backup`, and `backup_status` answers the same thing.
pub fn start(ctx: &Ctx, args: &Args) -> AreaResult {
    let note = tidy(args.opt_str("note")?.unwrap_or(""));
    // Refused before any job starts if a name is unsafe or the bytes are not base64.
    let extras = extras_from_args(args)?;
    begin("backup")?;
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let _work = c4_ctx::work::begin("a backup");
        let result = async {
            let d = ctx.director().await.map_err(|e| e.to_string())?;
            let rest = ctx.rest().await.map_err(|e| e.to_string());
            let o = run_named(&ctx, &d, rest.as_ref().map_err(Clone::clone), &note, extras).await?;
            let complete = o.manifest["complete"] == true;
            let what = said_of(&o.manifest);
            Ok((o.folder, complete, if complete { format!("Backed up {what}. It is in Tools > Backup and Restore.") } else { format!("Backed up {what}, but something is missing. Select it in the list to see what.") }))
        }
        .await;
        end(&ctx, result);
    });
    status()
}

// ------------------------------------------------------------------ restore

/// The project of a backup, or of the controller (`"live"`).
pub async fn project_xml(ctx: &Ctx, name: &str) -> AreaResult<String> {
    if name == "live" {
        return Ok(ctx.director().await?.export_project(None).await?);
    }
    if let Some(file) = copy_file(ctx, name) {
        return Ok(c4_ctx::c4_core::mend_export(std::fs::read_to_string(file)?.trim_start_matches('\u{feff}')).into_owned());
    }
    saved_project(&folder_of(ctx, name)?)
}
/// The project file of a backup. One we made ourselves of an OS 3 controller until 2026-12-23 gets its drivers back.
fn saved_project(folder: &Path) -> AreaResult<String> {
    let t = std::fs::read_to_string(folder.join("project.xml"))?;
    Ok(c4_ctx::c4_core::mend_export(t.trim_start_matches('\u{feff}')).into_owned())
}

/// The events of a backup in words, by device and event. Empty for a backup that did not keep them (before 2026-12-23, or a .c4p).
pub fn titles_of(ctx: &Ctx, name: &str) -> std::collections::HashMap<(i64, i64), String> {
    folder_of(ctx, name).map(|f| saved_titles(&f)).unwrap_or_default()
}
fn saved_titles(folder: &Path) -> std::collections::HashMap<(i64, i64), String> {
    let all: Vec<Value> = std::fs::read(folder.join("live/events.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    all.iter().filter_map(|e| Some(((e["device"].as_i64()?, e["event"].as_i64()?), e["title"].as_str()?.to_string()))).collect()
}

/// The driver files of a backup.
fn saved_drivers(folder: &Path) -> AreaResult<Vec<(String, Vec<u8>)>> {
    let (mut out, real) = (Vec::new(), real_names(folder));
    for e in std::fs::read_dir(folder.join("drivers")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let name = real.get(&format!("drivers/{name}")).and_then(|r| r.strip_prefix("drivers/")).map(str::to_string).unwrap_or(name);
        if plain_file(&name) {
            out.push((name, std::fs::read(e.path())?));
        }
    }
    out.sort_by_key(|(n, _)| n.to_lowercase());
    Ok(out)
}

/// The driver files of a backup by its name; none when it cannot be read.
pub(crate) fn drivers_of(ctx: &Ctx, name: &str) -> Vec<(String, Vec<u8>)> {
    folder_of(ctx, name).and_then(|f| saved_drivers(&f)).unwrap_or_default()
}

/// The drivers of a backup that did not come with it, but from the library on this computer.
fn from_library(folder: &Path) -> Vec<String> {
    let manifest = manifest_of(folder);
    manifest["from_library"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(str::to_string)).collect()
}

/// The driver files in a project that we wrote ourselves (a plan) are copies from the library, all of them.
fn mark_from_library(folder: &Path) -> std::io::Result<()> {
    let mut manifest: Value = serde_json::from_slice(&std::fs::read(folder.join(MANIFEST))?)?;
    manifest["from_library"] = saved_drivers(folder).unwrap_or_default().into_iter().map(|d| d.0).collect();
    std::fs::write(folder.join(MANIFEST), serde_json::to_vec_pretty(&manifest)?)
}

/// Is our copy of a driver newer than the one on the controller? Never of the parts Control4 itself brings (.c4i):
/// those belong to its version of the controller.
fn is_newer(name: &str, ours: &[u8], theirs: &DriverFile) -> bool {
    let number = |v: &Value| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok());
    let version = || c4_area_drivers::driverfile::load_bytes(name, ours).ok().and_then(|l| c4_area_drivers::driverfile::parse(&l.xml).ok()).and_then(|v| number(&v["version"]));
    name.to_lowercase().ends_with(".c4z") && number(&theirs.raw["version"]).zip(version()).is_some_and(|(there, here)| here > there)
}

/// Which driver files the controller lacks, and which it has in another version. Of a `spare` one (see
/// [`from_library`]) the controller keeps its version, unless ours is newer.
fn drivers_to_install(saved: &[(String, Vec<u8>)], on_controller: &[DriverFile], spare: &[String]) -> (Vec<String>, Vec<String>) {
    let (mut missing, mut other) = (vec![], vec![]);
    for (name, data) in saved {
        match on_controller.iter().find(|d| d.filename.eq_ignore_ascii_case(name)) {
            None => missing.push(name.clone()),
            Some(d) if spare.contains(name) => if is_newer(name, data, d) { other.push(name.clone()) },
            Some(d) if md5_of(d).is_some_and(|m| !m.eq_ignore_ascii_case(&md5_hex(data))) => other.push(name.clone()),
            Some(_) => {}
        }
    }
    (missing, other)
}

/// The same for a real controller. Its list does not name every file it has: seen on one, seven drivers that had just been
/// backed up from it were missing in it. So what the list lacks is asked for by its name before it is called missing.
pub async fn drivers_lacking(rest: &ControllerRest, saved: &[(String, Vec<u8>)], spare: &[String]) -> Result<(Vec<String>, Vec<String>), String> {
    let list = rest.list_all_drivers().await.map_err(|e| e.to_string())?;
    let (missing, mut other) = drivers_to_install(saved, &list, spare);
    let mut asked = vec![];
    for name in missing { asked.push(async move { let r = rest.get_driver(&name).await; (name, r) }) }
    let (mut asked, mut gone) = (stream::iter(asked).buffered(AT_ONCE), vec![]);
    while let Some((name, there)) = asked.next().await {
        match there {
            Err(c4_ctx::c4_core::Error::Fault { message, .. }) if message == "HTTP 404" => gone.push(name),
            Err(e) => return Err(format!("{name}: {e}")),
            Ok(there) => {
                let version = c4_area_drivers::driverfile::load_bytes(&name, &there).ok().and_then(|l| c4_area_drivers::driverfile::parse(&l.xml).ok()).map(|v| v["version"].clone());
                let row = DriverFile { filename: name.clone(), raw: json!({ "md5sum": md5_hex(&there), "version": version }) };
                other.extend(drivers_to_install(&saved.iter().filter(|s| s.0 == name).cloned().collect::<Vec<_>>(), &[row], spare).1);
            }
        }
    }
    Ok((gone, other))
}

/// Why this backup cannot be put back, if so.
pub fn refuse(folder: &Path) -> Option<String> {
    let bad = verify(folder);
    if !bad.is_empty() {
        return Some(format!("This backup is damaged ({}).", bad.iter().take(3).cloned().collect::<Vec<_>>().join(", ")));
    }
    if summary(folder)["complete"] != true {
        return Some("This backup is incomplete. A restore from it would leave devices without their driver.".into());
    }
    let text = std::fs::read_to_string(folder.join("project.xml")).unwrap_or_default();
    if !text.trim_start().trim_start_matches('\u{feff}').starts_with("<currentstate") {
        return Some("The project in this backup is not in the form the controller takes back.".into());
    }
    // Said here, before a safety copy is made and driver files are put on the controller. The wire refuses it too.
    if c4_ctx::c4_core::guard::project_registers(&text) {
        return Some(c4_ctx::c4_core::guard::PROJECT_REGISTERS.into());
    }
    None
}

/// `restore_check`: what a restore would change, without changing anything.
pub async fn restore_check(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = args.str("name")?.to_string();
    let folder = folder_of(ctx, &name)?;
    let why = refuse(&folder);
    let saved = saved_drivers(&folder)?;
    // A local virtual Director is listed from its disk; a real controller over the wire.
    let local = match ctx.director().await {
        Ok(d) => virtual_driver_dir(ctx, &d).await,
        Err(_) => None,
    };
    let (missing, other, drivers_error) = match &local {
        Some(etc) => {
            let (m, o) = drivers_to_install(&saved, &disk_list(etc), &from_library(&folder));
            (m, o, None)
        }
        None => match ctx.rest().await {
            Err(e) => (vec![], vec![], Some(e.to_string())),
            Ok(r) => match drivers_lacking(&r, &saved, &from_library(&folder)).await {
                Ok((m, o)) => (m, o, None),
                Err(e) => (vec![], vec![], Some(e)),
            },
        },
    };
    let diff = crate::compare::run(ctx, &Args::new(json!({ "a": "live", "b": name }))).await?;
    let parts = parts_beside(&folder);
    let system = summary(&folder)["system"].clone();
    let blocked = why.or_else(|| drivers_error.as_ref().map(|e| format!("The controller's driver files could not be checked. {}", crate::util::in_words(e))));
    Ok(json!({
        "name": name, "system": system, "can": blocked.is_none(), "why_not": blocked,
        "drivers_missing": missing, "drivers_other": other, "drivers_saved": saved.len(),
        "beside": parts.iter().filter(|p| goes_back(p)).count(), "stays_in_backup": stays(&parts),
        "kinds": diff["kinds"], "differences": diff["differences"], "same": diff["same"], "notes": diff["notes"],
    }))
}

/// `restore_start`: put a backup back. Everything on the controller is replaced. Tried on sealed controllers with 3.4.2 and 4.3.0.
pub async fn restore_start(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = args.str("name")?.to_string();
    let folder = folder_of(ctx, &name)?;
    if let Some(why) = refuse(&folder) {
        return Err(AreaError::conflict(why));
    }
    if !args.bool_or("confirm", false)? {
        return Err(AreaError::new(
            409,
            "needs_confirm",
            "A restore replaces the whole project on the controller: rooms, devices, connections, programming and settings. Send confirm: true.",
        ));
    }
    ctx.before_change("Download", &format!("the whole project from {name}"))?;
    let rest = ctx.rest().await?;
    begin("restore")?;
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let _work = c4_ctx::work::begin("a restore");
        let result = async {
            let d = ctx.director().await.map_err(|e| e.to_string())?;
            restore(&ctx, &d, &folder, &rest).await
        }
        .await;
        ctx.invalidate("");
        end(&ctx, result);
    });
    status()
}

/// Put a backup back now. The op runs this in the background, after it was confirmed.
pub async fn restore(ctx: &Ctx, d: &Director, folder: &Path, rest: &ControllerRest) -> Result<(PathBuf, bool, String), String> {
    let text = saved_project(folder).map_err(|e| e.to_string())?;
    let saved = saved_drivers(folder).map_err(|e| e.to_string())?;

    stage(ctx, "Backing up what is on the controller now");
    let safety = run_named(ctx, d, Ok(rest), "Before a restore", BTreeMap::new()).await.map_err(|e| format!("Nothing was changed. The safety backup failed: {e}"))?;
    if safety.manifest["complete"] != true {
        return Err(format!("Nothing was changed. The safety backup is incomplete: {}", safety.manifest["problems"][0].as_str().unwrap_or("")));
    }
    let keep = format!("What was there before is in the list of backups: {}.", said_of(&safety.manifest));

    // A local virtual Director has no driver service: list and install straight on its disk. A real
    // controller is listed and installed over the wire, unchanged.
    let local = virtual_driver_dir(ctx, d).await;
    let (missing, other) = match &local {
        Some(etc) => drivers_to_install(&saved, &disk_list(etc), &from_library(folder)),
        None => drivers_lacking(rest, &saved, &from_library(folder)).await.map_err(|e| format!("Nothing was changed. The driver files could not be listed: {e}"))?,
    };
    let todo: Vec<&(String, Vec<u8>)> = saved.iter().filter(|(n, _)| missing.contains(n) || other.contains(n)).collect();
    update(ctx, |j| {
        j.total = todo.len();
        j.done = 0;
    });
    stage(ctx, format!("Installing {} driver files", todo.len()));
    // All of them come to an end, also when one is refused: none is left half sent.
    let mut refused = vec![];
    match &local {
        Some(etc) => {
            for (name, data) in todo {
                if let Err(e) = disk_write(etc, name, data) {
                    refused.push(format!("{name}: {e}"));
                }
                update(ctx, |j| j.done += 1);
            }
        }
        None => {
            let mut puts = vec![];
            for (name, data) in todo {
                puts.push(async move { (name, rest.put_driver_verified(name, data).await) })
            }
            let mut puts = stream::iter(puts).buffer_unordered(AT_ONCE);
            while let Some((name, r)) = puts.next().await {
                if let Err(e) = r {
                    refused.push(format!("{name}: {e}"));
                }
                update(ctx, |j| j.done += 1);
            }
        }
    }
    if !refused.is_empty() {
        return Err(format!("The project was not changed. {} of the driver files could not be installed ({}). {keep}", refused.len(), refused.join("; ")));
    }

    stage(ctx, "Sending the project");
    d.restore_project(&text, true)
        .await
        .map_err(|e| format!("The restore did not finish: {e}. {keep}"))?;

    stage(ctx, "Reading the project back and comparing");
    let back = d.export_project(None).await.map_err(|e| format!("The project was sent but could not be read back: {e}. {keep}"))?;
    let parse = |t: &str| Element::parse(t).map(crate::compare::Project::new).map_err(|e| e.to_string());
    let (mut was, now) = (parse(&text)?, parse(&back)?);
    // What a driver only shows about itself (its last command) is no setting, and is new after every start.
    was.readings = saved.iter().flat_map(|(file, bytes)| crate::compare::readings(file, bytes)).collect();
    let diff = crate::compare::compare(was, now);
    // Drivers write some of their settings themselves (a clock, a counter), so those are told apart.
    let count = |settings: bool| -> u64 {
        diff["kinds"].as_array().into_iter().flatten().filter(|k| (k["kind"] == "settings") == settings).filter_map(|k| k["differences"].as_u64()).sum()
    };
    let (n, moved) = (count(false), count(true));

    // Sounds and wallpaper: what is there and the same is left alone.
    let (parts, listed) = (parts_beside(folder), manifest_of(folder));
    let back: Vec<&String> = parts.iter().filter(|p| goes_back(p)).collect();
    let (mut put, mut failed) = (0, vec![]);
    if !back.is_empty() {
        update(ctx, |j| { j.total = back.len(); j.done = 0; });
        stage(ctx, format!("Putting {} sounds and pictures back", back.len()));
        for p in back {
            let to = format!("/media/{p}");
            let done = match std::fs::read(folder.join(lies(&listed["files"], p))) {
                Err(e) => Err(e.to_string()),
                Ok(data) if rest.get_file(&to).await.is_ok_and(|now| now == data) => Ok(false),
                Ok(data) => rest.put_file(&to, &data).await.map(|_| true).map_err(|e| e.to_string()),
            };
            match done { Ok(new) => put += usize::from(new), Err(e) => failed.push(format!("{p}: {e}")) }
            update(ctx, |j| j.done += 1);
        }
    }
    let mut also = String::new();
    if put > 0 { also += &format!(" Sounds and pictures put back: {put}.") }
    if !failed.is_empty() { also += &format!(" Sounds and pictures that could not be put back: {} ({}).", failed.len(), failed[0]) }
    let stay = stays(&parts);
    if !stay.is_empty() { also += &format!(" Not put back, but kept in the backup: {}.", stay.join(", ")) }
    also += &format!(" {keep}");
    if n > 0 {
        return Ok((safety.folder, false, format!("Restored, but {n} things read back differently. Compare the two projects.{also}")));
    }
    if moved > 0 {
        let said = if moved == 1 { "1 device setting reads".to_string() } else { format!("{moved} device settings read") };
        return Ok((safety.folder, failed.is_empty(), format!("Restored and read back. {said} back differently; a driver can change its own, so look at {} in Compare.{also}", if moved == 1 { "it" } else { "them" })));
    }
    Ok((safety.folder, failed.is_empty(), format!("Restored and read back the same.{also}")))
}

// ------------------------------------------------------------------ clear project

/// What is still there after a project was cleared, in words. `None`: only the empty project.
fn left_over(counts: &BTreeMap<String, usize>) -> Option<String> {
    let left: Vec<String> = [("rooms", "rooms"), ("devices", "devices"), ("connections", "connections"), ("addresses", "network addresses")]
        .iter()
        .filter_map(|(k, word)| counts.get(*k).filter(|n| **n > 0).map(|n| if *n == 1 { format!("1 {}", if *k == "addresses" { "network address" } else { word.trim_end_matches('s') }) } else { format!("{n} {word}") }))
        .collect();
    (!left.is_empty()).then(|| left.join(", "))
}

/// `project_clear`: Composer's File > Clear Project. A whole backup comes first; without one nothing is cleared.
/// Tried on a sealed controller with 4.3.0.
pub async fn project_clear(ctx: &Ctx, args: &Args) -> AreaResult {
    if !args.bool_or("confirm", false)? {
        return Err(AreaError::new(
            409,
            "needs_confirm",
            "This removes the whole project from the controller: rooms, devices, connections, agents and programming. Send confirm: true.",
        ));
    }
    ctx.before_change("New", "the whole project is cleared")?;
    let rest = ctx.rest().await?;
    begin("clear")?;
    let ctx = ctx.clone();
    tokio::spawn(async move {
        let _work = c4_ctx::work::begin("clearing the project");
        let result = async {
            let d = ctx.director().await.map_err(|e| e.to_string())?;
            clear(&ctx, &d, &rest).await
        }
        .await;
        ctx.invalidate("");
        end(&ctx, result);
    });
    status()
}

async fn clear(ctx: &Ctx, d: &Director, rest: &ControllerRest) -> Result<(PathBuf, bool, String), String> {
    stage(ctx, "Backing up what is on the controller now");
    let safety = run_named(ctx, d, Ok(rest), "Before Clear Project", BTreeMap::new()).await.map_err(|e| format!("Nothing was changed. The backup before it failed: {e}"))?;
    if safety.manifest["complete"] != true {
        return Err(format!("Nothing was changed. The backup before it is incomplete: {}", safety.manifest["problems"][0].as_str().unwrap_or("")));
    }
    let keep = format!("What was there before is in the list of backups: {}.", said_of(&safety.manifest));
    stage(ctx, "Clearing the project");
    d.new_project(true).await.and_then(|r| r.check()).map_err(|e| format!("The project was not cleared: {e}. {keep}"))?;
    stage(ctx, "Reading the project back");
    let mut left = None;
    // The controller takes the devices out one after the other.
    for wait in [1u64, 2, 4, 8, 15] {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        let back = d.export_project(None).await.map_err(|e| format!("The project was cleared but could not be read back: {e}. {keep}"))?;
        left = left_over(&project_counts(&Element::parse(&back).map_err(|e| e.to_string())?));
        if left.is_none() {
            return Ok((safety.folder, true, format!("The project is cleared. {keep}")));
        }
    }
    Err(format!("The controller still has {}. {keep}", left.unwrap_or_default()))
}

/// What a backup holds beside the project and its drivers, by its manifest.
fn parts_beside(folder: &Path) -> Vec<String> {
    let manifest = manifest_of(folder);
    manifest["files"].as_object().into_iter().flatten().filter_map(|(f, _)| beside(f)).filter(|f| f != "meta/manifest.json").collect()
}
/// What of it stays in the backup when it is put back, for people.
fn stays(parts: &[String]) -> Vec<&'static str> {
    OWN.iter().filter(|(p, _)| parts.iter().any(|f| f.starts_with(p))).map(|(_, called)| *called).collect()
}

// ------------------------------------------------------------------ files in and out

/// The last part of a name inside an archive, or nothing. Names in a file are never trusted.
fn base(name: &str) -> Option<String> {
    let n = name.replace('\\', "/");
    let n = n.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
    plain_file(&n).then_some(n)
}

/// One archive entry's name made safe to write as a single file on this computer, the way `backup_open`
/// already makes it: [`base`] reduces it to its last path component (so no directory in the archive can
/// steer the write with `..`, a leading `/`, or a Windows drive like `C:`), then [`on_disk`] turns the
/// characters Windows reads specially — above all the `:` that makes `C:x.c4i` a drive-relative path —
/// into `%XX` and marks reserved device names, so the result is always a plain name that lands inside the
/// folder it is joined to. `None` when the entry has no usable name (empty, hidden, pure traversal). The
/// caller still decides by extension whether to keep it. Shared so `from_file` unpacks exactly as here.
pub fn safe_member(name: &str) -> Option<String> {
    base(name).map(|b| on_disk(&b))
}

const MAX_MEMBER: u64 = 1 << 30;
/// How many driver files are on their way at once. A controller with OS 4 takes two seconds for each file it is
/// given, however small, and takes them side by side: 18 files in 4 seconds instead of 40.
const AT_ONCE: usize = 12;
const MAX_TOTAL: u64 = 6 << 30;

/// The names a driver gives itself.
fn driver_names(file: &str, data: &[u8]) -> Vec<String> {
    let text = if file.to_lowercase().ends_with(".c4z") {
        let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(data)) else { return vec![] };
        let Some(n) = (0..z.len()).find(|&i| z.by_index(i).is_ok_and(|f| f.name().is_ok_and(|n| n.eq_ignore_ascii_case("driver.xml")) && f.size() < 64 << 20)) else { return vec![] };
        let mut b = Vec::new();
        if z.by_index(n).map(|f| std::io::copy(&mut std::io::Read::take(f, 64 << 20), &mut b)).is_err() {
            return vec![];
        }
        b
    } else {
        data.to_vec()
    };
    let text = String::from_utf8_lossy(&text);
    let Some(at) = text.find("<devicedata") else { return vec![] };
    let Ok(root) = Element::parse(&text[at..]) else { return vec![] };
    root.child_text("name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).into_iter().collect()
}

/// A saved project as a backup folder.
///
/// Composer leaves out what every controller has. `library` gives the file of a driver that is on this computer: such a
/// file is put with the backup, and is only installed where the controller has none.
fn import(out_dir: &Path, path: &Path, library: impl Fn(&str) -> Option<PathBuf>) -> Result<PathBuf, String> {
    let bad = |e: &dyn std::fmt::Display| format!("This file could not be opened. {}", crate::util::in_words(&e.to_string()));
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).map_err(|e| bad(&e))?).map_err(|_| "This is not a saved project (.c4p) or a backup (.zip).".to_string())?;
    let stem = safe_name(&path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
    let (final_base, work) = place(out_dir, &stem).map_err(|e| bad(&e))?;
    std::fs::create_dir_all(work.join("drivers")).map_err(|e| bad(&e))?;
    private(&work, true);
    let mut w = Writer { work: work.clone(), files: BTreeMap::new() };
    let mut agents = BTreeMap::new();
    let mut problems = Vec::new();
    let mut project: Option<Vec<u8>> = None;
    let mut total = 0u64;
    let fail = |e: String| {
        let _ = std::fs::remove_dir_all(&work);
        e
    };
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(|e| fail(bad(&e)))?;
        // Our own section rides along untouched; it is never a driver or a project part, and never goes to a controller.
        if let Some(rel) = f.name().ok().and_then(|n| extras_rel(&n)).filter(|_| !f.is_dir()) {
            let mut data = Vec::new();
            std::io::copy(&mut std::io::Read::take(f, MAX_MEMBER + 1), &mut data).map_err(|e| fail(bad(&e)))?;
            total += data.len() as u64;
            if data.len() as u64 > MAX_MEMBER || total > MAX_TOTAL {
                return Err(fail("This file unpacks to more than is reasonable.".into()));
            }
            w.save(&rel, &data).map_err(|e| fail(bad(&e)))?;
            continue;
        }
        let part = f.name().ok().and_then(|n| beside(&n)).filter(|_| !f.is_dir());
        let Some(name) = f.name().ok().and_then(|n| base(&n)).filter(|_| !f.is_dir()) else { continue };
        let low = name.to_lowercase();
        let driver = part.is_none() && (low.ends_with(".c4z") || low.ends_with(".c4i"));
        if !driver && part.is_none() && !(low == "project.xml" && project.is_none()) {
            continue;
        }
        // The size in the archive is only a claim: what is unpacked is what counts.
        let mut data = Vec::new();
        std::io::copy(&mut std::io::Read::take(f, MAX_MEMBER + 1), &mut data).map_err(|e| fail(bad(&e)))?;
        total += data.len() as u64;
        if data.len() as u64 > MAX_MEMBER || total > MAX_TOTAL {
            return Err(fail("This file unpacks to more than is reasonable.".into()));
        }
        if driver {
            let rel = format!("drivers/{name}");
            if let Some(old) = w.files.get(&rel) {
                if old["sha256"] != json!(sha256_hex(&data)) {
                    problems.push(format!("two different files are called {name}; the first was kept"));
                }
                continue;
            }
            for n in driver_names(&name, &data) {
                agents.entry(n).or_insert(name.clone());
            }
            w.save(&rel, &data).map_err(|e| fail(bad(&e)))?;
        } else if let Some(part) = part {
            w.save(&part, &data).map_err(|e| fail(bad(&e)))?;
        } else {
            w.save("project.xml", &data).map_err(|e| fail(bad(&e)))?;
            project = Some(data);
        }
    }
    let project = project.ok_or_else(|| fail("There is no project in this file.".into()))?;
    let root = Element::parse(&String::from_utf8_lossy(&project)).map_err(|e| fail(format!("The project in this file is damaged: {e}")))?;
    let have: BTreeSet<String> = w.files.keys().filter_map(|k| k.strip_prefix("drivers/")).map(str::to_lowercase).collect();
    let (mut built_in, mut from_library) = (Vec::new(), Vec::new());
    for f in drivers_used(&root, &agents) {
        if have.contains(&f.to_lowercase()) {
            continue;
        }
        if is_built_in(&f) {
            built_in.push(f);
        } else if let Some(data) = library(&f).filter(|_| plain_file(&f)).and_then(|p| std::fs::read(p).ok()) {
            w.save(&format!("drivers/{f}"), &data).map_err(|e| fail(bad(&e)))?;
            from_library.push(f);
        } else {
            problems.push(format!("driver {f} is not in the file"));
        }
    }
    w.save("agents.json", serde_json::to_string_pretty(&agents).unwrap_or_default().as_bytes()).map_err(|e| fail(bad(&e)))?;
    let mut counts = project_counts(&root);
    counts.insert("driver files".into(), have.len() + from_library.len());
    count_beside(w.files.keys(), &mut counts);
    // A file saved by an older Composer, or by us, says nothing about the rest.
    let not_included: Vec<&str> = if w.files.contains_key("meta/manifest.json") { vec![] } else { ONLY_ITSELF.iter().copied().filter(|n| *n != "media library" || !w.files.contains_key("mm.db")).collect() };
    let complete = problems.is_empty();
    let manifest = json!({
        "complete": complete, "system": project_name(&root), "made": chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        "counts": counts, "problems": problems, "built_into_controller": built_in, "from_library": from_library, "not_included": not_included, "files": w.files,
        "opened_from": path.file_name().map(|n| n.to_string_lossy().to_string()),
    });
    std::fs::write(work.join(MANIFEST), serde_json::to_vec_pretty(&manifest).unwrap_or_default()).map_err(|e| fail(bad(&e)))?;
    private(&work.join(MANIFEST), false);
    let done = out_dir.join(if complete { final_base } else { format!("{final_base}-INCOMPLETE") });
    finish_folder(&work, &done, 25).map_err(|e| fail(bad(&e)))?;
    Ok(done)
}

/// `backup_open`: take a project saved by Composer (.c4p), or a backup copied from another
/// computer (.zip), into the list of backups.
pub async fn open_file(ctx: &Ctx, args: &Args) -> AreaResult {
    let path = home(args.str("path")?);
    let dir = backups_dir(ctx)?;
    let lib = c4_area_drivers::library::get(ctx).await?;
    let of = move |f: &str| c4_area_drivers::library::find(&lib, f).filter(|e| e.source == "file").map(|e| PathBuf::from(&e.latest.path));
    let folder = tokio::task::spawn_blocking(move || import(&dir, &path, of))
        .await
        .map_err(|e| AreaError::internal(e.to_string()))?
        .map_err(AreaError::bad_request)?;
    if args.bool_or("from_library", false)? {
        mark_from_library(&folder)?;
    }
    Ok(summary(&folder))
}

/// A path as people type it: `~` is the home folder.
fn home(path: &str) -> PathBuf {
    match path.trim().strip_prefix("~/").zip(dirs::home_dir()) {
        Some((rest, h)) => h.join(rest),
        None => PathBuf::from(path.trim()),
    }
}

/// The list a controller puts into its own backup, with the files as they go out now.
fn listed(list: &[u8], files: &[(String, usize, String)]) -> Option<Vec<u8>> {
    let mut v: Value = serde_json::from_slice(list).ok()?;
    let known: HashMap<String, &(String, usize, String)> = files.iter().map(|f| (f.0.to_lowercase(), f)).collect();
    let sources = v["manifest"]["sources"].as_array_mut()?;
    let mut seen = BTreeSet::new();
    for s in sources.iter_mut() {
        let Some(items) = s["items"].as_array_mut() else { continue };
        items.retain_mut(|i| {
            let Some((name, size, md5)) = i["archive-path"].as_str().and_then(|n| known.get(&n.to_lowercase())) else { return false };
            (i["archive-path"], i["size"]) = (json!(name), json!(size));
            if i.get("md5").is_some() { i["md5"] = json!(md5) }
            seen.insert(name.clone())
        });
    }
    let project = sources.iter_mut().find(|s| s["source"] == "project")?["items"].as_array_mut()?;
    for (name, size, md5) in files.iter().filter(|f| !seen.contains(&f.0)) {
        let Some(file) = name.strip_prefix("drivers/") else { continue };
        let kind = if file.to_lowercase().ends_with(".c4z") { "c4z" } else { "c4i" };
        project.push(json!({ "archive-path": name, "backup-path": format!("/opt/control4/var/drivers/{kind}/{file}"), "md5": md5, "size": size, "type": "file" }));
    }
    serde_json::to_vec_pretty(&v).ok()
}

/// One backup as the file Composer saves (`.c4p`): Composer opens it, and so do we. Read back.
/// Answers how many files are in it.
fn pack_out(folder: &Path, out: &Path) -> Result<usize, String> {
    use std::io::Write;
    const LIST: &str = "meta/manifest.json";
    let e = |e: &dyn std::fmt::Display| format!("The copy could not be written: {e}");
    let manifest: Value = serde_json::from_slice(&std::fs::read(folder.join(MANIFEST)).map_err(|x| e(&x))?).map_err(|x| e(&x))?;
    // Our own notes stay here, and Composer calls a file with nothing in it damaged. Our composer-extras/ section rides
    // along whole (an empty one included); real Composer ignores it, so it is kept out of nothing.
    let goes = |n: &str, f: &Value| extras_rel(n).is_some() || ((n == "project.xml" || n.starts_with("drivers/") || beside(n).is_some()) && n != LIST && f["bytes"] != 0);
    let names: Vec<&String> = manifest["files"].as_object().into_iter().flatten().filter(|(n, f)| goes(n, f)).map(|(n, _)| n).collect();
    let mut z = zip::ZipWriter::new(std::fs::File::create_new(out).map_err(|x| if x.kind() == std::io::ErrorKind::AlreadyExists { format!("There is already a file {}.", out.display()) } else { e(&x) })?);
    private(out, false);
    let how = zip::write::SimpleFileOptions::default();
    // Composer looks for the folders to say what is in the file.
    for top in ["drivers/", "announcements/", "wallpaper/", "images/", "control4_pictures/"] {
        if top == "drivers/" || names.iter().any(|n| n.starts_with(top)) {
            z.add_directory(top, how).map_err(|x| e(&x))?;
        }
    }
    if names.iter().any(|n| n.starts_with(EXTRAS)) {
        z.add_directory(EXTRAS, how).map_err(|x| e(&x))?;
    }
    let mut sums = vec![];
    for n in &names {
        let data = std::fs::read(folder.join(lies(&manifest["files"], n))).map_err(|x| e(&x))?;
        z.start_file(n.as_str(), how).map_err(|x| e(&x))?;
        z.write_all(&data).map_err(|x| e(&x))?;
        sums.push((n.to_string(), data.len(), md5_hex(&data)));
    }
    if let Some(list) = std::fs::read(folder.join(LIST)).ok().and_then(|l| listed(&l, &sums)) {
        z.add_directory("meta/", how).map_err(|x| e(&x))?;
        z.start_file(LIST, how).map_err(|x| e(&x))?;
        z.write_all(&list).map_err(|x| e(&x))?;
    }
    z.finish().map_err(|x| e(&x))?;
    let mut back = zip::ZipArchive::new(std::fs::File::open(out).map_err(|x| e(&x))?).map_err(|x| e(&x))?;
    for n in &names {
        let mut data = Vec::new();
        std::io::copy(&mut back.by_name(n).map_err(|x| e(&x))?, &mut data).map_err(|x| e(&x))?;
        if manifest["files"][n.as_str()]["sha256"] != json!(sha256_hex(&data)) {
            return Err(format!("The copy did not read back correctly ({n})."));
        }
    }
    Ok(names.len())
}

/// `backup_copy`: the whole backup as one `.c4p`, to put on a stick, send, or open in Composer.
pub async fn copy_out(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = args.str("name")?.to_string();
    // A safety copy is one file already: it goes out as it is.
    if let Some(file) = copy_file(ctx, &name) {
        let target = home(args.str("file")?);
        if !target.parent().is_some_and(Path::is_dir) {
            return Err(AreaError::not_found(format!("There is no folder {}. Choose one that is there.", target.parent().unwrap_or(&target).display())));
        }
        if target.exists() {
            return Err(AreaError::conflict(format!("There is already a file {}.", target.display())));
        }
        let data = std::fs::read(&file)?;
        std::fs::write(&target, &data)?;
        private(&target, false);
        if std::fs::read(&target)? != data {
            return Err(AreaError::not_confirmed("The copy did not read back the same."));
        }
        return Ok(json!({ "name": name, "file": target.to_string_lossy(), "files": 1 }));
    }
    let folder = folder_of(ctx, &name)?;
    let dir = match args.opt_str("folder")? {
        Some(f) => home(f),
        None => dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from(".")),
    };
    // "Example House 2026-12-23 0510.c4p"
    let s = summary(&folder);
    let words = |k: &str| s[k].as_str().unwrap_or("").chars().filter(|c| c.is_alphanumeric() || " -_".contains(*c)).collect::<String>().trim().to_string();
    let made = s["made"].as_str().and_then(|m| Some(format!("{} {}{}", m.get(..10)?, m.get(11..13)?, m.get(14..16)?)));
    let title = match (words("system"), made) { (s, Some(m)) if !s.is_empty() => format!("{s} {m}"), _ => name.clone() };
    let target = match args.opt_str("file")? { Some(f) => home(f), None => dir.join(format!("{title}.c4p")) };
    let dir = target.parent().map(Path::to_path_buf).unwrap_or(dir);
    // Only the downloads folder is made when it is missing: a folder somebody named and that is not there is a mistake.
    if (args.has("file") || args.has("folder")) && !dir.is_dir() {
        return Err(AreaError::not_found(format!("There is no folder {}. Choose one that is there.", dir.display())));
    }
    let out = target.clone();
    let files = tokio::task::spawn_blocking(move || std::fs::create_dir_all(&dir).map_err(|e| format!("The copy could not be written: {e}")).and_then(|()| pack_out(&folder, &out)))
        .await
        .map_err(|e| AreaError::internal(e.to_string()))?
        .map_err(|e| AreaError::new(500, "file", e))?;
    Ok(json!({ "name": name, "file": target.to_string_lossy(), "files": files }))
}

/// `backup_status`: the running or last backup job.
pub fn status() -> AreaResult {
    Ok(serde_json::to_value(&*job().lock().unwrap())?)
}

fn summary(folder: &Path) -> Value {
    let name = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let manifest: Option<Value> = std::fs::read(folder.join(MANIFEST)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let partial = name.ends_with(".partial");
    match manifest {
        Some(m) => {
            let files = m["files"].as_object();
            let bytes: u64 = files.map(|f| f.values().filter_map(|v| v["bytes"].as_u64()).sum()).unwrap_or(0);
            json!({
                "name": name,
                "folder": folder.to_string_lossy(),
                "complete": m["complete"].as_bool().unwrap_or(false),
                "system": m["system"],
                "note": m["note"].as_str().unwrap_or(""),
                "made": m["made"],
                "controller": m["controller"],
                "opened_from": m["opened_from"],
                "counts": m["counts"],
                "problems": m["problems"],
                "built_into_controller": m["built_into_controller"].as_array().map(|a| a.len()).unwrap_or(0),
                "not_included": m["not_included"],
                "files": files.map(|f| f.len()).unwrap_or(0),
                "bytes": bytes,
                "partial": partial,
            })
        }
        None => json!({
            "name": name, "folder": folder.to_string_lossy(), "complete": false, "partial": partial,
            "problems": [if partial { "This backup was interrupted before it finished." } else { "The manifest is missing." }],
            "files": 0, "bytes": 0,
        }),
    }
}

/// Where a backup came from, seen from the controller that is connected: `this`, `other`, `file` (a project somebody
/// opened) or `unknown` (made before backups remembered it). Never guessed from the name of the project.
fn origin(b: &Value, now: &Value) -> &'static str {
    if b["opened_from"].is_string() {
        return "file";
    }
    let id = |v: &Value| v["uuid"].as_str().map(|u| u.trim().to_lowercase()).filter(|u| !u.is_empty());
    match (id(&b["controller"]), id(now)) {
        (None, _) => "unknown",
        (Some(a), Some(b)) if a == b => "this",
        _ => "other",
    }
}

/// `backups`: the backups on this computer, newest first, and the safety copies made before something was removed.
pub async fn list(ctx: &Ctx) -> AreaResult {
    let dir = backups_dir(ctx)?;
    // What the project on the controller is called: the list on screen starts with the backups of this one.
    // Never asked for here: the list is on this computer and must not wait for a controller that is busy.
    let project = if ctx.is_connected() { ctx.items_known().and_then(|i| i.all().first().filter(|n| n.item_type == 1).map(|n| n.name.trim().to_string())) } else { None };
    let now = controller_now(ctx);
    let mut out: Vec<Value> = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let Ok(entry) = entry else { continue };
        if entry.path().is_dir() {
            out.push(summary(&entry.path()));
        }
    }
    out.extend(copies(ctx));
    for b in &mut out {
        b["origin"] = json!(origin(b, &now));
    }
    let made = |v: &Value| (v["made"].as_str().unwrap_or("").to_string(), v["name"].as_str().unwrap_or("").to_string());
    // A backup that never came to an end has no time of its own: its folder says it.
    out.sort_by_cached_key(|b| {
        let (at, name) = made(b);
        std::cmp::Reverse((if at.is_empty() { from_name(&name) } else { at }, name))
    });
    Ok(json!({ "folder": dir.to_string_lossy(), "controller": now, "project": project, "backups": out }))
}
/// "20261223-053320_Example_House" was made at 2026-12-23T05:33:20.
fn from_name(name: &str) -> String {
    match name.get(..15).filter(|n| n.chars().enumerate().all(|(i, c)| if i == 8 { c == '-' } else { c.is_ascii_digit() })) {
        Some(n) => format!("{}-{}-{}T{}:{}:{}", &n[..4], &n[4..6], &n[6..8], &n[9..11], &n[11..13], &n[13..15]),
        None => String::new(),
    }
}

// ------------------------------------------------------------------ safety copies

/// System Design saves the project before it removes or replaces something (`save_copy` of its area): one file with the
/// project, without the driver files, and beside it a small .json that says why, where there is one.
const COPIES: (&str, &str) = ("exports", "before-remove-");
/// How a copy is called where a backup is called by its folder.
const COPY: &str = "copy:";

fn copies(ctx: &Ctx) -> Vec<Value> {
    let Ok(dir) = ctx.data_dir(COPIES.0) else { return vec![] };
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    files.filter_map(|p| copy_of(&p)).collect()
}
fn copy_of(path: &Path) -> Option<Value> {
    use chrono::TimeZone;
    let name = path.file_name()?.to_str()?;
    let ms: i64 = name.strip_prefix(COPIES.1)?.strip_suffix(".xml")?.parse().ok()?;
    let about: Value = std::fs::read(path.with_extension("json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let made = chrono::Local.timestamp_millis_opt(ms).single()?.format("%Y-%m-%dT%H:%M:%S").to_string();
    Some(json!({
        "name": format!("{COPY}{name}"), "copy": true, "folder": path.parent()?.to_string_lossy(), "file": path.to_string_lossy(),
        "complete": true, "partial": false, "system": about["project"].as_str().map(str::to_string).or_else(|| name_in(path)), "controller": about["controller"], "note": about["why"].as_str().unwrap_or("Before a removal"),
        "made": made, "bytes": std::fs::metadata(path).map(|m| m.len()).unwrap_or(0), "files": 1, "problems": [], "counts": {},
        "not_included": ["driver files", "sounds and wallpaper"],
    }))
}
/// The name of the project in a project file. It stands at the very start, so only that is read.
fn name_in(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut start = Vec::new();
    std::fs::File::open(path).ok()?.take(4096).read_to_end(&mut start).ok()?;
    let text = String::from_utf8_lossy(&start);
    let (name, rest) = text.split_once("<name>")?.1.split_once("</name>")?;
    if !rest.trim_start().starts_with("<type>1</type>") {
        return None;
    }
    let name = name.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    Some(name.trim().to_string()).filter(|n| !n.is_empty())
}
/// The file of a copy, only for a name the list gave out.
fn copy_file(ctx: &Ctx, name: &str) -> Option<PathBuf> {
    name.starts_with(COPY).then(|| copies(ctx).into_iter().find(|c| c["name"] == name)).flatten().and_then(|c| c["file"].as_str().map(PathBuf::from))
}

/// The folder of one backup by its name. The name must be a plain folder name inside the
/// backups folder: no path parts.
fn folder_of(ctx: &Ctx, name: &str) -> AreaResult<PathBuf> {
    if name.starts_with(COPY) {
        return Err(AreaError::conflict("This is a safety copy: the project without its driver files. It can be compared, saved to a file and deleted, nothing else."));
    }
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.starts_with('.') {
        return Err(AreaError::bad_request("That is not the name of a backup."));
    }
    let path = backups_dir(ctx)?.join(name);
    if !path.is_dir() {
        return Err(AreaError::not_found(format!("There is no backup named {name}.")));
    }
    Ok(path)
}

/// `backup_verify`: re-read every file of one backup against its manifest.
pub fn verify_op(ctx: &Ctx, args: &Args) -> AreaResult {
    let folder = folder_of(ctx, args.str("name")?)?;
    let bad = verify(&folder);
    let mut s = summary(&folder);
    s["verified"] = json!(bad.is_empty());
    s["bad_files"] = json!(bad);
    Ok(s)
}

/// `backup_detail`: the manifest of one backup, file list included.
pub fn detail(ctx: &Ctx, args: &Args) -> AreaResult {
    let folder = folder_of(ctx, args.str("name")?)?;
    let manifest: Value = std::fs::read(folder.join(MANIFEST))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or_else(|| AreaError::not_found("This backup has no manifest."))?;
    let mut s = summary(&folder);
    s["manifest"] = manifest;
    Ok(s)
}

/// `backup_note`: a few words of the person's own for one backup ("before the lighting change"), so that two of the
/// same house can be told apart. Kept with the backup on this computer; the controller is not touched.
pub fn note(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = args.str("name")?;
    let folder = folder_of(ctx, name)?;
    let note = tidy(args.str("note")?);
    let path = folder.join(MANIFEST);
    let mut manifest: Value = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(|| AreaError::conflict("This backup has no list of its files, so it cannot be given a name."))?;
    let was = manifest["note"].as_str().unwrap_or("").to_string();
    manifest["note"] = json!(note);
    std::fs::write(&path, serde_json::to_vec_pretty(&manifest).map_err(|e| AreaError::internal(e.to_string()))?)?;
    private(&path, false);
    if summary(&folder)["note"] != json!(note) {
        return Err(AreaError::not_confirmed("The name did not read back from the backup."));
    }
    Ok(json!({ "name": name, "note": note, "undo": [{ "op": "backup_note", "args": { "name": name, "note": was } }] }))
}

/// `backup_delete`: delete one backup folder from this computer. Nothing on the
/// controller changes.
pub fn delete(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = args.str("name")?;
    if !args.bool_or("confirm", false)? {
        return Err(AreaError::new(409, "needs_confirm", "Deleting a backup cannot be undone. Send confirm: true."));
    }
    {
        let j = job().lock().unwrap();
        if j.state == "running" {
            return Err(AreaError::conflict(format!("A {} is running. Wait for it to finish.", noun(&j.what))));
        }
    }
    if let Some(file) = copy_file(ctx, name) {
        std::fs::remove_file(&file)?;
        let _ = std::fs::remove_file(file.with_extension("json"));
        return Ok(json!({ "deleted": name }));
    }
    let folder = folder_of(ctx, name)?;
    std::fs::remove_dir_all(&folder)?;
    Ok(json!({ "deleted": name }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Never guessed from the name of the project: two houses can be called the same.
    #[test]
    fn an_empty_project_is_told_from_one_that_still_has_something() {
        let count = |body: &str| left_over(&project_counts(&Element::parse(&format!("<currentstate><systemitems>{body}</systemitems></currentstate>")).unwrap()));
        assert_eq!(count("<item><id>1</id><name>Project</name><type>1</type></item><item><id>100001</id><name>Variables</name><type>9</type></item>"), None);
        assert_eq!(count("<item><id>1</id><type>1</type><subitems><item><id>5</id><type>8</type></item><item><id>6</id><type>6</type></item></subitems></item>").as_deref(), Some("1 room, 1 device"));
    }
    #[test]
    fn a_backup_says_which_controller_it_came_from() {
        let now = json!({ "name": "Rack", "uuid": "AB-1" });
        let of = |v: Value| origin(&v, &now);
        assert_eq!(of(json!({ "controller": { "uuid": "ab-1" }, "opened_from": null })), "this");
        assert_eq!(of(json!({ "controller": { "uuid": "ab-2" } })), "other");
        assert_eq!(of(json!({ "controller": null, "system": "Example House" })), "unknown");
        assert_eq!(of(json!({ "controller": { "uuid": "" } })), "unknown");
        assert_eq!(of(json!({ "opened_from": "house.c4p" })), "file");
        // Nothing connected: it is of some other controller, not of this one.
        assert_eq!(origin(&json!({ "controller": { "uuid": "ab-1" } }), &Value::Null), "other");
        assert_eq!((from_name("20261223-053320_Example_House").as_str(), from_name("Example House").as_str()), ("2026-12-23T05:33:20", ""));
        assert_eq!(said_of(&json!({ "system": "Example House", "note": "before the lighting change", "made": "2026-12-23T14:20:18" })), "Example House (before the lighting change), 14:20");
    }
    #[test]
    fn a_safety_copy_is_read_with_its_reason() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("before-remove-01798060800000.xml");
        std::fs::write(&file, "<currentstate><systemitems><item><id>1</id><name>Tom &amp; Ann</name><type>1</type></item></systemitems></currentstate>").unwrap();
        let c = copy_of(&file).unwrap();
        assert_eq!(c["system"], "Tom & Ann", "an old copy has no .json: the project says its name itself");
        assert_eq!((c["note"].as_str(), c["name"].as_str(), c["copy"].as_bool()), (Some("Before a removal"), Some("copy:before-remove-01798060800000.xml"), Some(true)));
        std::fs::write(file.with_extension("json"), r#"{"why":"Before removing Shades","project":"Example House","controller":{"uuid":"ab-1"}}"#).unwrap();
        let c = copy_of(&file).unwrap();
        assert_eq!((c["note"].as_str(), c["system"].as_str()), (Some("Before removing Shades"), Some("Example House")));
        // Something else in that folder is no copy.
        assert!(copy_of(&dir.path().join("house.xml")).is_none());
    }

    #[test]
    fn md5_known_values() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(md5_hex(b"The quick brown fox jumps over the lazy dog"), "9e107d9d372bb6826bd81d3542a419d6");
        // longer than one block
        assert_eq!(
            md5_hex(b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    #[test]
    fn two_backups_in_one_second() {
        let dir = tempfile::tempdir().unwrap();
        let mut names = BTreeSet::new();
        for n in 0..4 {
            let (base, work) = place(dir.path(), "Example_House").unwrap();
            // One goes on, one is done, one is incomplete.
            match n {
                0 => {}
                1 => std::fs::rename(&work, dir.path().join(&base)).unwrap(),
                _ => std::fs::rename(&work, dir.path().join(format!("{base}-INCOMPLETE"))).unwrap(),
            }
            names.insert(base);
        }
        assert_eq!(names.len(), 4, "{names:?}");
    }
    /// Why no backup could be made on Windows: one picture of the controller with a colon in its name was enough.
    #[test]
    fn names_that_windows_refuses_do_not_end_the_backup() {
        assert_eq!(on_disk("wallpaper/user/Movie: Part 1?.jpg"), "wallpaper/user/Movie%3A Part 1%3F.jpg");
        assert_eq!((on_disk("announcements/aux.wav").as_str(), on_disk("announcements/End.").as_str(), on_disk("drivers/light v2.c4z").as_str()), ("announcements/_aux.wav", "announcements/End%2E", "drivers/light v2.c4z"));
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("w.partial");
        std::fs::create_dir(&work).unwrap();
        let mut w = Writer { work: work.clone(), files: BTreeMap::new() };
        w.save("project.xml", PROJECT.as_bytes()).unwrap();
        for (n, d) in [("announcements/Bell.wav", b"1"), ("announcements/bell.wav", b"2"), ("announcements/Who: me?.wav", b"3"), ("drivers/a:b.c4z", b"4"), ("composer-extras/plan/a?.png", b"5")] { w.save(n, d).unwrap() }
        std::fs::write(work.join(MANIFEST), json!({ "complete": true, "files": w.files }).to_string()).unwrap();
        let done = dir.path().join("done");
        finish_folder(&work, &done, 1).unwrap();
        assert!(verify(&done).is_empty(), "{:?}", verify(&done));
        let mut on: Vec<PathBuf> = vec![];
        collect_files(&done, &mut on);
        let names: BTreeSet<String> = on.iter().map(|p| p.strip_prefix(&done).unwrap().to_string_lossy().to_lowercase()).collect();
        assert!(names.len() == on.len() && names.iter().all(|n| !n.contains([':', '?'])), "{names:?}");
        // Under their real names they are told, go back and go out.
        assert_eq!(parts_beside(&done), ["announcements/Bell.wav", "announcements/Who: me?.wav", "announcements/bell.wav"]);
        assert_eq!(saved_drivers(&done).unwrap()[0].0, "a:b.c4z");
        assert!(folder_extras(&done).contains_key("plan/a?.png"));
        let out = dir.path().join("out.c4p");
        pack_out(&done, &out).unwrap();
        let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut said = String::new();
        std::io::Read::read_to_string(&mut z.by_name("announcements/bell.wav").unwrap(), &mut said).unwrap();
        assert_eq!(said, "2");
        assert!(z.by_name("announcements/Who: me?.wav").is_ok());
    }
    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_written_is_named_and_the_rest_goes_on() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("announcements"), "in the way").unwrap();
        let mut w = Writer { work: dir.path().into(), files: BTreeMap::new() };
        let mut problems = vec![];
        w.try_save("announcements/Bell.wav", b"1", &mut problems).unwrap();
        w.try_save("mm.db", b"2", &mut problems).unwrap();
        assert!(problems.len() == 1 && problems[0].starts_with("announcements/Bell.wav could not be written"), "{problems:?}");
        assert!(w.files.contains_key("mm.db") && !w.files.contains_key("announcements/Bell.wav"));
        let denied = not_written(Path::new("/x/backups"), &std::io::ErrorKind::PermissionDenied.into());
        assert!(denied.contains("/x/backups") && denied.contains("virus scanner"), "{denied}");
    }
    #[test]
    fn a_folder_that_cannot_be_renamed_is_copied() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::create_dir_all(from.join("live")).unwrap();
        std::fs::write(from.join("live/x"), "1").unwrap();
        copy_all(&from, &to).unwrap();
        assert_eq!(std::fs::read(to.join("live/x")).unwrap(), b"1");
        // What stands there already is never written over.
        assert!(finish_folder(&from, &to, 1).is_err());
        assert!(from.exists());
    }
    #[test]
    fn safe_names() {
        assert_eq!(safe_name("My House #1"), "My_House__1");
        assert_eq!(safe_name(""), "system");
        assert_eq!(base("a\\b/../x.c4z").as_deref(), Some("x.c4z"));
        assert!(base("../..").is_none() && base("x/.hidden").is_none());

        // `safe_member` is the one sanitizer `from_file` (c4-area-plan) shares with the backup unpack
        // here, so an entry name in a saved project can never be written outside the folder it unpacks
        // into. The `:` is the real danger: on Windows `C:x.c4i` is a drive-relative path, so joining it
        // to a folder drops the folder. `on_disk` turns it into `%3A`, which is a plain name everywhere.
        assert_eq!(safe_member("C:x.c4i").as_deref(), Some("C%3Ax.c4i"));
        assert_eq!(safe_member("C:x.c4z").as_deref(), Some("C%3Ax.c4z"));
        assert_eq!(safe_member("drivers/C:x.c4z").as_deref(), Some("C%3Ax.c4z"));
        assert_eq!(safe_member("a.c4i:x.c4i").as_deref(), Some("a.c4i%3Ax.c4i"));
        assert_eq!(safe_member("C:x.txt").as_deref(), Some("C%3Ax.txt"));
        // Reserved Windows device names are marked, never left to open a device.
        assert_eq!(safe_member("CON.c4i").as_deref(), Some("_CON.c4i"));
        // Directory traversal and a leading slash are reduced to the last plain component.
        assert_eq!(safe_member("../../esc.c4i").as_deref(), Some("esc.c4i"));
        assert_eq!(safe_member("..\\..\\esc.c4i").as_deref(), Some("esc.c4i"));
        assert_eq!(safe_member("/esc.c4i").as_deref(), Some("esc.c4i"));
        assert_eq!(safe_member("C:/Windows/Temp/x").as_deref(), Some("x"));
        // A legitimate driver in a sub-folder keeps its own plain name, so real projects read unchanged.
        assert_eq!(safe_member("drivers/tv.c4i").as_deref(), Some("tv.c4i"));
        assert_eq!(safe_member("project.xml").as_deref(), Some("project.xml"));
        // No usable name: nothing is written.
        assert!(safe_member("../..").is_none() && safe_member("").is_none() && safe_member(".hidden").is_none());
        // Whatever the entry, the result is always a single plain component that stays inside any folder
        // it is joined to — no separator, no drive colon, never empty, never hidden.
        for raw in ["C:x.c4i", "drivers/C:x.c4z", "a.c4i:x.c4i", "..\\..\\esc.c4i", "/esc.c4i", "CON.c4i", "drivers/tv.c4i"] {
            let s = safe_member(raw).unwrap();
            assert!(!s.is_empty() && !s.contains([':', '/', '\\']) && !s.starts_with('.'), "unsafe from {raw:?}: {s:?}");
            let dir = Path::new("/unpack/here");
            assert_eq!(dir.join(&s).parent(), Some(dir), "escaped out of the folder from {raw:?}: {s:?}");
        }
    }

    #[test]
    fn a_saved_project_becomes_a_backup_and_goes_out_and_in_again() {
        let none = |_: &str| None;
        let dir = tempfile::tempdir().unwrap();
        let driver = zipped(&[("driver.xml", b"<?xml version=\"1.0\"?><devicedata><name>Example Light</name></devicedata>")]);
        assert_eq!(driver_names("x.c4z", &driver), ["Example Light"]);
        let agent = b"<devicedata><name>Scheduler</name></devicedata>";
        let c4p = dir.path().join("Example.c4p");
        let all: &[(&str, &[u8])] = &[
            ("..\\..\\light_example.c4z", &driver),
            ("d/roomdevice.c4i", b"<devicedata/>"),
            ("d/light_v2.c4i", b"<devicedata/>"),
            ("d/sched.c4i", agent),
            ("Project.xml", PROJECT.as_bytes()),
            ("/etc/passwd", b"x"),
            ("announcements/Door bell.wav", b"RIFF"),
            ("wallpaper/onscreen/custom/lake.jpg", b"jpg"),
            ("announcements/../../out.wav", b"x"),
            ("mm.db", b"db"),
        ];
        std::fs::write(&c4p, zipped(all)).unwrap();
        let folder = import(dir.path(), &c4p, none).unwrap();
        assert!(verify(&folder).is_empty());
        let s = summary(&folder);
        assert_eq!((&s["complete"], &s["system"]), (&json!(true), &json!("Example Home")), "{s:#}");
        assert!(folder.join("drivers/light_example.c4z").is_file());
        assert!(refuse(&folder).is_none());
        assert_eq!((&s["counts"]["sounds"], &s["counts"]["wallpapers"], &s["not_included"]), (&json!(1), &json!(1), &json!(["cover art", "users of the screens"])), "{s:#}");
        let parts = parts_beside(&folder);
        assert_eq!(parts, ["announcements/Door bell.wav", "mm.db", "wallpaper/onscreen/custom/lake.jpg"]);
        assert_eq!((parts.iter().filter(|p| goes_back(p)).count(), stays(&parts)), (2, vec!["the media library"]));
        assert_eq!(std::fs::read(folder.join("announcements/Door bell.wav")).unwrap(), b"RIFF");
        assert!(!dir.path().join("out.wav").exists() && beside("announcements/../../out.wav").is_none() && beside("/etc/passwd").is_none());
        let (drivers, beside_it) = unpack(std::fs::read(&c4p).unwrap()).unwrap();
        assert_eq!((drivers.len(), beside_it.len()), (0, 3), "only what stands in drivers/ is a driver here");

        // Out again as a file for Composer: its folders, its list with the right sums, nothing of ours.
        let list = json!({ "manifest": { "manifest-version": 1, "sources": [
            { "source": "project", "items": [{ "archive-path": "project.xml", "md5": "old", "size": 1, "type": "file" }, { "archive-path": "drivers/gone.c4z", "md5": "x", "size": 1, "type": "file" }] },
            { "source": "announcements", "items": [{ "archive-path": "announcements/Door Bell.wav", "md5": "old", "size": 1, "type": "file" }] }] } });
        std::fs::create_dir_all(folder.join("meta")).unwrap();
        std::fs::write(folder.join("meta/manifest.json"), list.to_string()).unwrap();
        let out = dir.path().join("Out.c4p");
        assert_eq!(pack_out(&folder, &out).unwrap(), 8);
        assert!(pack_out(&folder, &out).unwrap_err().contains("already"));
        let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).collect();
        names.sort();
        assert_eq!(names, ["announcements/", "announcements/Door bell.wav", "drivers/", "drivers/light_example.c4z", "drivers/light_v2.c4i", "drivers/roomdevice.c4i", "drivers/sched.c4i", "meta/", "meta/manifest.json", "mm.db", "project.xml", "wallpaper/", "wallpaper/onscreen/custom/lake.jpg"]);
        let new: Value = serde_json::from_reader(z.by_name("meta/manifest.json").unwrap()).unwrap();
        let first = &new["manifest"]["sources"][0]["items"];
        assert_eq!((&first[0]["md5"], &first[0]["size"], first.as_array().unwrap().len()), (&json!(md5_hex(PROJECT.as_bytes())), &json!(PROJECT.len()), 5), "{new:#}");
        assert_eq!(new["manifest"]["sources"][1]["items"][0], json!({ "archive-path": "announcements/Door bell.wav", "md5": md5_hex(b"RIFF"), "size": 4, "type": "file" }));
        let again = import(dir.path(), &out, none).unwrap();
        assert_eq!(std::fs::read(again.join("project.xml")).unwrap(), PROJECT.as_bytes());
        assert!(refuse(&again).is_none());
        std::fs::remove_dir_all(&again).unwrap();

        // One driver less: marked, and not to be restored.
        std::fs::write(&c4p, zipped(&all[1..])).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let folder = import(dir.path(), &c4p, none).unwrap();
        assert!(folder.to_string_lossy().ends_with("-INCOMPLETE"));
        assert!(refuse(&folder).unwrap().contains("incomplete"));

        // The same, but the driver is in the library, and an agent that is part of the controller.
        let kept = dir.path().join("kept.c4z");
        std::fs::write(&kept, &driver).unwrap();
        let with_agent = PROJECT.replace("<name>Scheduler</name><type>9</type><itemdata>", "<name>Scheduler</name><type>9</type><itemdata><config_data_file>control4_agent_scheduler.c4i</config_data_file>");
        assert_ne!(with_agent, PROJECT);
        std::fs::write(&c4p, zipped(&[all[1], all[2], ("project.xml", with_agent.as_bytes())])).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let folder = import(dir.path(), &c4p, |f| (f == "light_example.c4z").then(|| kept.clone())).unwrap();
        assert!(refuse(&folder).is_none(), "{:#}", summary(&folder));
        assert_eq!(from_library(&folder), ["light_example.c4z"]);
        assert!(folder.join("drivers/light_example.c4z").is_file());

        assert!(import(dir.path(), Path::new("/no/such/file.c4p"), none).is_err());
        std::fs::write(&c4p, zipped(&all[..1])).unwrap();
        assert!(import(dir.path(), &c4p, none).unwrap_err().contains("no project"));
        assert!(!std::fs::read_dir(dir.path()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".partial")));
    }

    #[test]
    fn only_missing_and_different_drivers_are_installed() {
        let saved = vec![("A.c4z".to_string(), b"1".to_vec()), ("b.c4z".into(), b"2".to_vec()), ("c.c4z".into(), b"3".to_vec())];
        let on = |n: &str, d: &[u8]| DriverFile { filename: n.into(), raw: json!({ "md5sum": md5_hex(d) }) };
        let there = [on("a.c4z", b"1"), on("b.c4z", b"old")];
        assert_eq!(drivers_to_install(&saved, &there, &[]), (vec!["c.c4z".to_string()], vec!["b.c4z".to_string()]));
        assert_eq!(drivers_to_install(&saved, &there, &["b.c4z".into(), "c.c4z".into()]), (vec!["c.c4z".to_string()], vec![]));
        // A plan brings our copies: only a newer driver goes over the one of the controller, and never a part of Control4 itself.
        let file = |v: u32| format!("<devicedata><name>Lamp</name><version>{v}</version><control>lua_gen</control></devicedata>").into_bytes();
        let row = |name: &str, v: &str| DriverFile { filename: name.into(), raw: json!({ "md5sum": "0", "version": v }) };
        let zip = |v| zipped(&[("driver.xml", &file(v)[..])]);
        assert!(is_newer("lamp.c4z", &zip(8), &row("lamp.c4z", "7")));
        assert!(!is_newer("lamp.c4z", &zip(8), &row("lamp.c4z", "8")) && !is_newer("lamp.c4z", &zip(8), &row("lamp.c4z", "12")));
        assert!(!is_newer("light_v2.c4i", &file(9), &row("light_v2.c4i", "8")));
    }

    fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (n, d) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, d).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    const PROJECT: &str = r#"<currentstate><systemitems>
        <item><id>1</id><name>Example Home</name><type>1</type><subitems>
          <item><id>10</id><name>Living Room</name><type>8</type><itemdata><config_data_file>roomdevice.c4i</config_data_file></itemdata><subitems>
            <item><id>11</id><name>Lamp</name><type>6</type><itemdata><config_data_file>light_example.c4z</config_data_file></itemdata>
              <devicedata><config><commands><item><name>not a project item</name></item></commands></config></devicedata></item>
            <item><id>12</id><name>Lamp</name><type>7</type><itemdata><config_data_file>light_v2.c4i</config_data_file></itemdata></item>
          </subitems></item>
          <item><id>20</id><name>Scheduler</name><type>9</type><itemdata></itemdata></item>
        </subitems></item></systemitems>
        <bindings><binding><bound/></binding></bindings>
        <networkbindings><networkbinding/></networkbindings>
        <event_mgr><event><codeitem><id>0</id><subitems><codeitem><id>5</id></codeitem></subitems></codeitem></event></event_mgr>
      </currentstate>"#;

    #[test]
    fn reads_a_project() {
        let p = Element::parse(PROJECT).unwrap();
        assert_eq!(project_name(&p), "Example Home");
        let c = project_counts(&p);
        assert_eq!(c["steps"], 1, "the line around a script is no step");
        // An event that was once looked at and never filled has only that line. One with an If has the steps inside it too.
        let more = PROJECT.replace("</event_mgr>", "<event><codeitem><id>0</id></codeitem></event><event><codeitem><id>0</id><subitems><codeitem><id>7</id><subitems><codeitem><id>8</id></codeitem></subitems></codeitem></subitems></codeitem></event></event_mgr>");
        assert_eq!(project_counts(&Element::parse(&more).unwrap())["steps"], 3);
        assert_eq!(c["connections"], 1);
        assert_eq!(c["addresses"], 1);
        assert_eq!(c["rooms"], 1);
        assert_eq!(c["devices"], 1);
        assert_eq!(c["proxies"], 1);
        assert_eq!(c["agents"], 1);
        assert_eq!(c["other items"], 1);

        let mut agents = BTreeMap::new();
        agents.insert("Scheduler".to_string(), "control4_agent_scheduler.c4i".to_string());
        let used: Vec<String> = drivers_used(&p, &agents).into_iter().collect();
        assert_eq!(used, vec!["control4_agent_scheduler.c4i", "light_example.c4z", "light_v2.c4i", "roomdevice.c4i"]);
    }

    #[test]
    fn verify_catches_a_changed_file() {
        let dir = std::env::temp_dir().join(format!("c4-tools-verify-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("live")).unwrap();
        let mut w = Writer { work: dir.clone(), files: BTreeMap::new() };
        w.save("project.xml", PROJECT.as_bytes()).unwrap();
        w.save("live/versions.xml", b"<c4soap/>").unwrap();
        assert!(saved_titles(&dir).is_empty());
        w.save("live/events.json", json!([{ "device": 68, "event": 5401, "title": "When Welcome is pushed" }]).to_string().as_bytes()).unwrap();
        assert_eq!(saved_titles(&dir)[&(68, 5401)], "When Welcome is pushed");
        std::fs::write(dir.join(MANIFEST), serde_json::to_vec(&json!({ "complete": true, "files": w.files })).unwrap()).unwrap();
        assert!(verify(&dir).is_empty());
        std::fs::write(dir.join("live/versions.xml"), b"<changed/>").unwrap();
        assert_eq!(verify(&dir), vec!["live/versions.xml".to_string()]);
        std::fs::remove_file(dir.join("project.xml")).unwrap();
        let bad = verify(&dir);
        assert!(bad.contains(&"project.xml".to_string()) && bad.contains(&"project.xml unreadable".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A small project that opens as complete on its own: it names only a built-in driver, so none is missing.
    const PLAN: &str = r#"<currentstate><systemitems>
        <item><id>1</id><name>Plan House</name><type>1</type><subitems>
          <item><id>10</id><name>Den</name><type>8</type><itemdata><config_data_file>roomdevice.c4i</config_data_file></itemdata></item>
        </subitems></item></systemitems></currentstate>"#;

    #[test]
    fn base64_decodes_the_test_vectors() {
        let d = |s: &str| b64_decode(s).unwrap();
        assert_eq!(d(""), b"");
        assert_eq!(d("Zg=="), b"f");
        assert_eq!(d("Zm8="), b"fo");
        assert_eq!(d("Zm9v"), b"foo");
        assert_eq!(d("Zm9vYg=="), b"foob");
        assert_eq!(d("Zm9vYmE="), b"fooba");
        assert_eq!(d("Zm9vYmFy"), b"foobar");
        // Newlines and spaces are ignored, padding is optional.
        assert_eq!(d("Zm9v\n Ym Fy"), b"foobar");
        assert_eq!(d("Zm9vYmE"), b"fooba");
        // A character that is not base64 is refused.
        assert!(b64_decode("not base64!!").is_none());
    }

    #[test]
    fn extras_names_are_made_safe() {
        assert_eq!(extras_key("blueprint.json").as_deref(), Some("composer-extras/blueprint.json"));
        assert_eq!(extras_key("plan/ports.json").as_deref(), Some("composer-extras/plan/ports.json"));
        assert_eq!(extras_key("  keypads.json  ").as_deref(), Some("composer-extras/keypads.json"));
        for bad in ["", "../secret", "/etc/passwd", "a/../b", ".hidden", "a//b"] {
            assert!(extras_key(bad).is_none(), "{bad} should be refused");
        }
        assert_eq!(extras_rel("composer-extras/x/y.json").as_deref(), Some("composer-extras/x/y.json"));
        assert_eq!(extras_rel("composer-extras\\x.json").as_deref(), Some("composer-extras/x.json"));
        assert!(extras_rel("composer-extras/../x").is_none());
        assert!(extras_rel("drivers/x.c4z").is_none() && extras_rel("project.xml").is_none());
    }

    #[test]
    fn extras_are_parsed_from_both_shapes_and_bad_ones_refused() {
        let list = Args::new(json!({ "extras": [{ "path": "blueprint.json", "b64": "Zm9v" }, { "path": "plan/ports.json", "b64": "YmFy" }] }));
        let got = extras_from_args(&list).unwrap();
        assert_eq!(got["composer-extras/blueprint.json"], b"foo");
        assert_eq!(got["composer-extras/plan/ports.json"], b"bar");
        assert_eq!(extras_from_args(&Args::new(json!({ "extras": { "a.json": "Zm9v" } }))).unwrap()["composer-extras/a.json"], b"foo");
        // Nothing supplied: an empty map, so a backup is byte-for-byte as before.
        assert!(extras_from_args(&Args::new(json!({}))).unwrap().is_empty());
        assert!(extras_from_args(&Args::new(json!({ "extras": [{ "path": "../x", "b64": "Zm9v" }] }))).is_err());
        assert!(extras_from_args(&Args::new(json!({ "extras": [{ "path": "x", "b64": "!!" }] }))).is_err());
        assert!(extras_from_args(&Args::new(json!({ "extras": [{ "b64": "Zm9v" }] }))).is_err());
    }

    #[test]
    fn composer_extras_ride_along_in_a_c4p_and_come_back_byte_for_byte() {
        let none = |_: &str| None;
        let dir = tempfile::tempdir().unwrap();
        // Opaque bytes, invalid UTF-8 on purpose: the carrier must not care what is in them.
        let blueprint: &[u8] = &[0, 159, 146, 150, b'{', b'}', 0xFF];
        let ports: &[u8] = br#"{"ports":[{"id":1,"to":"A"}]}"#;
        let c4p = dir.path().join("Plan.c4p");
        let all: &[(&str, &[u8])] = &[
            ("project.xml", PLAN.as_bytes()),
            ("drivers/lamp.c4i", b"<devicedata/>"),
            ("composer-extras/blueprint.json", blueprint),
            ("composer-extras/plan/ports.json", ports),
            // Never trusted: a name that climbs out is dropped, and nothing is written outside the backup.
            ("composer-extras/../escape.json", b"evil"),
        ];
        std::fs::write(&c4p, zipped(all)).unwrap();
        let want: BTreeMap<String, Vec<u8>> =
            [("blueprint.json".to_string(), blueprint.to_vec()), ("plan/ports.json".to_string(), ports.to_vec())].into();

        // Straight from the .c4p bytes.
        assert_eq!(read_extras(&std::fs::read(&c4p).unwrap()), want);

        // Opened into a backup folder: the extras are on disk, the project and driver untouched, verify passes.
        let folder = import(dir.path(), &c4p, none).unwrap();
        assert!(verify(&folder).is_empty(), "{:?}", verify(&folder));
        assert!(refuse(&folder).is_none(), "{:#}", summary(&folder));
        assert_eq!(std::fs::read(folder.join("project.xml")).unwrap(), PLAN.as_bytes());
        assert!(folder.join("drivers/lamp.c4i").is_file());
        assert_eq!(folder_extras(&folder), want);
        assert!(!folder.join("composer-extras/escape.json").exists() && !dir.path().join("escape.json").exists());

        // Back out as a .c4p for Composer, then in again: the extras survive the writer and the reader both.
        let out = dir.path().join("Plan-out.c4p");
        pack_out(&folder, &out).unwrap();
        assert_eq!(read_extras(&std::fs::read(&out).unwrap()), want, "extras survive pack_out");
        let again = import(dir.path(), &out, none).unwrap();
        assert_eq!(folder_extras(&again), want);
        assert_eq!(std::fs::read(again.join("project.xml")).unwrap(), PLAN.as_bytes());
        assert!(refuse(&again).is_none());
    }

    #[test]
    fn a_backup_without_extras_carries_none_and_is_unchanged() {
        let none = |_: &str| None;
        let dir = tempfile::tempdir().unwrap();
        let c4p = dir.path().join("Plain.c4p");
        std::fs::write(&c4p, zipped(&[("project.xml", PLAN.as_bytes()), ("drivers/lamp.c4i", b"<devicedata/>")])).unwrap();
        assert!(read_extras(&std::fs::read(&c4p).unwrap()).is_empty());
        let folder = import(dir.path(), &c4p, none).unwrap();
        assert!(folder_extras(&folder).is_empty());
        assert!(!folder.join("composer-extras").exists());
        let out = dir.path().join("Plain-out.c4p");
        pack_out(&folder, &out).unwrap();
        let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let names: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).collect();
        assert!(!names.iter().any(|n| n.contains("composer-extras")), "{names:?}");
    }

    /// The virtual Director's drivers go in, are listed and read, and come off its own disk folders.
    #[test]
    fn drivers_on_a_virtual_director_go_in_read_and_come_off_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let etc = tmp.path();
        let c4i = b"<devicedata><name>Lamp</name></devicedata>".to_vec();
        let c4z = b"PK\x03\x04 pretend zip".to_vec();
        // Written into the right subfolder by extension.
        disk_write(etc, "lamp.c4i", &c4i).unwrap();
        disk_write(etc, "light_v2.c4z", &c4z).unwrap();
        assert!(etc.join("c4i/lamp.c4i").is_file() && etc.join("c4z/light_v2.c4z").is_file());
        // A .c4z that is not a zip, and an unsafe name, are refused.
        assert!(disk_write(etc, "bad.c4z", b"not a zip").is_err());
        assert!(disk_write(etc, "../evil.c4i", &c4i).is_err());
        // Listed from disk, each with a checksum.
        let list = disk_list(etc);
        assert_eq!(list.len(), 2);
        let find = |n: &str| list.iter().find(|d| d.filename == n).unwrap().clone();
        assert!(md5_of(&find("lamp.c4i")).is_some() && md5_of(&find("light_v2.c4z")).is_some());
        // Read back the same bytes; the checksum from the listing verifies.
        assert_eq!(read_local_driver(etc, "lamp.c4i", Some(&find("lamp.c4i"))).unwrap(), c4i);
        assert_eq!(read_local_driver(etc, "light_v2.c4z", Some(&find("light_v2.c4z"))).unwrap(), c4z);
        // Removing a .c4z takes the file and the folder the Director unpacked it into.
        std::fs::create_dir_all(etc.join("c4z/light_v2")).unwrap();
        disk_remove(etc, "light_v2.c4z").unwrap();
        assert!(!etc.join("c4z/light_v2.c4z").exists() && !etc.join("c4z/light_v2").exists());
        // A file already gone is no error.
        disk_remove(etc, "light_v2.c4z").unwrap();
    }
}
