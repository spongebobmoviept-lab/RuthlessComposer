//! Choosing a file, a folder, or a place to save. Every page asks the same way:
//!
//! ```ignore
//! self.files = Some(Files::open("Open a proposal", "Open", Todo::Read).kind("Proposals", &["pdf", "docx", "xlsx", "txt"]));
//! if let Some((todo, paths)) = Files::show(&mut self.files, ui.ctx()) { .. }
//! ```
//!
//! The program shows the window of the system for it: it says so once with [`system`] and serves [`asked`] in every
//! frame. Without that, in tests, recordings and pictures, the question is answered in a window of our own, which can
//! be clicked and typed into like everything else.
use crate::controls::{self, Tone};
use crate::{Ask, Column, Icon, Table, dialog, pane, states, tree};
use egui::{Context, Key, Sense, Ui, vec2};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What { File, Files, Folder, Save }

/// What the window has to ask for.
#[derive(Clone, Debug)]
pub struct Question {
    pub title: String,
    pub yes: String,
    pub what: What,
    /// The name to begin with, when saving.
    pub name: String,
    /// "Proposals", and how such files end. Empty: everything.
    pub kinds: Vec<(String, Vec<String>)>,
    pub folder: Option<PathBuf>,
    /// What happens next, in one line. Only our own window has a place for it.
    pub help: String,
}
impl Question {
    fn fits(&self, name: &str) -> bool { let end = ending(name); self.kinds.is_empty() || self.kinds.iter().any(|k| k.1.iter().any(|e| *e == end || e == "*")) }
    /// A name typed without its ending gets it.
    fn whole(&self, p: PathBuf) -> PathBuf {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match self.kinds.first().and_then(|k| k.1.first()) { Some(e) if self.what == What::Save && e != "*" && !self.fits(&name) => p.with_file_name(format!("{name}.{e}")), _ => p }
    }
}
fn ending(name: &str) -> String { name.rsplit_once('.').map_or(String::new(), |x| x.1.to_lowercase()) }

/// A question for the window of the system.
/// Dropped without an answer: this system has no such window, and our own one asks.
pub struct Asked { pub q: Question, answer: Sender<Option<Vec<PathBuf>>>, waits: Weak<()> }
impl Asked {
    pub fn answer(self, paths: Option<Vec<PathBuf>>) { let _ = self.answer.send(paths); }
    /// Nobody waits for the answer any more: cancelled here, or the page is gone.
    pub fn over(&self) -> bool { self.waits.strong_count() == 0 }
}

static SYSTEM: AtomicBool = AtomicBool::new(false);
static WAITING: Mutex<Vec<Asked>> = Mutex::new(Vec::new());
static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The program serves [`asked`] in every frame.
pub fn system(on: bool) { SYSTEM.store(on, Relaxed) }
pub fn asked() -> Vec<Asked> { std::mem::take(&mut *WAITING.lock().unwrap_or_else(PoisonError::into_inner)) }
/// The folder that was used last. The program keeps it from one day to the next.
pub fn last() -> Option<PathBuf> { LAST.lock().unwrap_or_else(PoisonError::into_inner).clone() }
pub fn begin_in(folder: PathBuf) { *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some(folder) }

