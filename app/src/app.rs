//! Holds the parts and passes things between them. Drawing the frame is in `frame.rs`.
use crate::saved::Saved;
use area::{Area, Command, Cx, Module, Msg, Ops, Place, Settings, Shared, Shell, Undo, Value, log};
use egui::{Key, Modifiers, Ui};
use kit::theme::{Density, Preset, Theme};
use kit::{Icon, states, toast};
use std::path::PathBuf;
use std::time::Instant;

/// The link "Undo" in the message after a change, and the command it runs.
const UNDO: &str = "app.undo";
/// How often a key was used instead of the mouse, and which keys were told already.
const KEYS: &str = "keys.learned";
/// The folder files were last taken from.
const FOLDER: &str = "files.folder";
/// The name of the open project: every screen shows it, whichever one was opened first.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Top { project: Option<Named> }
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Named { name: String }

pub(crate) struct Slot { pub area: Box<dyn Area>, pub crashed: Option<String> }
/// The navigation at the left: Composer's five views first, in its order, then ours. Fixed, so that a new page never
/// moves the others.
pub(crate) const RAIL: [&[&str]; 2] = [&["system", "connections", "media", "agents", "script"], &["navigator", "drivers", "net", "ovrc", "tools", "plan"]];
/// Pages without a button there: from the Go menu, Edit > Find in Project and Help > Documentation Library.
pub(crate) const MENU_ONLY: [&str; 2] = ["find", "docs"];
/// Commands of pages that need a system which work without one: they lead to a page that does.
const WITHOUT: [&str; 7] = ["tools.c4.sysman", "tools.reach", "tools.ports", "tools.support", "tools.toolbox.reach", "tools.toolbox.ports", "tools.toolbox.zip"];
/// What changes the project, or runs something in the house: grey with the reason on a system that is marked look only,
/// instead of refused after the work was done.
const CHANGES: &[&str] = &[
    "app.undo", "app.redo", "system.rename", "system.paste", "system.move_to", "system.copy_to", "system.apply", "system.replace", "system.add_room", "system.add_floor", "system.add_device", "system.remove", "system.driver", "system.identify",
    "connections.address", "connections.connect", "connections.disconnect", "connections.identify", "agents.add", "agents.new_event", "agents.new_scene", "agents.remove",
    "script.up", "script.down", "script.event", "script.enable", "script.comment", "script.condition", "script.cut", "script.paste", "script.replace", "script.delete", "script.clear", "script.owner", "script.nest", "script.unnest", "script.run", "script.run_lines", "script.run_from", "script.type",
    "actions.add", "actions.macro", "actions.timer", "actions.variable", "media.clear", "media.import_list", "media.new_playlist", "media.delete_playlist", "media.rename_playlist", "media.import_playlists",
    "drivers.auto_update", "navigator.room_off", "tools.clear_project", "shell.refresh_navigators",
];
const LOOK_ONLY: &str = "This system is marked look only. File > Look Only allows changes again";
/// Where a page stands among the others.
fn rank(key: &str) -> usize { RAIL.iter().copied().flatten().chain(&MENU_ONLY).position(|k| *k == key).unwrap_or(usize::MAX) }
/// The key that goes to a page, by its place in the navigation: System Design 1, as in Composer. OvrC came later and has
/// none: Tools keeps the 9 that it had.
pub(crate) fn go_key(page: &str) -> Option<Key> {
    const KEYS: [Key; 9] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
    let at = RAIL.iter().copied().flatten().filter(|k| **k != "ovrc").position(|k| *k == page)?;
    KEYS.get(at).copied()
}
pub struct App {
    pub(crate) slots: Vec<Slot>,
    pub(crate) shell: Option<Box<dyn Shell>>,
    /// A Mac's click with Ctrl is down, see [`crate::mac_keys`].
    right: bool,
    /// The second click of a double-click is down that is kept away: `kit::split::second_click`.
    second: bool,
    /// Index of the page on screen.
    pub(crate) page: usize,
    pub ops: Ops,
    pub shared: Shared,
    pub settings: Settings,
    pub undo: Undo,
    outbox: Vec<Msg>,
    pub theme: Theme,
    pub(crate) narrow: bool,
    gallery: Option<kit::gallery::Gallery>,
    pub(crate) saved: Saved,
    /// How the window stands, for the next start. `None`: this run says nothing about it (steps, a test).
    pub(crate) window: Option<crate::window::Watch>,
    stood: Option<crate::window::Stood>,
    /** The last real page that was open; empty until there was one. */ last: &'static str,
    dir: Option<PathBuf>,
    checked: Instant,
    wants: Option<Vec<&'static str>>,
    pub(crate) times: Vec<(f64, f32)>,
    started: Instant,
    pub(crate) host: String,
    pub(crate) connecting: Option<area::ops::Task<Result<(), String>>>,
    live: Option<crate::live::Live>,
    /// The question before the window closes in the middle of something, and the yes to it.
    leave: Option<kit::Ask<()>>,
    sure: bool,
    /// Commands that wait until the page they are for was drawn with what was opened there, and for how many frames.
    later: Vec<(String, u32)>,
    /// The tree of the open project is still to be collapsed ("Load project tree collapsed on open"), and since how many
    /// frames its page shows it.
    fold: Option<u32>,
    /// The project this was looked at for last.
    folded: String,
    /// How many changes were made when the last message got its "Undo".
    pushed: u64,
    /// A system was open since the last wish to connect: what fails after that is a lost connection.
    pub(crate) was_open: bool,
    /// The pages one came from, the last one at the end, and those one went back from.
    pub(crate) trail: Vec<&'static str>,
    pub(crate) ahead: Vec<&'static str>,
    /// The page of the last frame.
    was: &'static str,
    /// What is told in the status bar about a key, and until when.
    pub(crate) told: Option<(f64, String)>,
    /// The text field with the cursor, and whether something was typed in it since it got the cursor.
    field: Option<(egui::Id, bool)>,
}

impl App {
    /// `dir`: where settings are kept. `None`: nowhere (tests).
    pub fn new(ctx: &egui::Context, modules: Vec<Module>, make_ops: impl FnOnce(Vec<area::OpSet>) -> Ops, dir: Option<PathBuf>) -> App {
        let started = Instant::now();
        let saved = dir.as_deref().map(Saved::load).unwrap_or_default();
        kit::theme::setup(ctx, &saved.theme);
        kit::split::import(saved.panes.clone());
        if let Some(f) = saved.settings.get(FOLDER).and_then(Value::as_str) { kit::files::begin_in(f.into()) }
        let (mut slots, mut sets, mut shell) = (Vec::new(), Vec::new(), None);
        for m in modules { slots.extend(m.areas.into_iter().map(|area| Slot { area, crashed: None })); sets.extend(m.ops); if m.shell.is_some() { shell = m.shell } }
        slots.sort_by_key(|s| s.area.order());
        let mut pages: Vec<area::PageInfo> = slots.iter().filter(|s| s.area.place() == Place::Page).map(|s| area::PageInfo { key: s.area.key(), name: s.area.name().into(), icon: s.area.icon(), alone: s.area.alone() }).collect();
        pages.sort_by_key(|p| rank(p.key));
        let go = pages.iter().filter_map(|p| Some((egui::KeyboardShortcut::new(Modifiers::COMMAND, go_key(p.key)?), p.name.clone()))).collect();
        let ops = make_ops(sets);
        ops.attach(ctx);
        let page = slots.iter().position(|s| s.area.key() == saved.page && s.area.place() == Place::Page).or_else(|| slots.iter().position(|s| s.area.key() == "system")).or_else(|| slots.iter().position(|s| s.area.place() == Place::Page)).unwrap_or(0);
        let was = slots.get(page).map_or("", |s| s.area.key());
        App { slots, shell, right: false, second: false, page, was, trail: vec![], ahead: vec![], told: None, ops, shared: Shared { pages, go, ..Shared::default() }, settings: Settings { all: saved.settings.clone(), changed: false }, undo: Undo::default(), outbox: vec![], theme: saved.theme.clone(), narrow: saved.narrow, gallery: None, stood: saved.window, saved, window: None, last: "", dir, checked: started, wants: None, times: vec![], started, host: String::new(), connecting: None, live: crate::live::Live::from_env(), leave: None, sure: false, was_open: false, later: vec![], fold: None, folded: String::new(), pushed: 0, field: None }
    }
    pub fn gallery(mut self) -> App { let mut g = kit::gallery::Gallery::new(5000); g.theme = self.theme.clone(); self.gallery = Some(g); self }
    pub fn show_area(&mut self, key: &str) -> bool { if let Some(i) = self.slots.iter().position(|s| s.area.key() == key && !matches!(s.area.place(), Place::Beside(_))) { self.page = i; true } else { false } }
    pub fn area_key(&self) -> &'static str { self.slots.get(self.page).map_or("", |s| s.area.key()) }
    /// Go to a page because somebody chose it. Without a system that is remembered: it opens as soon as there is one.
    pub(crate) fn go(&mut self, i: usize) {
        self.page = i;
        let Some(s) = self.slots.get(i) else { return };
        self.shared.after_connect = (!s.area.alone() && !self.ops.is_connected()).then(|| s.area.key());
    }
    /// Whoever changed the page (the navigation, a link on another page, Find Anything, an AI): the way back is kept.
    fn trace(&mut self) {
        let now = self.area_key();
        if now == self.was { return }
        self.trail.push(self.was);
        if self.trail.len() > 50 { self.trail.remove(0); }
        self.ahead.clear();
        self.was = now;
    }
    /// One page back, or forward again.
    fn step(&mut self, back: bool) {
        self.trace();
        let Some(key) = (if back { self.trail.pop() } else { self.ahead.pop() }) else { return };
        let (from, Some(i)) = (self.was, self.slots.iter().position(|s| s.area.key() == key)) else { return };
        if back { self.ahead.push(from) } else { self.trail.push(from) }
        self.go(i);
        self.was = key;
    }
    pub(crate) fn name_of(&self, key: &str) -> &'static str { self.slots.iter().find(|s| s.area.key() == key).map_or("", |s| s.area.name()) }
    /// Something with a key was done. With the mouse: the key is told, the first three times. With the key: it is counted, and
    /// now and then told how well it goes.
    pub(crate) fn learn(&mut self, ctx: &egui::Context, by_key: bool, c: &Command) {
        let Some(s) = c.shortcut else { return };
        let mut k = self.settings.get(KEYS).cloned().unwrap_or_else(|| area::json!({}));
        let n = |v: &Value| v.as_u64().unwrap_or(0);
        let name = if c.id == "app.go" { format!("Go to {}", c.title) } else { c.title.trim_end_matches('.').to_string() };
        let said = if by_key {
            let row = n(&k["row"]) + 1;
            (k["used"], k["row"], k["best"]) = (area::json!(n(&k["used"]) + 1), area::json!(row), area::json!(n(&k["best"]).max(row)));
            matches!(row, 5 | 10 | 25 | 50 | 100 | 250 | 500 | 1000).then(|| format!("{row} in a row without the mouse"))
        } else {
            k["row"] = area::json!(0);
            let id = if c.id == "app.go" { name.as_str() } else { c.id };
            let told = n(&k["told"][id]);
            if told < 3 { k["told"][id] = area::json!(told + 1) }
            // The key first: in a small window the end is cut off.
            (told < 3).then(|| format!("Next time {}: {name}", kit::menu::keys(ctx, &s)))
        };
        self.settings.set(KEYS, k);
        if let Some(t) = said.filter(|_| !self.settings.flag("keys.quiet")) { self.told = Some((ctx.input(|i| i.time) + 6.0, t)); ctx.request_repaint_after(std::time::Duration::from_secs(6)) }
    }
    /// What the status bar tells about a key is over, for a test that does not wait.
    pub fn told_over(&mut self) { self.told = None }
    pub fn publish(&mut self, m: Msg) { self.outbox.push(m) }

