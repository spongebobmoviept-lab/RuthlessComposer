//! Works every page and dialog of the Network area the way a person does: by the names on the
//! screen, with mouse and keyboard. No network is involved (see `common/house.rs`).
#[path = "../common/demo.rs"]
mod demo;
#[path = "../common/house.rs"]
mod house;
#[path = "../common/walks.rs"]
mod walks;
mod cameras;
mod care;
mod control4;
mod devices;
mod links;
mod live;
mod looks;
mod newjob;
mod ovrc;
mod ping;
mod speed;
mod takeover;
mod terminal;
mod tools;
mod typing;
mod unifi;
mod wifi;

use area::record::Recording;
use area::testing::{Bench, World};
use area::{Area, Command, Ctx, Cx, Live, Msg, Ops, Value};
use c4_ctx::CtxConfig;
use egui::accesskit::Role;
use egui_kittest::kittest::NodeT;
use house::{Start, State};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Somebody in front of the Network page.
pub struct Look { pub t: Bench, pub state: Arc<Mutex<State>>, pub dir: PathBuf, /** What went to the clipboard, and to the web browser. */ pub copied: Vec<String>, pub opened: Vec<String>, /** The number of the last message about the list. */ pub numbers: u64, /** So many of the messages were looked at for another page that is wanted. */ mail: usize, /** The real engine works behind it. */ live: bool, hub: tokio::sync::broadcast::Receiver<Arc<c4_ctx::HubMessage>>, ctx: Ctx, rt: tokio::runtime::Runtime }
/// One thing on the screen.
#[derive(Clone, Debug)]
pub struct Paint { pub text: String, pub rect: egui::Rect, /** The part of the window it may use. */ pub room: egui::Rect, /** Shortened with dots. */ pub short: bool }
#[derive(Clone, Debug)]
pub struct Thing { pub role: Role, pub name: String, pub value: String, pub rect: egui::Rect, pub off: bool }

