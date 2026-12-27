//! Notices when something stops: a panic, a window that no longer answers, a program that is gone.
//! Everything is on disk before anything is sent.
use crate::report::{Kind, Report, from_file, now, version};
use crate::service::{Service, service};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Once, OnceLock, mpsc};
use std::time::Duration;

/// A file that is locked for as long as this program lives. The system lets go of it whatever
/// happens, so a file that can be locked belongs to a program that ended without closing.
pub struct Running { path: PathBuf, _file: std::fs::File }
#[derive(serde::Serialize, serde::Deserialize)]
struct Mark { started: u64, version: String, boot: String }
/// Another text after every start of the computer. Empty where there is none.
#[cfg(target_os = "linux")]
fn boot() -> String { std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().to_string() }
#[cfg(target_os = "macos")]
fn boot() -> String { std::process::Command::new("/usr/sbin/sysctl").args(["-n", "kern.bootsessionuuid"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default() }
/// When Windows was shut down last. The time of its start is not enough: "fast startup" keeps the old one running.
#[cfg(windows)]
fn boot() -> String {
    #[link(name = "advapi32")]
    unsafe extern "system" { fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> i32; }
    const HKEY_LOCAL_MACHINE: isize = 0x8000_0002_u32 as i32 as isize;
    const RRF_RT_REG_BINARY: u32 = 8;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (sub, value, mut data, mut size) = (wide("SYSTEM\\CurrentControlSet\\Control\\Windows"), wide("ShutdownTime"), [0u8; 8], 8u32);
    // SAFETY: both names end with a zero, and `size` is the length of `data`.
    let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, sub.as_ptr(), value.as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), data.as_mut_ptr(), &mut size) };
    if r == 0 && size == 8 { format!("{:x}", u64::from_le_bytes(data)) } else { String::new() }
}
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn boot() -> String { String::new() }

/// The files of this program, for an end at which nothing is dropped.
static MARKS: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
/// This program ends now, and that is all right: it does not count as gone.
pub fn closed() { for p in MARKS.lock().unwrap_or_else(|e| e.into_inner()).drain(..) { let _ = std::fs::remove_file(p); } }

impl Running {
    pub fn begin(state: &std::path::Path) -> std::io::Result<Running> {
        use std::io::Write;
        std::fs::create_dir_all(state)?;
        let path = state.join(format!("running-{}-{}", std::process::id(), now()));
        let mut f = std::fs::OpenOptions::new().create_new(true).read(true).write(true).open(&path)?;
        f.lock()?;
        f.write_all(&serde_json::to_vec(&Mark { started: now(), version: version().into(), boot: boot() })?)?;
        f.sync_all()?;
        MARKS.lock().unwrap_or_else(|e| e.into_inner()).push(path.clone());
        Ok(Running { path, _file: f })
    }
}
/// Dropped when the program closes the usual way. After a kill nothing is dropped and the file stays.
impl Drop for Running { fn drop(&mut self) { let _ = std::fs::remove_file(&self.path); MARKS.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| *p != self.path); } }
/// Programs that are gone without having closed. `log` is the folder of the log file.
pub fn look_back(s: &Service, state: &std::path::Path, log: &std::path::Path) -> usize {
    let mut found = 0;
    for e in std::fs::read_dir(state).into_iter().flatten().flatten() {
        if !e.file_name().to_string_lossy().starts_with("running-") { continue }
        let Ok(mut f) = std::fs::OpenOptions::new().read(true).write(true).open(e.path()) else { continue };
        // Locked: that one is still running.
        if f.try_lock().is_err() { continue }
        // Through the file that holds the lock: Windows lets nobody else read it, this program included.
        let mut text = vec![];
        let mark = std::io::Read::read_to_end(&mut f, &mut text).ok().and_then(|_| serde_json::from_slice::<Mark>(&text).ok());
        drop(f);
        let _ = std::fs::remove_file(e.path());
        let Some(m) = mark else { continue };
        // The computer was switched off with the program open: nobody's fault.
        if !m.boot.is_empty() && m.boot != boot() { continue }
        let mut r = Report::new(Kind::Gone, "", "The program was gone without closing: it was killed, or the system stopped it.", "", "").with_entries(from_file(log, m.started));
        r.app = m.version;
        if s.keep_crash(r).is_ok() { found += 1 }
    }
    found
}

/// The crash writer. The thread that crashed waits a moment for it, but never hangs on it.
type Job = (Report, mpsc::SyncSender<()>);
static WRITER: Mutex<Option<mpsc::Sender<Job>>> = Mutex::new(None);