    /// The areas on screen now: the page and the panes beside it.
    pub(crate) fn shown(&self) -> Vec<usize> {
        let key = self.area_key();
        let mut v = vec![self.page];
        v.extend((0..self.slots.len()).filter(|&i| self.slots[i].area.place() == Place::Beside(key)));
        v
    }
    pub(crate) fn with<R>(&mut self, ctx: &egui::Context, f: impl FnOnce(&mut Vec<Slot>, &mut Option<Box<dyn Shell>>, &mut Cx) -> R) -> R {
        let App { slots, shell, ops, shared, settings, undo, outbox, .. } = self;
        f(slots, shell, &mut Cx { ctx, ops, shared, settings, undo, outbox })
    }

    /// Everything the user can do now: the program's own commands, the shell's, those of the areas on screen.
    /// Shortcuts use `Modifiers::COMMAND` (Cmd on a Mac, Ctrl on Linux and Windows); `kit::menu::keys` shows them.
    pub fn commands(&mut self, ctx: &egui::Context) -> Vec<Command> {
        let shown = self.shown();
        let mut v = vec![
            { let n = self.undo.named(true).map(brief); Command::new("app.undo", if self.undo.marks() > 0 { "Undo (the last change stays)".into() } else { n.as_ref().map_or("Undo".into(), |n| format!("Undo {n}")) }, Icon::Undo).menu("Edit").key(Modifiers::COMMAND, Key::Z).only_if(self.undo.may(true), "Nothing to undo") },
            { let n = self.undo.named(false).map(brief); Command::new("app.redo", n.as_ref().map_or("Redo".into(), |n| format!("Redo {n}")), Icon::Redo).menu("Edit").key(Modifiers::COMMAND, Key::Y).only_if(self.undo.may(false), "Nothing to do again") },
            // Composer: Edit > Undo History. Its Ctrl+Shift+Z opens Zigbee Health, here too.
            Command::new("app.history", "Undo History...", Icon::History).menu("Edit").key(Modifiers::COMMAND | Modifiers::ALT, Key::Z).only_if(self.shell.is_some(), "This build has no list of steps"),
            Command::new("app.refresh", "Refresh", Icon::Refresh).menu("File").key(Modifiers::NONE, Key::F5).only_if(self.ops.is_connected() || self.slots.get(self.page).is_some_and(|s| s.area.alone()), "Nothing to refresh until you connect").about("Reads everything from the controller again. Changes nothing"),
            Command::new("app.narrow", "Icons Only on the Left", Icon::Sidebar).menu("View").checked(self.narrow),
            // In no menu: the last switch of Settings, General turns both on. The command search still finds it.
            Command::new("app.debug", "Show Frame Times", Icon::Gauge).checked(self.settings.flag("app.debug")),
        ];
        if rank("find") != usize::MAX && self.slots.iter().any(|s| s.area.key() == "find") { v.push(Command::new("app.find", "Find in Project...", Icon::Search).menu("Edit").key(Modifiers::COMMAND | Modifiers::SHIFT, Key::F)) }
        if self.slots.iter().any(|s| s.area.key() == "docs") { v.push(Command::new("app.docs", "Documentation Library", Icon::File).menu("Help")) }
        // Where one came from, by name: nobody is lost on a page that a link opened.
        let to = |v: &[&'static str], word: &str| v.last().map_or(word.to_string(), |k| format!("{word} to {}", self.name_of(k)));
        v.push(Command::new("app.back", to(&self.trail, "Back"), Icon::Left).menu("Go").key(Modifiers::ALT, Key::ArrowLeft).only_if(!self.trail.is_empty(), "This is where you began"));
        v.push(Command::new("app.forward", to(&self.ahead, "Forward"), Icon::Right).menu("Go").key(Modifiers::ALT, Key::ArrowRight).only_if(!self.ahead.is_empty(), "You did not go back"));
        const NAMES: [(&str, Preset); 4] = [("app.theme.dark", Preset::Dark), ("app.theme.light", Preset::Light), ("app.theme.black", Preset::Black), ("app.theme.classic", Preset::Classic)];
        for (id, p) in NAMES { v.push(Command::new(id, p.name(), Icon::None).menu("View/Theme").checked(self.theme.preset == p)) }
        const DENSITY: [(&str, Density); 3] = [("app.density.compact", Density::Compact), ("app.density.normal", Density::Normal), ("app.density.roomy", Density::Roomy)];
        for (id, d) in DENSITY { v.push(Command::new(id, d.name(), Icon::None).menu("View/Row Height").checked(self.theme.density == d)) }
        let mut pages: Vec<&Slot> = self.slots.iter().filter(|s| s.area.place() == Place::Page).collect();
        pages.sort_by_key(|s| rank(s.area.key()));
        for s in pages {
            let mut c = Command::new("app.go", s.area.name(), s.area.icon()).menu("Go").checked(s.area.key() == self.area_key());
            if let Some(key) = go_key(s.area.key()) { c = c.key(Modifiers::COMMAND, key) }
            v.push(c);
        }
        self.with(ctx, |slots, shell, cx| {
            let on = cx.ops.is_connected();
            for (i, s) in slots.iter().enumerate().filter(|(_, s)| s.crashed.is_none()) {
                let of = if shown.contains(&i) { s.area.commands(cx) } else { s.area.anywhere() };
                // Without a system its page is the start screen: nothing there would happen, so it says that first.
                // Tools is open without one only for what looks at this computer.
                let shut = !on && (!s.area.alone() || s.area.key() == "tools");
                v.extend(of.into_iter().map(|c| if shut && !WITHOUT.contains(&c.id) { c.only_if(false, "Connect to a system first") } else { c }));
            }
            if let Some(s) = shell { v.extend(s.commands(cx)) }
        });
        self.look_only(v.iter_mut());
        // Find in Project has one key on every page: a page that had it before keeps its command without a key.
        if let Some(find) = v.iter().find(|c| c.id == "app.find").and_then(|c| c.shortcut) { for c in v.iter_mut().filter(|c| c.id != "app.find" && c.shortcut == Some(find)) { c.shortcut = None } }
        // A page with a way back of its own (from guide to guide) uses the key first, and after that it leads to the page before.
        for id in ["app.back", "app.forward"] {
            let Some(key) = v.iter().find(|c| c.id == id).and_then(|c| c.shortcut) else { continue };
            let own = v.iter().any(|c| c.id != id && c.shortcut == Some(key) && c.off.is_none());
            for c in v.iter_mut().filter(|c| c.shortcut == Some(key) && (c.id == id) == own) { c.shortcut = None }
        }
        if cfg!(target_os = "macos") { crate::mac_keys::commands(v.iter_mut()) }
        v
    }
    /// What can be done on the pages that are not on screen, with the name of the page; what cannot run now says why.
    /// Running one shows its page first.
    pub fn elsewhere(&mut self, ctx: &egui::Context) -> Vec<(Command, String)> {
        let shown = self.shown();
        let mut v: Vec<(Command, String)> = self.with(ctx, |slots, _, cx| {
            let on = cx.ops.is_connected();
            slots.iter().enumerate().filter(|(i, s)| s.crashed.is_none() && s.area.place() == Place::Page && !shown.contains(i) && (on || s.area.alone())).flat_map(|(_, s)| {
                let known = s.area.anywhere();
                s.area.commands(cx).into_iter().filter(move |c| !known.iter().any(|k| k.id == c.id)).map(|mut c| { c.shortcut = None; c.also_key = None; (c, s.area.name().to_string()) })
            }).collect()
        });
        self.look_only(v.iter_mut().map(|c| &mut c.0));
        v
    }
    fn look_only<'a>(&self, all: impl Iterator<Item = &'a mut Command>) {
        if self.ops.status()["read_only"] == true { for c in all.filter(|c| CHANGES.contains(&c.id)) { c.off = Some(LOOK_ONLY.into()) } }
    }
    /// Run a command. The same path for the menu, a shortcut, a test and an AI.
    pub fn run(&mut self, ctx: &egui::Context, c: &Command) {
        log::log().push(log::Entry::new(log::Level::Info, log::Source::Ui, "command", &format!("{} ({})", c.id, c.title)).area(self.area_key()));
        if let Some(why) = &c.off { toast::info(ctx, why.clone()); return }
        match c.id {
            "app.undo" => self.undo.undo(&self.ops),
            "app.redo" => self.undo.redo(&self.ops),
            "app.history" => self.with(ctx, |_, shell, cx| if let Some(s) = shell { s.run("shell.undo_history", cx) }),
            "app.refresh" => { if let Some(s) = self.ops.session() { s.invalidate("") } self.ops.refresh("") }
            "app.narrow" => self.narrow ^= true,
            "app.debug" => { let on = self.settings.flag("app.debug"); self.settings.set("app.debug", !on) }
            "app.back" => self.step(true),
            "app.forward" => self.step(false),
            "app.go" => { if let Some(i) = self.slots.iter().position(|s| s.area.name() == c.title) { self.go(i) } }
            "app.find" | "app.docs" => { if let Some(i) = self.slots.iter().position(|s| s.area.key() == &c.id[4..]) { self.go(i) } }
            "app.theme.dark" => self.set_theme(ctx, |t| t.preset = Preset::Dark),
            "app.theme.light" => self.set_theme(ctx, |t| t.preset = Preset::Light),
            "app.theme.black" => self.set_theme(ctx, |t| t.preset = Preset::Black),
            "app.theme.classic" => self.set_theme(ctx, |t| t.preset = Preset::Classic),
            "app.density.compact" => self.set_theme(ctx, |t| t.density = Density::Compact),
            "app.density.normal" => self.set_theme(ctx, |t| t.density = Density::Normal),
            "app.density.roomy" => self.set_theme(ctx, |t| t.density = Density::Roomy),
            id => {
                let key = id.split('.').next().unwrap_or("");
                // A page that is only reached from the menu (Issues and Updates) is shown the same way as one of the navigation.
                if let Some(i) = self.slots.iter().position(|s| s.area.key() == key && !matches!(s.area.place(), Place::Beside(_))) && !self.shown().contains(&i) { self.show_area(key); }
                // Everything back to how it came: the narrow navigation is a part of the layout too.
                if id == "shell.reset_layout" { self.narrow = false }
                self.with(ctx, |slots, shell, cx| match slots.iter_mut().find(|s| s.area.key() == key) { Some(s) => s.area.run(id, cx), None => if let Some(s) = shell { s.run(id, cx) } });
            }
        }
    }
    pub fn set_theme(&mut self, ctx: &egui::Context, f: impl FnOnce(&mut Theme)) { f(&mut self.theme); kit::theme::apply(ctx, &self.theme); ctx.request_repaint() }