/// Keep `Option<Files<T>>` in your area; `T` says what it is about.
pub struct Files<T> { q: Question, about: T, state: State }
enum State { New, System(Receiver<Option<Vec<PathBuf>>>, Instant, /** As long as somebody waits. */ #[allow(dead_code)] Arc<()>), Own(Box<Browser>) }

impl<T> Files<T> {
    fn new(title: &str, yes: &str, what: What, about: T) -> Self { Files { q: Question { title: title.into(), yes: yes.into(), what, name: String::new(), kinds: vec![], folder: None, help: String::new() }, about, state: State::New } }
    pub fn open(title: &str, yes: &str, about: T) -> Self { Self::new(title, yes, What::File, about) }
    pub fn many(title: &str, yes: &str, about: T) -> Self { Self::new(title, yes, What::Files, about) }
    pub fn folder(title: &str, yes: &str, about: T) -> Self { Self::new(title, yes, What::Folder, about) }
    /// `name`: what the file is called unless somebody changes it. An existing file is only given back when the person
    /// said that it may be replaced.
    pub fn save(title: &str, name: &str, about: T) -> Self { let mut f = Self::new(title, "Save", What::Save, about); f.q.name = safe(name); f }
    /// Only files with these endings, unless the person wants to see all.
    pub fn kind(mut self, name: &str, ends: &[&str]) -> Self { self.q.kinds.push((name.into(), ends.iter().map(|e| e.trim_start_matches('.').to_lowercase()).collect())); self }
    /// One line in our own window: what happens with the file.
    pub fn help(mut self, text: &str) -> Self { self.q.help = text.into(); self }
    pub fn at(mut self, folder: impl Into<PathBuf>) -> Self { let f = folder.into(); if f.is_dir() { self.q.folder = Some(f) } self }

    /// Draws the question. `Some` once, when something was chosen.
    pub fn show(slot: &mut Option<Self>, ctx: &Context) -> Option<(T, Vec<PathBuf>)> {
        let f = slot.as_mut()?;
        if matches!(f.state, State::New) {
            if f.q.folder.is_none() { f.q.folder = last().filter(|p| p.is_dir()).or_else(|| places().into_iter().rev().map(|p| p.1).find(|p| p.ends_with("Downloads"))).or_else(home) }
            f.state = if SYSTEM.load(Relaxed) {
                let (answer, wait) = channel();
                let here = Arc::new(());
                WAITING.lock().unwrap_or_else(PoisonError::into_inner).push(Asked { q: f.q.clone(), answer, waits: Arc::downgrade(&here) });
                ctx.request_repaint();
                State::System(wait, Instant::now(), here)
            } else { State::Own(Box::new(Browser::new(&f.q, ctx))) };
        }
        let got = match &mut f.state {
            State::New => None,
            State::System(wait, since, _) => match wait.try_recv() {
                // Nobody says no that fast: this system has no such window.
                Ok(None) if since.elapsed() < Duration::from_millis(400) => { f.state = State::Own(Box::new(Browser::new(&f.q, ctx))); ctx.request_repaint(); None }
                Ok(v) => Some(v),
                Err(TryRecvError::Disconnected) => { f.state = State::Own(Box::new(Browser::new(&f.q, ctx))); ctx.request_repaint(); None }
                Err(TryRecvError::Empty) => {
                    let mut no = false;
                    let open = dialog::show(ctx, &f.q.title, 360.0, |ui| { controls::hint(ui, "Choose it in the window that opened. It may be behind this one."); }, |ui| no = controls::button(ui, Icon::None, "Cancel").clicked());
                    // The window of the system tells by itself when it is done; this is only for one that does not.
                    ctx.request_repaint_after(Duration::from_millis(500));
                    (no || !open).then_some(None)
                }
            },
            State::Own(b) => b.show(&f.q, ctx),
        }?;
        let f = slot.take()?;
        let paths: Vec<PathBuf> = got?.into_iter().map(|p| f.q.whole(p)).collect();
        if paths.is_empty() { return None }
        if let Some(dir) = if f.q.what == What::Folder { Some(paths[0].clone()) } else { paths[0].parent().map(Path::to_path_buf) } { begin_in(dir) }
        Some((f.about, paths))
    }
}

/// A name every system takes.
fn safe(name: &str) -> String { let s: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect(); s.trim().trim_end_matches('.').to_string() }
fn home() -> Option<PathBuf> { ["HOME", "USERPROFILE"].iter().filter_map(std::env::var_os).map(PathBuf::from).find(|p| p.is_dir()) }

/// Where people keep their files, and the drives.
pub fn places() -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = vec![];
    if let Some(h) = home() {
        // On Linux these folders have names in the person's language.
        let named = std::fs::read_to_string(h.join(".config/user-dirs.dirs")).unwrap_or_default();
        v.push(("Home".into(), h.clone()));
        for k in ["Desktop", "Documents", "Downloads"] {
            let key = format!("XDG_{}_DIR=", if k == "Downloads" { "DOWNLOAD".to_string() } else { k.to_uppercase() });
            let p = named.lines().find_map(|l| l.trim().strip_prefix(&key)).map(|p| h.join(p.trim_matches('"').trim_start_matches("$HOME/"))).unwrap_or_else(|| h.join(k));
            if p.is_dir() && p != h { v.push((p.file_name().map_or(k.into(), |n| n.to_string_lossy().into_owned()), p)) }
        }
    }
    let user = std::env::var("USER").unwrap_or_default();
    for dir in [format!("/media/{user}"), "/mnt".into(), "/Volumes".into()] {
        let Ok(d) = std::fs::read_dir(dir) else { continue };
        v.extend(d.flatten().take(12).filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())));
    }
    if cfg!(windows) { v.extend((b'C'..=b'Z').map(|c| format!("{}:\\", c as char)).filter(|p| Path::new(p).is_dir()).map(|p| (p.clone(), PathBuf::from(p)))) }
    v
}
/// "~/Downloads" as people type it.
pub fn typed(path: &str) -> PathBuf {
    let p = path.trim().trim_matches('"');
    match (p.strip_prefix('~'), home()) { (Some(rest), Some(h)) => h.join(rest.trim_start_matches(['/', '\\'])), _ => PathBuf::from(p) }
}

