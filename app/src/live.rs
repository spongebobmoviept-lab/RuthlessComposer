//! The live window, for whoever builds this program: when a newer one is ready, the window becomes it by itself, on
//! the same page, item and place. `COMPOSER_LIVE` names the file to watch (`tools/live.sh` sets it). Without it, nothing here runs.
use crate::App;
use area::Msg;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub struct Live { file: PathBuf, mine: Option<SystemTime>, looked: Instant, said: String, typed: bool }

fn made(f: &Path) -> Option<SystemTime> { std::fs::metadata(f).ok()?.modified().ok() }
/// One line about what is new, for the person who watches.
fn news(f: &Path) -> String { std::fs::read_to_string(f.with_file_name("news.txt")).unwrap_or_default().trim().to_string() }

impl Live {
    pub fn from_env() -> Option<Live> {
        let file = PathBuf::from(std::env::var_os("COMPOSER_LIVE")?);
        Some(Live { mine: made(&file), said: std::env::var("COMPOSER_LIVE_SAID").unwrap_or_default(), file, looked: Instant::now(), typed: false })
    }

    /// Called in every frame. Goes to the newer program when there is one and nobody is in the middle of something.
    pub fn look(&mut self, app: &mut App, ctx: &egui::Context) {
        ctx.request_repaint_after(Duration::from_millis(700));
        // Some pages open with the cursor in their search field. That alone is nobody typing.
        self.typed = ctx.text_edit_focused() && (self.typed || ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Key { pressed: true, .. }))));
        let text = news(&self.file);
        if text != self.said && made(&self.file) == self.mine { if !text.is_empty() { kit::toast::ok(ctx, format!("New: {text}")) } self.said = text; }
        if self.looked.elapsed() < Duration::from_millis(500) { return }
        self.looked = Instant::now();
        let new = made(&self.file);
        if new.is_none() || new == self.mine { return }
        let busy = self.typed || ctx.memory(|m| m.top_modal_layer().is_some()) || egui::Popup::is_any_open(ctx) || app.ops.running() > 0 || !area::c4_ctx::work::now().is_empty()
            || ctx.input(|i| i.pointer.any_down() || i.pointer.time_since_last_click() < 2.0 || i.pointer.time_since_last_movement() < 1.0);
        if busy { return }
        let mut args: Vec<String> = vec!["--area".into(), app.area_key().into()];
        app.save(None);
        // Without the size chosen for the text: the new window does not know that yet when it opens.
        let zoom = ctx.zoom_factor();
        let v = ctx.input(|i| i.viewport().clone());
        // A Mac says it only about the beginning: there it was asked when it was kept.
        let full = if cfg!(target_os = "macos") { app.window.is_some() && app.saved.window.is_some_and(|s| s.max) } else { v.maximized == Some(true) };
        if full { args.push("--max".into()) }
        // One that fills the screen gets back to the size it had before.
        let size = app.saved.window.filter(|_| app.window.is_some()).map(|s| s.size).or(v.inner_rect.map(|r| ((r.width() * zoom).round(), (r.height() * zoom).round())));
        if let Some((w, h)) = size { args.extend(["--size".into(), format!("{w}x{h}")]) }
        if let Some(r) = v.outer_rect { args.extend(["--at".into(), format!("{},{}", (r.left() * zoom).round(), (r.top() * zoom).round())]) }
        if let Some(id) = app.shared.items.first() { args.extend(["--item".into(), id.to_string()]) }
        let mut c = std::process::Command::new(&self.file);
        c.args(args).env("COMPOSER_LIVE_SAID", &self.said);
        #[cfg(unix)]
        let e = std::os::unix::process::CommandExt::exec(&mut c); // comes back only when it did not work
        #[cfg(not(unix))]
        let e = match c.spawn() { Ok(_) => std::process::exit(0), Err(e) => e };
        self.mine = new;
        kit::toast::error(ctx, format!("The new version does not start: {e}"));
    }
}

/// Back to the item that was open.
pub fn open_again(app: &mut App, id: i64) { let area = app.area_key(); app.publish(Msg::OpenItem { area, id }) }