impl Look {
    pub fn new(start: Start) -> Look { Look::with(start, |r| r) }
    /// `f` can answer some ops in another way.
    pub fn with(start: Start, f: impl FnOnce(Recording) -> Recording) -> Look { Look::sized(start, 1280.0, 900.0, f) }
    pub fn sized(start: Start, w: f32, h: f32, f: impl FnOnce(Recording) -> Recording) -> Look {
        let (dir, rt, ctx) = Look::home();
        let state = Arc::new(Mutex::new(State::default()));
        let rec = f(house::recording(&ctx, rt.handle(), start, &state));
        let hub = ctx.hub();
        let numbers = rt.block_on(c4_area_net::dispatch("devices", area::json!({}), &ctx)).unwrap()["seq"].as_u64().unwrap_or(0);
        let mut l = Look { t: Bench::sized(ui_net::module(), rec, w, h), state, dir, copied: vec![], opened: vec![], numbers, mail: 0, live: false, hub, ctx, rt };
        l.settle();
        l
    }
    /// A folder of its own for the engine.
    fn home() -> (PathBuf, tokio::runtime::Runtime, Ctx) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("c4net-look-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let ctx = Ctx::new(CtxConfig { data_dir: dir.clone(), ..Default::default() });
        (dir, tokio::runtime::Runtime::new().unwrap(), ctx)
    }
    /// Do something with the area, as the frame of the program does it.
    fn with_area<R>(&mut self, f: impl FnOnce(&mut dyn Area, &mut Cx) -> R) -> R {
        let ctx = self.t.h.ctx.clone();
        let World { areas, show, ops, shared, settings, undo, outbox, .. } = self.t.world();
        let r = f(areas[*show].as_mut(), &mut Cx { ctx: &ctx, ops, shared, settings, undo, outbox });
        self.settle();
        r
    }
    /// What stands in the menu now.
    pub fn commands(&mut self) -> Vec<Command> { self.with_area(|a, cx| a.commands(cx)) }
    /// Choose one there.
    pub fn command(&mut self, id: &str) { assert!(self.commands().iter().any(|c| c.id == id && c.off.is_none()), "\"{id}\" cannot be chosen now"); self.with_area(|a, cx| a.run(id, cx)) }
    /// Go to another area of the program and come back. Events only go to the area on the screen.
    pub fn away(&mut self, meanwhile: impl FnOnce(&mut Look)) {
        struct Other;
        impl Area for Other { fn key(&self) -> &'static str { "other" } fn name(&self) -> &'static str { "Other" } fn icon(&self) -> kit::Icon { kit::Icon::List } fn ui(&mut self, _: &mut egui::Ui, _: &mut Cx) {} }
        let go = |l: &mut Look, show: usize, wants: Vec<&'static str>| { let w = l.t.world(); w.show = show; w.ops.want_events(wants); l.settle() };
        let was = self.t.world().show;
        let other = self.place("other").unwrap_or_else(|| { let all = &mut self.t.world().areas; all.push(Box::new(Other)); all.len() - 1 });
        go(self, other, vec![]);
        meanwhile(self);
        go(self, was, vec!["net."]);
    }
    fn place(&mut self, key: &str) -> Option<usize> { self.t.world().areas.iter().position(|a| a.key() == key) }
    /// Go to a page of the program by its button at the very left: "net" or "ovrc".
    pub fn tab(&mut self, key: &str) { let at = self.place(key).unwrap(); self.t.world().show = at; self.settle() }
    /// Which page of the program is on screen.
    pub fn here(&mut self) -> &'static str { let w = self.t.world(); w.areas[w.show].key() }
    /// What the frame of the program does: show the page that was asked for, or that has the command.
    fn follow(&mut self) {
        let w = self.t.world();
        let new: Vec<Msg> = w.sent[self.mail.min(w.sent.len())..].to_vec();
        self.mail = w.sent.len();
        for m in new {
            let at = match &m { Msg::Show(k) => w.areas.iter().position(|a| a.key() == *k), Msg::Run(id) => w.areas.iter().position(|a| a.anywhere().iter().any(|c| c.id == *id)), _ => None };
            if let Some(i) = at { w.show = i }
        }
    }
    /// A message from another area.
    pub fn mail(&mut self, what: &'static str, data: Value) { self.t.world().outbox.push(Msg::Other { to: "net", what, data }); self.settle() }
    /// With the real engine, and what it kept from before. Only in the pretend house of
    /// `tools/house.sh`: anywhere else it would look at a real network.
    pub fn live(kept: &[(PathBuf, Vec<u8>)]) -> Look {
        assert!(std::env::var("C4NET_HOUSE").is_ok());
        let (dir, rt, ctx) = Look::home();
        for (p, b) in kept { let p = dir.join(p); std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, b).unwrap() }
        let ops = Ops::live(Live { ctx: ctx.clone(), sets: ui_net::module().ops }, false);
        let mut t = Bench::new(ui_net::module(), Recording::default());
        ops.attach(&t.h.ctx);
        ops.want_events(vec!["net."]);
        // The bench has drawn once already, on a recording: the page starts anew.
        (t.world().ops, t.world().areas) = (ops, ui_net::module().areas);
        let mut l = Look { t, state: Default::default(), dir, copied: vec![], opened: vec![], numbers: 0, mail: 0, live: true, hub: ctx.hub(), ctx, rt };
        l.settle();
        l
    }
    /// A few frames, with what the engine has to say in between.
    pub fn settle(&mut self) {
        if !self.live { while let Ok(m) = self.hub.try_recv() { if let Some(n) = m.data["seq"].as_u64().filter(|_| m.name == "net.devices") { self.numbers = n } self.t.world().ops.put(house::event(&m.name, &m.data)) } }
        for _ in 0..6 { self.step() }
    }
    fn step(&mut self) {
        self.t.h.step();
        self.follow();
        for c in &self.t.h.output().platform_output.commands { match c { egui::OutputCommand::CopyText(t) => self.copied.push(t.clone()), egui::OutputCommand::OpenUrl(u) => self.opened.push(u.url.clone()), _ => {} } }
    }
    /// An event as if it came from the engine.
    pub fn tell(&mut self, name: &str, data: Value) { if let Some(n) = data["seq"].as_u64() { self.numbers = n } self.t.world().ops.put(house::event(name, &data)); self.settle() }

    /// The device list as the engine has it.
    pub fn devices(&self) -> Vec<Value> { self.rt.block_on(c4_area_net::dispatch("devices", area::json!({}), &self.ctx)).unwrap()["devices"].as_array().unwrap().clone() }

