//! Field use: problem reports, crash capture, the private GitHub repository, the public page, notices, updates.
//!
//! * `scrub.rs`: takes everything about a customer out. Read this one first.
//! * `report.rs`: a report on disk, and how it is put together for sending.
//! * `crash.rs`: panics, a frozen window, a program that is gone.
//! * `github.rs`: sign-in with a short code, issues, files, releases, the keychain.
//! * `update.rs`: versions next to each other, going back. `../../package/launcher` starts them.
//! * `service.rs`: puts them together; the ops and the worker in the background.
//! * `page.rs`: the screen.
//!
//! From other screens: `cx.publish(Msg::Show("field"))` and then
//! `Msg::Other { to: "field", what: "report" | "reports" | "updates" | "github", data }`.
//! With `what: "report"`, `data` may be a text to start the note with.
pub mod crash;
pub mod disk;
pub mod github;
mod page;
pub mod report;
pub mod scrub;
pub mod service;
pub mod update;

use area::{Module, op_set};
use service as field_ops;

pub fn module() -> Module {
    // Only the real program: a test that builds the module must leave this computer alone.
    let program = std::env::current_exe().ok().and_then(|p| Some(p.file_stem()?.to_string_lossy().into_owned())).is_some_and(|n| n == "composer" || n == "composer-app" || n == "Composer");
    let running = if program { start() } else { None };
    Module::new().area(page::Page::new(running, service::service().clone())).ops(op_set!(field_ops))
}

/// The same screen on a service of the caller, for tests.
pub fn module_on(s: std::sync::Arc<service::Service>) -> Module { Module::new().area(page::Page::new(None, s)) }

/// Asked by the window in every frame: tells of what is new, each thing once, and gives the command to run when the
/// person presses a link in such a message. Quiet in tests, which have no running service.
pub fn notice(ctx: &egui::Context) -> Option<&'static str> {
    static TOLD: std::sync::Mutex<Told> = std::sync::Mutex::new(Told { changes: 0, version: String::new(), important: vec![] });
    if !STARTED.load(std::sync::atomic::Ordering::Relaxed) { return None }
    let s = service::service();
    s.attach(ctx);
    tell(ctx, s, &mut TOLD.lock().unwrap_or_else(|e| e.into_inner()))
}
static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// What was said since the start: the number of changes that were seen, the version that is ready, and the important
/// notices, which are only done with once somebody answered.
#[derive(Default)]
pub struct Told { pub changes: u64, pub version: String, pub important: Vec<service::News> }
/// Until it is pressed or closed: a day is as good as that.
const DAY: f64 = 86_400.0;
pub fn tell(ctx: &egui::Context, s: &service::Service, told: &mut Told) -> Option<&'static str> {
    use kit::toast;
    use service::News;
    let c = s.changes.load(std::sync::atomic::Ordering::Relaxed);
    if c != told.changes {
        told.changes = c;
        if let Some(v) = s.ready().filter(|v| *v != told.version) {
            // What was said of an older one, or of this one before it was loaded, is done with.
            for old in ["field.update_now", "field.restart"] { toast::close(ctx, old) }
            toast::ok_with(ctx, format!("Composer {v} is ready"), "Restart to Update", "field.restart");
            toast::stay(ctx, DAY);
            told.version = v;
        }
        let shown = |t: &Told| t.important.iter().filter_map(|n| if let News::Notice(n) = n { Some(n.number) } else { None }).collect::<Vec<_>>();
        while let Some(x) = s.news(&shown(told)) {
            match &x {
                News::Notice(n) if n.important => { toast::warn(ctx, n.title.clone()); toast::and(ctx, "Read More", "field.notices"); toast::and(ctx, "Got It", "field.heard"); toast::stay(ctx, DAY); told.important.push(x); continue }
                News::Notice(n) => { toast::info(ctx, n.title.clone()); toast::and(ctx, "Read More", "field.notices"); toast::stay(ctx, 30.0) }
                News::Crash(_) => { toast::info(ctx, "Composer stopped with an error. Do you want to report it?"); toast::and(ctx, "See Report", "field.reports"); toast::stay(ctx, 30.0) }
                News::Failed(v) => { toast::warn(ctx, format!("Composer {v} did not start, so version {} is used again.", crate::report::version())); toast::and(ctx, "What Happened", "field.updates"); toast::stay(ctx, 60.0) }
                News::Version(v) => { toast::close(ctx, "field.update_now"); toast::info(ctx, format!("Composer {v} is out")); toast::and(ctx, "Update", "field.update_now"); toast::and(ctx, "What Is New", "field.updates"); toast::stay(ctx, DAY) }
            }
            s.heard(&x);
        }
    }
    let heard = toast::pressed(ctx, "field.heard");
    let read = toast::pressed(ctx, "field.notices");
    if heard || read { for n in told.important.drain(..) { s.heard(&n) } }
    if read { return Some("field.notices") }
    ["field.restart", "field.update_now", "field.updates", "field.reports"].into_iter().find(|id| toast::pressed(ctx, id))
}

/// Crash capture, the look back at the last run, and the worker. Called once by [`module`].
fn start() -> Option<crash::Running> {
    let s = service::service().clone();
    s.open_to_all(service::PUBLIC);
    STARTED.store(true, std::sync::atomic::Ordering::Relaxed);
    crash::hook(s.clone());
    let state = disk::state_dir();
    let running = crash::Running::begin(&state).ok();
    let _ = std::thread::Builder::new().name("field".into()).spawn(move || {
        crash::look_back(&s, &state, &state);
        s.work()
    });
    // A new version that has run for half a minute is good.
    let _ = std::thread::Builder::new().name("confirm".into()).spawn(|| { std::thread::sleep(std::time::Duration::from_secs(30)); service::service().versions.confirm(report::version()) });
    running
}