// ---------------------------------------------------------------- our own window

struct Row { name: String, path: PathBuf, folder: bool, size: u64, changed: u64 }
enum List { Reading(Receiver<Result<Vec<Row>, String>>), Here(Vec<Row>), Failed(String) }
struct Browser { at: PathBuf, path: String, name: String, all: bool, list: List, table: Table, places: Vec<(String, PathBuf)>, replace: Option<Ask<PathBuf>>, fresh: bool, was: Option<PathBuf> }

/// Away from the window: a folder on a sleeping network drive can take its time.
fn read(at: &Path, ctx: &Context) -> List {
    let (tx, rx) = channel();
    let (at, ctx) = (at.to_path_buf(), ctx.clone());
    std::thread::spawn(move || {
        let r = std::fs::read_dir(&at).map_err(|e| e.to_string()).map(|d| {
            let mut v: Vec<Row> = d.flatten().filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') || name.starts_with('$') { return None }
                // Follows links, like people do.
                let m = std::fs::metadata(e.path()).ok()?;
                let changed = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                Some(Row { name, path: e.path(), folder: m.is_dir(), size: m.len(), changed })
            }).collect();
            v.sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| crate::table::natural(&a.name, &b.name)));
            v
        });
        let _ = tx.send(r);
        ctx.request_repaint();
    });
    List::Reading(rx)
}