    /// Whether the text field with the cursor has something of its own to take back. Some pages put the cursor in their
    /// search field by themselves: that alone is nobody typing.
    fn typed(&mut self, ctx: &egui::Context) -> bool {
        let Some(id) = ctx.memory(|m| m.focused()).filter(|_| ctx.text_edit_focused()) else { self.field = None; return false };
        let before = self.field.is_some_and(|(f, typed)| f == id && typed);
        let now = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Cut | egui::Event::Ime(_) | egui::Event::Key { key: Key::Backspace | Key::Delete, pressed: true, .. })));
        self.field = Some((id, before || now));
        before || now
    }
    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typed = self.typed(ctx);
        if ctx.memory(|m| m.top_modal_layer().is_some()) { return }
        // The two buttons at the side of a mouse, as in a browser.
        for (b, id) in [(egui::PointerButton::Extra1, "app.back"), (egui::PointerButton::Extra2, "app.forward")] { if ctx.input(|i| i.pointer.button_pressed(b)) {
            let own = format!("{}{}", self.area_key(), &id[3..]);
            let own = self.commands(ctx).iter().any(|c| c.id == own && c.off.is_none()).then_some(own);
            self.run_id(ctx, own.as_deref().unwrap_or(id));
            return
        } }
        // Only ask for the commands when a key went down that could be one.
        if !ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))) { return }
        let typing = ctx.text_edit_focused();
        let mut all: Vec<(egui::KeyboardShortcut, Command)> = self.commands(ctx).into_iter().flat_map(|c| [c.shortcut, c.also_key].into_iter().flatten().map(move |s| (s, c.clone())).collect::<Vec<_>>()).collect();
        // Shift+Ctrl+Z before Ctrl+Z.
        all.sort_by_key(|(s, _)| { let m = s.modifiers; std::cmp::Reverse(m.shift as u8 + m.alt as u8 + m.command as u8) });
        for (s, c) in all {
            // A text field keeps its own keys. F1 and F5 are none of them; F2 there would rename what is selected
            // behind it.
            let own = matches!(s.logical_key, Key::F1 | Key::F5);
            // Undo and Redo go to the project while nothing was typed.
            let step = !typed && c.off.is_none() && matches!(c.id, "app.undo" | "app.redo");
            if typing && !own && !step && (!s.modifiers.command || matches!(s.logical_key, Key::A | Key::C | Key::V | Key::X | Key::Y | Key::Z)) { continue }
            if ctx.input_mut(|i| i.consume_shortcut(&s)) { if c.off.is_none() { self.learn(ctx, true, &c) } self.run(ctx, &c); return }
        }
    }
    /// Run a command by its id, on whatever page it is.
    fn run_id(&mut self, ctx: &egui::Context, id: &str) {
        if let Some(c) = self.commands(ctx).into_iter().find(|c| c.id == id) { self.run(ctx, &c); return }
        let Some((c, _)) = self.elsewhere(ctx).into_iter().find(|c| c.0.id == id) else { return };
        // One that cannot run now: its page is where that is seen, and the reason is told there.
        self.show_area(c.id.split('.').next().unwrap_or(""));
        self.run(ctx, &c)
    }
    /// Settings, General: "Load project tree collapsed on open". The rooms are closed once for every project that opens,
    /// as soon as its page shows the tree.
    fn fold_tree(&mut self, ctx: &egui::Context, status: &Value) {
        if status["state"] != "connected" { if status["wanted"] == false { self.folded.clear(); self.fold = None } return }
        let now = format!("{} {}", status["host"].as_str().unwrap_or(""), status["director"]["uuid"].as_str().unwrap_or(""));
        if self.folded != now { self.folded = now; self.fold = self.settings.flag("tree.collapsed").then_some(0) }
        let Some(n) = self.fold.filter(|_| self.area_key() == "system") else { return };
        // The page takes the tree in one frame after it was read.
        if self.shared.project.is_empty() || n < 3 { if !self.shared.project.is_empty() { self.fold = Some(n + 1) } ctx.request_repaint_after(std::time::Duration::from_millis(50)); return }
        self.fold = None;
        self.with(ctx, |slots, _, cx| if let Some(s) = slots.iter_mut().find(|s| s.area.key() == "system") { s.area.run("system.rooms", cx) });
    }
    fn mail(&mut self, ctx: &egui::Context) {
        // Asking is also what connects: a page that needs no controller would leave it at "Not connected".
        let s = self.ops.status();
        let there = s["state"] == "connected" || s["configured"] == true && s["wanted"] != false && s["error"].is_null();
        if there && self.slots.iter().any(|s| s.area.key() == "system")
            && let Some(t) = self.ops.read::<Top>("system", "tree", area::json!({})).value && let Some(p) = &t.project && p.name != self.shared.project { self.shared.project = p.name.clone() }
        for (id, n) in std::mem::take(&mut self.later) {
            // The page needs a frame to read what was opened, and an answer or two may still be on the way.
            let off = self.commands(ctx).iter().find(|c| c.id == id).is_none_or(|c| c.off.is_some());
            if n < 2 || off && n < 40 { self.later.push((id, n + 1)); ctx.request_repaint_after(std::time::Duration::from_millis(30)) } else { self.run_id(ctx, &id) }
        }
        self.fold_tree(ctx, &s);
        let mut moved = false;
        for m in std::mem::take(&mut self.outbox) {
            if let Msg::Run(id) = &m && moved { self.later.push((id.clone(), 0)); ctx.request_repaint(); continue }
            moved |= matches!(m, Msg::OpenItem { .. });
            match &m {
                Msg::Show(key) => { self.show_area(key); continue }
                Msg::Run(id) => { self.run_id(ctx, id); continue }
                // Go where it can be shown: a named area, or this one, or the first that takes it.
                Msg::OpenItem { area, .. } => { let on = self.page; let takes = |s: &Slot| s.area.place() == Place::Page && s.area.accepts(&m); if !area.is_empty() { self.show_area(area); } else if !takes(&self.slots[on]) && let Some(i) = self.slots.iter().position(takes) { self.page = i } }
                Msg::OpenScript { .. } | Msg::Insert(_) | Msg::EditStep { .. } | Msg::ReplaceStep { .. } => { self.show_area("script"); }
                Msg::Find(_) => { if let Some(i) = self.slots.iter().position(|s| s.area.place() != Place::Beside("script") && s.area.accepts(&m)) { self.page = i } }
                Msg::Other { to: "shell", what, data } => { self.with(ctx, |_, shell, cx| if let Some(s) = shell { s.receive(what, data, cx) }); continue }
                Msg::Other { to, .. } => { let to = *to; self.with(ctx, |slots, _, cx| if let Some(s) = slots.iter_mut().find(|s| s.area.key() == to) { s.area.receive(m.clone(), cx) }); continue }
            }
            let open = if let Msg::OpenItem { area, .. } = &m { Some(if area.is_empty() { self.area_key() } else { area }) } else { None };
            self.with(ctx, |slots, _, cx| for s in slots { if s.crashed.is_none() && open.is_none_or(|k| k == s.area.key()) && s.area.accepts(&m) { s.area.receive(m.clone(), cx) } });
        }
        let want: Vec<&'static str> = self.shown().iter().filter_map(|&i| self.slots.get(i)).flat_map(|s| s.area.events().iter().copied()).collect();
        if self.wants.as_ref() != Some(&want) { self.wants = Some(want.clone()); self.ops.want_events(want) }
        let events = self.ops.take_events();
        if !events.is_empty() { self.with(ctx, |slots, _, cx| for e in &events { for s in slots.iter_mut() { if s.crashed.is_none() && s.area.events().iter().any(|w| e.name.starts_with(w)) { s.area.on_event(e, cx) } } }) }
        if let Some(Ok(said)) = self.undo.show(&self.ops, ctx) { toast::unlink(ctx, UNDO); if let Some(step) = said.lines().next().and_then(|l| l.strip_prefix("Undone: ")) { toast::taken_back(ctx, step) } }
        if toast::pressed(ctx, UNDO) { self.run_id(ctx, UNDO) }
        #[cfg(feature = "field")]
        if let Some(id) = field::notice(ctx) { self.run_id(ctx, id) }
    }
    /// From now on the window opens the next time as it stands when the program ends.
    /// `max`: it is to fill the screen.
    pub fn keep_window(&mut self, max: bool) { self.window = Some(crate::window::Watch::new(max)) }
    /// The same on a Mac, where the window has to be asked whether it fills the screen.
    pub fn keep_window_asking(&mut self, ask: impl Fn() -> bool + 'static) { self.window = Some(crate::window::Watch::asking(ask)) }
    /// `ctx`: from a frame. It looks every two seconds; what is changed in between needs a frame of its own to be looked at.
    pub(crate) fn save(&mut self, ctx: Option<&egui::Context>) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(2);
        let Some(dir) = &self.dir else { return };
        let now = ctx.is_none();
        // The next start opens a page. Issues and Updates is none: the page before it counts, also when that was opened just now.
        if let Some(s) = self.slots.get(self.page).filter(|s| s.area.place() == Place::Page) { self.last = s.area.key() }
        if let Some(c) = ctx && let Some(rest) = EVERY.checked_sub(self.checked.elapsed()).filter(|r| !r.is_zero()) { c.request_repaint_after(rest + std::time::Duration::from_millis(20)); return }
        self.checked = Instant::now();
        let page = if self.last.is_empty() { self.saved.page.clone() } else { self.last.into() };
        let mut window = self.stood;
        if now && let Some(w) = &mut self.window { w.end(&mut window) }
        let s = Saved { window, theme: self.theme.clone(), page, narrow: self.narrow, panes: kit::split::export(), settings: self.settings.all.clone() };
        if s == self.saved { return }
        self.saved = s.clone();
        let dir = dir.clone();
        let write = move || if let Err(e) = s.write(&dir) { log::log().push(log::Entry::new(log::Level::Warn, log::Source::App, "settings", &format!("could not be saved: {e}"))); };
        if now { write() } else { std::thread::spawn(write); }
    }

    /// The native macOS application menu is built once (the first main-thread frame), and anything
    /// it was asked to do becomes the ordinary command the in-window menu runs — so a native-menu
    /// Quit is File ▸ Exit, saving on the way out. Compiled out, and so a no-op, on Linux/Windows.
    #[cfg(target_os = "macos")]
    fn mac_menu(&mut self, ctx: &egui::Context) {
        crate::mac_menu::install(ctx);
        for id in crate::mac_menu::pending() {
            self.publish(Msg::Run(id.into()));
        }
    }

    /// One frame.
    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let t = Instant::now();
        log::begin_frame(&ctx);
        kit::theme::rest_cursor(&ctx);
        if let Some(g) = &mut self.gallery { g.show(ui); kit::end_frame(&ctx); log::end_frame(&ctx, "gallery"); return }
        self.ops.new_frame();
        area::follow_house(&self.ops);
        #[cfg(target_os = "macos")]
        self.mac_menu(&ctx);
        self.mail(&ctx);
        self.shortcuts(&ctx);
        self.trace();
        if std::mem::take(&mut self.shared.wants_commands) {
            let mut all: Vec<_> = self.commands(&ctx).into_iter().filter(|c| c.id != "app.go").map(|c| (c, String::new())).collect();
            all.extend(self.elsewhere(&ctx));
            self.shared.commands = all;
        }
        self.frame(ui);
        // The message about a change offers to take it back, as long as that change is the newest.
        if self.undo.pushed() != self.pushed { self.pushed = self.undo.pushed(); toast::unlink(&ctx, UNDO); if self.undo.marks() == 0 && toast::link_newest(&ctx, "Undo", UNDO) && let Some(step) = self.undo.next_undo() { toast::tells_of(&ctx, UNDO, step) } }
        self.leaving(&ctx);
        kit::end_frame(&ctx);
        log::end_frame(&ctx, self.area_key());
        if let Some(f) = kit::files::last() { self.settings.set(FOLDER, f.to_string_lossy().into_owned()) }
        if let Some(w) = &mut self.window { w.look(&ctx, &mut self.stood) }
        self.save(Some(&ctx));
        if let Some(mut l) = self.live.take() { l.look(self, &ctx); self.live = Some(l) }
        let now = ctx.input(|i| i.time);
        if self.times.is_empty() { log::log().push(log::Entry::new(log::Level::Info, log::Source::App, "start", &format!("first frame after {} ms", self.started.elapsed().as_millis()))); }
        self.times.retain(|(at, _)| now - at < 1.0);
        self.times.push((now, t.elapsed().as_secs_f32() * 1000.0));
    }
    /// A restore, or an AI that writes: closing the window would cut it off.
    fn leaving(&mut self, ctx: &egui::Context) {
        self.close_asked(ctx);
        if kit::Ask::show(&mut self.leave, ctx).is_some() { self.sure = true; ctx.send_viewport_cmd(egui::ViewportCommand::Close) }
    }
    /// A question nobody sees is no question.
    fn come_up(ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().minimized == Some(true) || i.viewport().visible() == Some(false)) {
            for c in [egui::ViewportCommand::Visible(true), egui::ViewportCommand::Minimized(false), egui::ViewportCommand::Focus] { ctx.send_viewport_cmd(c) }
        }
        ctx.request_repaint();
    }
    /// The part of it that needs no picture. A window that is minimized or hidden draws nothing: asked to close by another program
    /// or by the system, it went at once, in the middle of what was running. The question brings it back up.
    pub fn close_asked(&mut self, ctx: &egui::Context) {
        // The shell asked already (File > Exit) and the person said yes: not a second time.
        if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("shell.sure_to_close"))).is_some() { self.sure = true }
        // The computer is shut down for sure: a question would only cost what is still to be saved.
        if crate::parting::ending() { self.sure = true }
        let left = area::c4_ctx::work::now();
        // Nothing runs, but File > Exit would offer a backup first: the button of the window does that too.
        if !self.sure && left.is_empty() && self.leave.is_none() && ctx.input(|i| i.viewport().close_requested()) && self.with(ctx, |_, shell, cx| shell.as_ref().is_some_and(|s| s.asks_at_exit(cx))) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.publish(Msg::Run("shell.exit".into()));
            Self::come_up(ctx);
            return
        }
        if !self.sure && ctx.input(|i| i.viewport().close_requested()) && !left.is_empty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.leave.is_none() { self.leave = Some(kit::Ask::danger("Close Composer?", format!("Not finished yet: {}. Closing cuts it off.", left.join(", ")), "Close anyway", ())) }
            Self::come_up(ctx);
        }
        // It ended while the question stood there: nothing is cut off any more, and closing was what was wanted.
        if self.leave.is_some() && left.is_empty() { self.leave = None; self.sure = true; ctx.send_viewport_cmd(egui::ViewportCommand::Close) }
    }
    /// Draw one area. A crash in it stays in it.
    pub(crate) fn draw(&mut self, ui: &mut Ui, i: usize) {
        let ctx = ui.ctx().clone();
        let Some(s) = self.slots.get(i) else { states::empty(ui, Icon::Empty, "This build has no screens", "Build with --features ui-system, or without --no-default-features."); return };
        let name = s.area.name();
        if let Some(why) = &s.crashed {
            if states::error(ui, &format!("{name} stopped working"), &format!("This is a bug in the program. Nothing was sent to the controller because of it. The rest of the program still works.\n\n{why}")) { self.slots[i].crashed = None }
            return;
        }
        let r = self.with(&ctx, |slots, _, cx| caught(|| { ui.push_id(slots[i].area.key(), |ui| slots[i].area.ui(ui, cx)); }));
        if let Some(why) = r { self.slots[i].crashed = Some(why); ctx.request_repaint() }
    }
    /// The windows of the areas, which may stand over any page.
    pub(crate) fn over(&mut self, ctx: &egui::Context) {
        self.with(ctx, |slots, _, cx| for s in slots.iter_mut().filter(|s| s.crashed.is_none()) {
            if let Some(why) = caught(|| s.area.over(ctx, cx)) { s.crashed = Some(why); ctx.request_repaint() }
        })
    }
}
/// Runs it; what a panic said when it broke. One broken page must not take the program with it.
fn caught(f: impl FnOnce()) -> Option<String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).err().map(|e| e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())
}
impl eframe::App for App {
    /// Also called while nothing is drawn.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) { self.close_asked(ctx) }
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) { crate::hand::spent(frame.info().cpu_usage); self.show(ui); crate::files::serve(ui.ctx(), frame) }
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if cfg!(target_os = "macos") { crate::mac_keys::input(raw, ctx.text_edit_focused() || kit::keys::backspace_taken(ctx), &mut self.right) }
        kit::split::second_click(ctx, raw, &mut self.second)
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { self.save(None); c4_ai::end_all() }
}
/// The name of a step for a menu: a very long one ends in dots, or the menu is wider than a small window. Undo History has it whole.
pub fn brief(name: &str) -> String { if name.chars().count() <= 70 { name.into() } else { format!("{}...", name.chars().take(67).collect::<String>().trim_end()) } }