/// Asked at every panic: `true` when it has a reason outside of this program and nobody has to hear of it. It is in the log anyway.
static EXCUSE: OnceLock<fn() -> bool> = OnceLock::new();
pub fn excuse(why: fn() -> bool) { let _ = EXCUSE.set(why); }

/// Write down every panic from now on.
pub fn hook(s: Arc<Service>) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        *WRITER.lock().unwrap() = Some(tx);
        let _ = std::thread::Builder::new().name("crash-writer".into()).spawn(move || for (r, done) in rx {
            // First without the log: that cannot go wrong. Then with it.
            let bare = r.clone();
            if s.store.put(&bare).is_ok() { let _ = done.try_send(()); }
            let full = std::panic::catch_unwind(|| r.with_log()).unwrap_or(bare);
            let _ = s.store.put(&full);
            let _ = done.try_send(());
            let _ = s.keep_crash(full);
        });
        let old = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |p| {
            // A panic while writing one down is not written down.
            if std::thread::current().name() != Some("crash-writer") && !EXCUSE.get().is_some_and(|f| f()) { write(p) }
            old(p)
        }));
    });
}
fn write(p: &std::panic::PanicHookInfo<'_>) {
    let message = p.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "It stopped without a message.".into());
    let place = p.location().map(|l| format!("{}:{}", short(l.file()), l.line())).unwrap_or_default();
    let trace = std::backtrace::Backtrace::force_capture().to_string();
    let r = Report::new(Kind::Crash, "", &message, &place, &frames(&trace));
    let Ok(w) = WRITER.lock() else { return };
    let (tx, rx) = mpsc::sync_channel(2);
    if let Some(w) = w.as_ref() && w.send((r, tx)).is_ok() {
        let _ = rx.recv_timeout(Duration::from_millis(1500));
        let _ = rx.recv_timeout(Duration::from_millis(700));
    }
}
/// `crates/kit/src/tree.rs`, not where it lay on the computer it was built on.
fn short(file: &str) -> String { let f = file.replace('\\', "/"); f.rsplit_once("/crates/").map(|(_, r)| format!("crates/{r}")).or_else(|| f.split_once("/registry/src/").and_then(|(_, r)| r.split_once('/')).map(|(_, r)| r.to_string())).unwrap_or_else(|| f.rsplit('/').take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/")) }
/// The functions, without the ones that only belong to the crash itself.
fn frames(trace: &str) -> String {
    let mut out: Vec<String> = vec![];
    for l in trace.lines() {
        let t = l.trim();
        if let Some(at) = t.strip_prefix("at ") { if let Some(last) = out.last_mut() { last.push_str(&format!("  ({})", short(at))) } continue }
        out.push(t.to_string());
    }
    let from = out.iter().rposition(|l| l.contains("begin_unwind") || l.contains("rust_begin_unwind") || l.contains("panicking::panic_fmt")).map_or(0, |i| i + 1);
    out.into_iter().skip(from).take(60).collect::<Vec<_>>().join("\n")
}

// ---------------------------------------------------------------- the window

/// When the frame that is being drawn began. 0: none.
static DRAWING: AtomicU64 = AtomicU64::new(0);
/// Longer than this for one frame is a window that does not answer.
pub const FROZEN: u64 = 10_000;
struct Watch;
impl egui::Plugin for Watch {
    fn debug_name(&self) -> &'static str { "field-watch" }
    fn on_begin_pass(&mut self, _: &mut egui::Ui) { DRAWING.store(now(), Relaxed) }
    fn on_end_pass(&mut self, _: &mut egui::Ui) { DRAWING.store(0, Relaxed) }
}
/// Watch this window. Once is enough; more does nothing.
pub fn watch(ctx: &egui::Context) {
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(true, Relaxed) { return }
    ctx.add_plugin(Watch);
    let _ = std::thread::Builder::new().name("watch".into()).spawn(|| {
        let mut told = 0;
        loop {
            std::thread::sleep(Duration::from_secs(5));
            if let Some(r) = frozen(DRAWING.load(Relaxed), now(), &mut told) { let _ = service().keep_crash(r.with_log()); }
        }
    });
}
/// One report per frame that hangs.
pub fn frozen(began: u64, now: u64, told: &mut u64) -> Option<Report> {
    if began == 0 || now.saturating_sub(began) < FROZEN || *told == began { return None }
    *told = began;
    Some(Report::new(Kind::Frozen, "", "The window did not answer for more than 10 seconds.", "", ""))
}