impl Browser {
    fn new(q: &Question, ctx: &Context) -> Browser {
        let at = q.folder.clone().or_else(home).unwrap_or_else(|| PathBuf::from("/"));
        Browser { path: at.to_string_lossy().into_owned(), name: q.name.clone(), all: false, list: read(&at, ctx), table: Table::default(), places: places(), replace: None, fresh: true, was: None, at }
    }
    fn go(&mut self, to: PathBuf, ctx: &Context) {
        self.was = to.parent().filter(|p| *p != self.at).and(None).or_else(|| (self.at.parent() == Some(&*to)).then(|| self.at.clone()));
        (self.path, self.list, self.table) = (to.to_string_lossy().into_owned(), read(&to, ctx), Table::default());
        self.at = to;
    }
    /// `Some(None)`: cancelled.
    fn show(&mut self, q: &Question, ctx: &Context) -> Option<Option<Vec<PathBuf>>> {
        const COLS: &[Column] = &[Column::new("name", "Name", 260.0).grow(), Column::new("size", "Size", 80.0).right(), Column::new("changed", "Changed", 132.0)];
        if let Some((p, _)) = Ask::show(&mut self.replace, ctx) { return Some(Some(vec![p])) }
        if let List::Reading(r) = &self.list {
            match r.try_recv() { Ok(Ok(v)) => { self.list = List::Here(v); if let Some(p) = self.was.take() { self.table.select(tree::key(&p)) } } Ok(Err(e)) => self.list = List::Failed(e), Err(TryRecvError::Disconnected) => self.list = List::Failed("It could not be read.".into()), Err(TryRecvError::Empty) => {} }
        }
        let none = vec![];
        let list = if let List::Here(v) = &self.list { v } else { &none };
        let rows: Vec<&Row> = list.iter().filter(|r| r.folder || (q.what != What::Folder && (self.all || q.fits(&r.name)))).collect();
        let hidden = list.len() - rows.len();
        let picked: Vec<&Row> = rows.iter().filter(|r| self.table.selected.contains(&tree::key(&r.path))).copied().collect();
        let files = picked.iter().filter(|r| !r.folder).count();
        let save = q.what == What::Save;
        let ready = match q.what { What::Folder => matches!(self.list, List::Here(_)), What::Save => !safe(&self.name).is_empty() && matches!(self.list, List::Here(_)), _ => files > 0 && files == picked.len() };
        let (mut go, mut yes, mut no, mut twice, mut direct, mut name) = (None, false, false, false, None, None);
        let one = picked.first().filter(|_| picked.len() == 1);
        let open = dialog::show(ctx, &q.title, 720.0, |ui| {
            ui.horizontal(|ui| {
                let up = self.at.parent().map(Path::to_path_buf);
                if controls::button_with(ui, Icon::Up, "Up", Tone::Normal, up.is_some(), "This is the top").clicked() { go = up }
                let r = controls::named(controls::field(ui, &mut self.path, "Folder or file", 0.0), "Folder or file");
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { let p = typed(&self.path); if p.is_dir() || q.what == What::Folder { go = Some(p) } else { direct = Some(p) } }
            });
            ui.add_space(2.0);
            let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 320.0), Sense::hover());
            let [left, main] = [egui::Rect::from_min_max(area.min, egui::pos2(area.left() + 142.0, area.bottom())), egui::Rect::from_min_max(egui::pos2(area.left() + 150.0, area.top()), area.max)];
            pane(ui, left, |ui| egui::ScrollArea::vertical().id_salt("places").show(ui, |ui| for (n, p) in &self.places { if place(ui, n, *p == self.at) { go = Some(p.clone()) } }));
            pane(ui, main, |ui| match &self.list {
                List::Reading(_) => states::loading(ui, "Opening the folder..."),
                List::Failed(e) => { if states::error(ui, "This folder cannot be opened", e) { go = home() } }
                List::Here(_) => {
                    // A folder picker lists only folders, so one full of drivers would otherwise read as empty.
                    let empty = match q.what {
                        What::Folder => {
                            let drivers = list.iter().filter(|r| !r.folder && ending(&r.name) == "c4z").count();
                            if drivers > 0 { format!("No folders inside, but this folder holds {drivers} driver{}. Use this folder with the button below.", if drivers == 1 { "" } else { "s" }) }
                            else { "No folders inside. Use this folder, or go up and open another.".to_string() }
                        }
                        _ => if hidden > 0 { "No file of this kind here".to_string() } else { "This folder is empty".to_string() },
                    };
                    let mut v = self.table.view(COLS, rows.len(), |i| tree::key(&rows[i].path)).icon(|i| (if rows[i].folder { Icon::Folder } else { Icon::File }, None))
                        .text(|i, c| match c { 0 => rows[i].name.as_str().into(), 1 if rows[i].folder => "".into(), 1 => crate::say::size(rows[i].size).into(), _ => if rows[i].changed == 0 { "".into() } else { crate::when::secs(rows[i].changed as i64).ago().into() } })
                        .number(|i, c| match c { 1 if !rows[i].folder => i64::try_from(rows[i].size).ok(), 2 if rows[i].changed > 0 => Some(rows[i].changed as i64), _ => None })
                        .empty(&empty);
                    if q.what != What::Files { v = v.single() }
                    let out = v.show(ui);
                    if out.changed && save && let Some(r) = rows.iter().find(|r| !r.folder && self.table.one() == Some(tree::key(&r.path))) { name = Some(r.name.clone()) }
                    if let Some(id) = out.activated && let Some(r) = rows.iter().find(|r| tree::key(&r.path) == id) { if r.folder { go = Some(r.path.clone()) } else { twice = true } }
                }
            });
            if save {
                ui.add_space(4.0);
                controls::row(ui, "Name", |ui| {
                    let r = controls::named(controls::field(ui, &mut self.name, "Name of the file", 0.0), "Name of the file");
                    if self.fresh { mark(&r, self.name.rsplit_once('.').map_or(&*self.name, |x| x.0).chars().count()) }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { twice = true }
                });
            }
            if !q.help.is_empty() { controls::hint(ui, &q.help); }
            ui.horizontal(|ui| match q.what {
                What::Folder => { controls::hint(ui, "Open a folder with a double click. The open folder is used, or the one you select."); }
                _ if !q.kinds.is_empty() => {
                    controls::hint(ui, &format!("{} ({})", q.kinds.iter().map(|k| k.0.as_str()).collect::<Vec<_>>().join(", "), q.kinds.iter().flat_map(|k| &k.1).map(|e| format!(".{e}")).collect::<Vec<_>>().join(" ")));
                    controls::switch(ui, &mut self.all, "Show all files");
                }
                _ => { controls::hint(ui, "Open a folder with a double click."); }
            });
        }, |ui| {
            let why = if save { "Give it a name" } else if q.what == What::Files { "Select files first" } else { "Select a file first" };
            yes = controls::button_with(ui, Icon::None, &q.yes, Tone::Primary, ready, why).clicked();
            no = controls::button(ui, Icon::None, "Cancel").clicked();
        });
        self.fresh = false;
        let picks: Vec<PathBuf> = picked.iter().map(|r| r.path.clone()).collect();
        let folder = one.filter(|r| r.folder).map(|r| r.path.clone());
        if let Some(n) = name { self.name = n }
        if let Some(to) = go { self.go(to, ctx); return None }
        if let Some(p) = direct {
            if save { return self.keep(p, q) }
            if p.is_file() { return Some(Some(vec![p])) }
            self.list = List::Failed(format!("There is no {}", p.display()));
            return None;
        }
        // A whole path typed as the name, as people do on Windows.
        if (yes || twice) && ready && save && self.name.contains(['/', '\\']) {
            let p = typed(&self.name);
            if p.is_dir() { self.name = q.name.clone(); self.go(p, ctx); return None }
            if p.is_absolute() && p.parent().is_some_and(Path::is_dir) { return self.keep(p, q) }
            // Never somewhere else than where it was typed.
            self.list = List::Failed(format!("There is no folder {}", p.parent().unwrap_or(&p).display()));
            return None;
        }
        if (yes || twice) && ready {
            return match q.what { What::Folder => Some(Some(vec![folder.unwrap_or_else(|| self.at.clone())])), What::Save => self.keep(self.at.join(safe(&self.name)), q), _ => Some(Some(picks)) };
        }
        if no || !open { return Some(None) }
        None
    }
    /// A file that is there already is only replaced after a yes.
    fn keep(&mut self, p: PathBuf, q: &Question) -> Option<Option<Vec<PathBuf>>> {
        let p = q.whole(p);
        if !p.exists() { return Some(Some(vec![p])) }
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.replace = Some(Ask::danger("Replace the file?", format!("There is already a file {name} in this folder. What is in it now would be gone."), "Replace", p));
        None
    }
}

/// The cursor goes into the field, and the name is marked without its ending: typing gives a new name.
fn mark(r: &egui::Response, chars: usize) {
    use egui::text::{CCursor, CCursorRange};
    r.request_focus();
    let mut st = egui::text_edit::TextEditState::load(&r.ctx, r.id).unwrap_or_default();
    st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(chars))));
    st.store(&r.ctx, r.id);
}
fn place(ui: &mut Ui, name: &str, here: bool) -> bool {
    let (c, z) = (crate::colors(), crate::sizes());
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), z.row), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, here, name));
    if here || resp.hovered() { ui.painter().rect_filled(r, 0.0, if here { c.accent_soft } else { c.hover }); }
    Icon::Folder.paint(ui.painter(), egui::pos2(r.left() + 16.0, r.center().y), z.icon, if here { c.accent_hover } else { c.muted });
    ui.painter().with_clip_rect(r).text(egui::pos2(r.left() + 32.0, r.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(z.font), if here { c.strong } else { c.text });
    resp.clicked()
}

/// Whether the window stands on a desktop with Wayland. The same question as the window library asks when it opens the window.
pub fn wayland() -> bool {
    let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    cfg!(target_os = "linux") && (set("WAYLAND_DISPLAY") || set("WAYLAND_SOCKET"))
}
/// Whether a file from another program can be dropped on the window. Under Wayland the window library has nothing for it yet, and
/// a page must not promise it.
pub fn drops() -> bool { !wayland() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_endings() {
        assert_eq!(safe("Maple Lane: \"best\" house."), "Maple Lane- -best- house");
        let q = Question { title: String::new(), yes: String::new(), what: What::Save, name: String::new(), kinds: vec![("Projects".into(), vec!["c4p".into()])], folder: None, help: String::new() };
        assert_eq!(q.whole("/a/House 2.0".into()), PathBuf::from("/a/House 2.0.c4p"));
        assert_eq!(q.whole("/a/House.C4P".into()), PathBuf::from("/a/House.C4P"));
    }
}