    /// Everything on the screen.
    pub fn things(&self) -> Vec<Thing> {
        // What has no place is not drawn: the frames around the parts. The name in front of a control is not the control.
        let all: Vec<_> = self.t.h.root().children_recursive().collect();
        let front = |n: &egui_kittest::Node| n.accesskit_node().author_id() == Some(kit::controls::ROW) && all.iter().any(|o| o.accesskit_node().author_id().is_none() && o.accesskit_node().label() == n.accesskit_node().label());
        all.iter().filter(|n| !front(n)).filter_map(|n| { let a = n.accesskit_node(); a.raw_bounds()?; Some(Thing { role: a.role(), name: a.label().unwrap_or_default(), value: a.value().unwrap_or_default(), rect: n.rect(), off: a.is_disabled() }) }).collect()
    }
    /// Every text that is drawn, where it is drawn, and how much room it has.
    pub fn painted(&self) -> Vec<Paint> {
        fn walk(s: &egui::Shape, room: egui::Rect, out: &mut Vec<Paint>) {
            match s {
                egui::Shape::Text(t) => out.push(Paint { text: t.galley.job.text.to_string(), rect: t.galley.rect.translate(t.pos.to_vec2()), room, short: t.galley.elided }),
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, room, out)),
                _ => {}
            }
        }
        let mut out = vec![];
        for s in &self.t.h.output().shapes { walk(&s.shape, s.clip_rect, &mut out) }
        out.retain(|p| !p.text.trim().is_empty() && p.rect.intersects(p.room));
        out
    }
    /// Some text on the screen has this in it: one that is drawn, or the name of something.
    pub fn has(&self, text: &str) -> bool { self.painted().iter().any(|p| p.text.contains(text)) || self.things().iter().any(|t| t.name.contains(text) || t.value.contains(text)) }
    /// Long, because it only costs time when nothing comes: with four builds at the same time 5 seconds were too short once.
    pub fn until(&mut self, what: &str, f: impl Fn(&mut Look) -> bool) { self.wait(20, what, f) }
    #[track_caller]
    pub fn wait(&mut self, seconds: u64, what: &str, f: impl Fn(&mut Look) -> bool) {
        let end = Instant::now() + Duration::from_secs(seconds);
        while !f(self) {
            if Instant::now() > end { panic!("{what}\non the screen: {:#?}", self.words()) }
            std::thread::sleep(Duration::from_millis(20));
            self.settle();
        }
    }
    pub fn words(&self) -> Vec<String> { let mut v: Vec<String> = self.painted().into_iter().map(|p| p.text).collect(); v.dedup(); v }
    /// Wait until this text is on the screen.
    #[track_caller]
    pub fn see(&mut self, text: &str) { self.until(&format!("\"{text}\" does not come"), |l| l.has(text)) }
    /// Wait until it is not there any more.
    #[track_caller]
    pub fn not(&mut self, text: &str) { self.until(&format!("\"{text}\" does not go away"), |l| !l.has(text)) }

    /// What can be clicked and has exactly this name.
    pub fn find(&self, name: &str) -> Vec<Thing> { self.things().into_iter().filter(|t| t.name == name && !matches!(t.role, Role::Label | Role::TextRun)).collect() }
    #[track_caller]
    fn one(&mut self, name: &str) -> Thing {
        self.until(&format!("nothing to click is called \"{name}\""), |l| !l.find(name).is_empty());
        self.still(name);
        let mut all = self.find(name);
        assert!(all.len() == 1, "\"{name}\" is there {} times: {all:#?}", all.len());
        all.remove(0)
    }
    /// A dialog that just got its content still moves. A person waits for that, too.
    fn still(&mut self, name: &str) {
        for _ in 0..20 { let a: Vec<_> = self.find(name).iter().map(|t| t.rect).collect(); self.settle(); if a == self.find(name).iter().map(|t| t.rect).collect::<Vec<_>>() { return } }
    }
    pub fn click_at(&mut self, at: egui::Pos2, button: egui::PointerButton) {
        self.t.h.hover_at(at);
        self.step();
        for pressed in [true, false] { self.button(at, button, pressed) }
        self.settle();
    }
    /// Nothing covers it, and it is not further down in a list.
    fn shown(&self, t: &Thing) -> bool {
        if !self.t.h.ctx.content_rect().shrink(6.0).contains(t.rect.center()) { return false }
        if matches!(t.role, Role::TextInput | Role::PasswordInput | Role::MultilineTextInput | Role::Terminal | Role::CheckBox | Role::Switch) { return true }
        // Its own words or its icon: where it was scrolled away, there are words of others.
        let own = |s: &str| { let s = s.trim().trim_end_matches('…'); t.name.contains(s) || t.value.contains(s) || s.chars().all(|c| ('\u{e000}'..='\u{f8ff}').contains(&c)) };
        self.painted().iter().any(|p| { let r = p.rect.intersect(p.room); r.height() > p.rect.height() * 0.8 && t.rect.expand(2.0).contains(r.center()) && own(&p.text) })
    }
    /// Turn the wheel until it can be seen, like a person who looks for it further down.
    fn bring(&mut self, t: Thing) -> Thing {
        let mut now = t;
        for _ in 0..60 {
            if self.shown(&now) { return now }
            let y = |t: &Thing| t.rect.center().y;
            // Over its neighbour in the same list, or else over the middle of the page.
            let near = self.things().into_iter().filter(|x| x.role == now.role && (x.rect.left() - now.rect.left()).abs() < 1.0 && self.shown(x)).min_by(|a, b| (y(a) - y(&now)).abs().total_cmp(&(y(b) - y(&now)).abs()));
            let middle = self.t.h.ctx.content_rect().center().y;
            let (at, down) = match near { Some(x) => (x.rect.center(), y(&now) > y(&x)), None => (egui::pos2(now.rect.center().x, middle + 120.0), y(&now) > middle) };
            self.t.h.hover_at(at);
            self.t.h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, if down { -60.0 } else { 60.0 }), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown });
            self.settle();
            let was = now.rect;
            // The same thing again, wherever it is now.
            let Some(x) = self.things().into_iter().filter(|x| x.role == now.role && x.name == now.name && x.rect.left() == was.left()).min_by(|a, b| (a.rect.top() - was.top()).abs().total_cmp(&(b.rect.top() - was.top()).abs())) else { return now };
            if x.rect == was { return x }
            now = x;
        }
        now
    }
    pub fn button(&mut self, pos: egui::Pos2, button: egui::PointerButton, pressed: bool) { self.t.h.event(egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() }); self.step() }
    /// Click the one thing with this name. It must be there once, on the screen, and work.
    #[track_caller]
    pub fn press(&mut self, name: &str) { let t = self.one(name); self.hit(&t, egui::PointerButton::Primary) }
    #[track_caller]
    pub fn hit(&mut self, t: &Thing, button: egui::PointerButton) {
        assert!(!t.off, "\"{}\" is switched off", t.name);
        let t = &self.bring(t.clone());
        assert!(self.t.h.ctx.content_rect().contains(t.rect.center()), "\"{}\" is not on the screen: {:?}", t.name, t.rect);
        self.click_at(t.rect.center(), button)
    }
    /// The n-th thing with this name, from the top.
    #[track_caller]
    pub fn press_nth(&mut self, name: &str, n: usize) {
        self.until(&format!("nothing is called \"{name}\" ({n})"), |l| l.find(name).len() > n);
        self.still(name);
        let mut all = self.find(name);
        all.sort_by(|a, b| (a.rect.top(), a.rect.left()).partial_cmp(&(b.rect.top(), b.rect.left())).unwrap());
        self.hit(&all[n].clone(), egui::PointerButton::Primary)
    }
    /// A row of a table, by the text of its first column.
    #[track_caller]
    pub fn row(&mut self, name: &str) -> Thing {
        self.until(&format!("no row is called \"{name}\""), |l| l.things().iter().any(|t| t.role == Role::Row && t.name == name));
        self.things().into_iter().find(|t| t.role == Role::Row && t.name == name).unwrap()
    }
    /// Double-click a row.
    #[track_caller]
    pub fn twice(&mut self, row: &str) {
        let at = self.row(row).rect.center();
        // Every event is a frame of a quarter of a second here: too slow for two clicks.
        self.t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 3.0);
        self.t.h.hover_at(at);
        self.step();
        for pressed in [true, false, true, false] { self.button(at, egui::PointerButton::Primary, pressed) }
        self.settle();
        self.t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 0.3);
    }
    /// Somebody makes the window larger or smaller.
    pub fn size(&mut self, w: f32, h: f32) { self.t.h.set_size(egui::vec2(w, h)); for _ in 0..4 { self.settle() } }
    /// The button at the end of a row of buttons that had no room for all: "3 more".
    #[track_caller]
    pub fn more(&mut self) { let m = self.things().into_iter().find(|t| t.role == Role::Button && t.name.strip_suffix(" more").is_some_and(|n| n.parse::<u32>().is_ok())).expect("everything has its room"); self.press(&m.name) }
    pub fn titles(&self) -> Vec<String> { self.things().into_iter().filter(|t| t.role == Role::ColumnHeader).map(|t| t.name).collect() }
    pub fn rows(&self) -> Vec<String> { self.things().into_iter().filter(|t| t.role == Role::Row).map(|t| t.name).collect() }
    #[track_caller]
    pub fn pick(&mut self, row: &str) { let t = self.row(row); self.hit(&t, egui::PointerButton::Primary) }
    /// Right-click a row and choose from its menu.
    #[track_caller]
    pub fn choose(&mut self, row: &str, item: &str) { let t = self.row(row); self.hit(&t, egui::PointerButton::Secondary); self.press(item) }
    /// Click the title of a column: sort by it, the other way round, not at all.
    #[track_caller]
    pub fn head(&mut self, title: &str) { let t = self.things().into_iter().find(|t| t.role == Role::ColumnHeader && t.name == title).unwrap_or_else(|| panic!("there is no column \"{title}\"")); self.hit(&t, egui::PointerButton::Primary) }
    /// One page of the list at the left.
    #[track_caller]
    pub fn page(&mut self, name: &str) {
        let t = self.things().into_iter().filter(|t| t.role == Role::Tab && t.name == name).min_by(|a, b| a.rect.left().total_cmp(&b.rect.left())).unwrap_or_else(|| panic!("there is no page \"{name}\""));
        self.hit(&t, egui::PointerButton::Primary)
    }
    /// Type into the field with this name, in place of what is there. No Enter.
    #[track_caller]
    pub fn write(&mut self, field: &str, text: &str) {
        let t = self.one(field);
        self.hit(&t, egui::PointerButton::Primary);
        self.t.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        self.t.h.step();
        if text.is_empty() { self.t.h.key_press(egui::Key::Delete) } else { self.t.h.event(egui::Event::Text(text.into())) }
        self.settle();
    }
    pub fn key(&mut self, k: egui::Key) { self.t.h.key_press(k); self.settle() }
    /// Text from the keyboard, to whatever has the focus.
    pub fn types(&mut self, text: &str) { self.t.h.event(egui::Event::Text(text.into())); self.settle() }
    /// Let go of a file from the file manager over the window.
    pub fn drop_file(&mut self, path: &str) {
        #[derive(Debug)]
        struct File(PathBuf);
        impl egui::DroppedFile for File { fn path(&self) -> &std::path::Path { &self.0 } fn bytes(&self) -> Result<Vec<u8>, String> { Ok(vec![]) } }
        self.t.h.input_mut().dropped_files.push(Arc::new(File(path.into())));
        self.settle();
    }
    /// Right-click something and choose from its menu.
    #[track_caller]
    pub fn menu(&mut self, name: &str, item: &str) { let t = self.one(name); self.hit(&t, egui::PointerButton::Secondary); self.press(item) }
    /// Open a choice and take one.
    #[track_caller]
    pub fn take(&mut self, choice: &str, value: &str) {
        self.until(&format!("there is no choice \"{choice}\""), |l| l.find(choice).iter().any(|t| t.role == Role::ComboBox));
        let c = self.find(choice).into_iter().find(|t| t.role == Role::ComboBox).unwrap();
        self.hit(&c, egui::PointerButton::Primary);
        self.press(value)
    }

    /// The step language of `c4-net --steps` (composer/src/pilot.rs), with its way to find a name.
    pub fn walk(&mut self, steps: &str, mut shot: impl FnMut(&mut Look, &str)) {
        for step in steps.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (what, arg) = step.split_once(':').unwrap_or_else(|| panic!("{step}"));
            let (what, nth) = what.split_once('#').map_or((what, 0), |(w, n)| (w, n.parse::<usize>().unwrap() - 1));
            match what {
                "click" | "rclick" | "dclick" => {
                    self.reach(arg, nth);
                    self.until(&format!("step \"{step}\""), |l| l.like(arg, nth).is_some());
                    self.calm(arg, nth);
                    let t = self.like(arg, nth).unwrap();
                    assert!(self.shown(&t), "step \"{step}\": it is there, but it cannot be seen: {t:?}");
                    if what == "dclick" { self.t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 3.0); self.click_at(t.rect.center(), egui::PointerButton::Primary) }
                    // On the name of a row: a button for its web page can stand in the middle of it.
                    let at = if t.role == Role::Row { t.rect.left_center() + egui::vec2(45.0, 0.0) } else { t.rect.center() };
                    self.click_at(at, if what == "rclick" { egui::PointerButton::Secondary } else { egui::PointerButton::Primary });
                    self.t.h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 0.3);
                }
                "type" => { assert!(self.t.h.ctx.memory(|m| m.focused()).is_some(), "step \"{step}\": nothing takes the text"); self.types(arg) }
                "at" => { let (x, y) = arg.split_once(',').unwrap(); self.click_at(egui::pos2(x.trim().parse().unwrap(), y.trim().parse().unwrap()), egui::PointerButton::Primary) }
                "expect" => self.see(arg),
                "area" => self.tab(arg),
                "key" => { let (m, k) = arg.rsplit_once('+').map_or((egui::Modifiers::NONE, arg), |(_, k)| (egui::Modifiers::COMMAND, k)); self.t.h.key_press_modifiers(m, egui::Key::from_name(k).unwrap()); self.settle() }
                "scroll" => {
                    let (name, by) = arg.rsplit_once(',').unwrap();
                    self.reach(name, 0);
                    self.calm(name, 0);
                    let at = self.like(name, 0).unwrap_or_else(|| panic!("step \"{step}\"")).rect.center();
                    self.t.h.hover_at(at);
                    self.t.h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, by.trim().parse().unwrap()), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown });
                    for _ in 0..3 { self.settle() }
                }
                "wait" => { std::thread::sleep(Duration::from_millis(200)); self.settle() }
                "shot" => { for _ in 0..3 { self.settle() } shot(self, arg) }
                _ => panic!("the walks do not use \"{step}\""),
            }
        }
    }
    /// Scroll to it, as a person does in a small window: the list, the page, or the details at the right.
    fn reach(&mut self, name: &str, nth: usize) {
        let seen = |l: &Look| l.like(name, nth).is_some_and(|t| l.shown(&t));
        // It may be on its way: a menu, a dialog, an answer.
        for _ in 0..10 { if seen(self) { return } self.settle() }
        // It has no room of its own: then it is in the menu at the end of its row.
        let more = self.things().into_iter().find(|t| t.role == Role::Button && t.name.strip_suffix(" more").is_some_and(|n| n.parse::<u32>().is_ok()));
        if self.like(name, nth).is_none() && let Some(m) = more {
            self.click_at(m.rect.center(), egui::PointerButton::Primary);
            for _ in 0..3 { self.settle() }
            if seen(self) { return }
            self.key(egui::Key::Escape);
        }
        let window = self.t.h.ctx.content_rect();
        for x in [0.4, 0.85] {
            for by in [-150.0f32; 12].into_iter().chain([150.0; 24]) {
                self.t.h.hover_at(egui::pos2(window.width() * x, window.height() * 0.6));
                self.t.h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, by), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown });
                for _ in 0..2 { self.settle() }
                if seen(self) { return }
            }
        }
    }
    /// Wait until it does not move any more.
    fn calm(&mut self, name: &str, nth: usize) {
        for _ in 0..40 { let was = self.like(name, nth).map(|t| t.rect); for _ in 0..2 { self.settle() } if self.like(name, nth).map(|t| t.rect) == was { return } }
    }
    fn like(&self, name: &str, nth: usize) -> Option<Thing> {
        let all: Vec<Thing> = self.things().into_iter().map(|mut t| { if t.name.is_empty() { t.name = t.value.clone() } t }).filter(|t| !t.name.is_empty() && t.rect.is_positive()).collect();
        all.iter().filter(|t| t.name == name).nth(nth).or_else(|| all.iter().filter(|t| t.name.to_lowercase().contains(&name.to_lowercase())).nth(nth)).cloned()
    }

    /// How the op was asked for the last time.
    #[track_caller]
    pub fn last(&mut self, op: &str) -> Value { self.t.calls("net", op).pop().unwrap_or_else(|| panic!("{op} was never asked for")) }
    pub fn times(&mut self, op: &str) -> usize { self.t.calls("net", op).len() }
    /// What another page was asked to do.
    pub fn sent(&mut self) -> Vec<String> { self.t.world().sent.iter().map(|m| format!("{m:?}")).collect() }
    pub fn undo(&mut self) { let w = self.t.world(); let ops = w.ops.clone(); w.undo.undo(&ops); self.settle() }
    pub fn redo(&mut self) { let w = self.t.world(); let ops = w.ops.clone(); w.undo.redo(&ops); self.settle() }
}
impl Drop for Look { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }

