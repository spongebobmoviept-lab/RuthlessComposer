//! Drive one area in a test, on a recorded session, without a window or a controller.
//!
//! ```ignore
//! let rec = Recording::load("tests/system.json").unwrap().on("system", "rename", |a| Ok(a.clone()));
//! let mut t = Bench::new(ui_system::module(), rec);
//! t.settle();
//! t.click("Kitchen");
//! assert!(t.asked("system", "item"));
//! ```
use crate::record::Recording;
use crate::{Area, Cx, Module, Msg, Ops, Settings, Shared, Undo, log};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;

/// What the test can look at.
pub struct World { pub areas: Vec<Box<dyn Area>>, pub show: usize, pub ops: Ops, pub shared: Shared, pub settings: Settings, pub undo: Undo, pub outbox: Vec<Msg>, /** Every message that was published. */ pub sent: Vec<Msg> }
impl World {
    fn frame(&mut self, ui: &mut egui::Ui) {
        log::begin_frame(ui.ctx());
        let World { areas, show, ops, shared, settings, undo, outbox, sent } = self;
        let ctx = ui.ctx().clone();
        let mail = std::mem::take(outbox);
        sent.extend(mail.iter().cloned());
        let mut cx = Cx { ctx: &ctx, ops, shared, settings, undo, outbox };
        for m in mail {
            // A command by its id, as from the menu. One that is off now only says why.
            if let Msg::Run(id) = &m {
                let of = |a: &dyn Area| a.commands(&cx).into_iter().chain(a.anywhere()).find(|c| c.id == *id).map(|c| c.off);
                match areas.iter().enumerate().find_map(|(i, a)| of(&**a).map(|off| (i, off))) { Some((_, Some(why))) => kit::toast::info(cx.ctx, why), Some((i, None)) => areas[i].run(id, &mut cx), None => {} }
            }
            for a in areas.iter_mut() { if a.accepts(&m) { a.receive(m.clone(), &mut cx) } }
        }
        ops.want_events(areas.iter().flat_map(|a| a.events().iter().copied()).collect());
        for e in ops.take_events() { for a in areas.iter_mut() { if a.events().iter().any(|w| e.name.starts_with(w)) { a.on_event(&e, &mut cx) } } }
        cx.undo.show(cx.ops, cx.ctx);
        areas[*show].ui(ui, &mut cx);
        for a in areas.iter_mut() { a.over(&ctx, &mut cx) }
        kit::end_frame(&ctx);
        log::end_frame(&ctx, areas[*show].key());
    }
}

/// A window of 1280 x 800 with one area in it.
pub struct Bench { pub h: Harness<'static, World> }
/// The room a page has in the smallest window that is looked after, 900 x 600: without the menus, the list of pages and the
/// status bar.
pub const SMALL: (f32, f32) = (800.0, 540.0);
impl Bench {
    pub fn new(m: Module, r: Recording) -> Bench { Self::sized(m, r, 1280.0, 800.0) }
    pub fn sized(m: Module, r: Recording, w: f32, h: f32) -> Bench { Self::begun(m, r, w, h, |_| {}) }
    /// With settings from the last run, there before the first frame.
    pub fn begun(m: Module, r: Recording, w: f32, h: f32, set: impl FnOnce(&mut Settings)) -> Bench {
        let mut settings = Settings::default();
        set(&mut settings);
        let ops = Ops::recorded(r);
        ops.want_events(m.areas.iter().flat_map(|a| a.events().iter().copied()).collect());
        let world = World { areas: m.areas, show: 0, ops, shared: Shared::default(), settings, undo: Undo::default(), outbox: vec![], sent: vec![] };
        let h = Harness::builder().with_size(egui::vec2(w, h)).with_context_setup(|c| kit::theme::setup(c, &kit::theme::Theme::default())).build_ui_state(|ui, w: &mut World| w.frame(ui), world);
        Bench { h }
    }
    pub fn world(&mut self) -> &mut World { self.h.state_mut() }
    /// Draw a few frames.
    pub fn settle(&mut self) { self.h.run_steps(6) }
    /// Wait for something that is read beside the window, like a folder of this computer.
    pub fn wait_for(&mut self, name: &str) { for _ in 0..400 { if self.sees(name) { return self.settle() } self.h.step(); std::thread::sleep(std::time::Duration::from_millis(5)) } panic!("\"{name}\" does not come: {:?}", self.names()) }
    /// Click what has exactly this name (a row, a button, a tab), then settle. With several of
    /// that name it is the first; see [`Bench::click_nth`].
    pub fn click(&mut self, name: &str) { self.click_nth(name, 0) }
    pub fn click_nth(&mut self, name: &str, n: usize) { self.node(name, n).click(); self.settle() }
    fn node<'a>(&'a self, name: &'a str, n: usize) -> egui_kittest::Node<'a> {
        // The name in front of a control is not the control. Who counted all of them gets what stands there.
        let all: Vec<_> = self.h.get_all_by_label(name).collect();
        let controls: Vec<usize> = (0..all.len()).filter(|i| all[*i].accesskit_node().author_id() != Some(kit::controls::ROW)).collect();
        let pick = controls.get(n).copied().unwrap_or(n);
        // A window is open: what lies behind it is out of reach, so its own button of that name is meant.
        let front = self.h.ctx.memory(|m| m.top_modal_layer().and_then(|l| m.area_rect(l.id)));
        let inside = |i: usize| front.is_none_or(|r| r.contains(all[i].rect().center()));
        let pick = if pick < all.len() && !inside(pick) { controls.iter().copied().find(|&i| inside(i)).unwrap_or(pick) } else { pick };
        all.into_iter().nth(pick).unwrap_or_else(|| panic!("nothing is called \"{name}\" ({n})"))
    }
    /// Where it stands.
    pub fn rect(&self, name: &str, n: usize) -> egui::Rect { self.node(name, n).rect() }
    /// Clicks into something, at a part of its width and height.
    pub fn click_into(&mut self, name: &str, x: f32, y: f32) { let r = self.node(name, 0).rect(); let p = r.min + egui::vec2(r.width() * x, r.height() * y); self.press(p, true); self.press(p, false); self.settle() }
    pub fn right_click(&mut self, name: &str) { self.node(name, 0).click_secondary(); self.settle() }
    pub fn double_click(&mut self, name: &str) { self.double_click_nth(name, 0) }
    pub fn double_click_nth(&mut self, name: &str, n: usize) { let n = self.node(name, n).rect().center(); for _ in 0..2 { self.press(n, true); self.press(n, false); } self.settle() }
    /// The left button goes down, or up, at a place.
    pub fn press(&mut self, at: egui::Pos2, pressed: bool) { self.h.hover_at(at); self.h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }); self.h.step() }
    /// Pick up one thing and put it down on another. `part`: 0.0 upper edge, 0.5 middle, 1.0 lower edge.
    pub fn drag(&mut self, from: &str, to: &str, part: f32) {
        let a = self.node(from, 0).rect().center();
        self.press(a, true);
        for d in 1..6 { self.h.hover_at(a + egui::vec2(3.0 * d as f32, 2.0 * d as f32)); self.h.step() }
        let r = self.node(to, 0).rect();
        let b = egui::pos2(r.center().x, r.top() + r.height() * part.clamp(0.05, 0.95));
        self.h.hover_at(b); self.h.step(); self.h.hover_at(b + egui::vec2(1.0, 0.0)); self.h.step();
        self.press(b, false);
        self.settle();
    }
    /// Replace the text of a field and press Enter.
    pub fn fill(&mut self, name: &str, text: &str) {
        self.node(name, 0).click(); self.settle();
        self.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A); self.h.step();
        self.h.event(egui::Event::Text(text.into())); self.h.step();
        self.h.key_press(egui::Key::Enter); self.settle();
    }
    pub fn key(&mut self, k: egui::Key) { self.h.key_press(k); self.settle() }
    /// Something with this name (or this text) is on screen.
    pub fn sees(&self, name: &str) -> bool { self.h.query_all_by_label(name).next().is_some() || self.h.root().children_recursive().any(|n| n.accesskit_node().value().is_some_and(|v| v == name)) }
    /// Every name and text on screen, to look at when a test fails.
    pub fn names(&self) -> Vec<String> { self.h.root().children_recursive().filter_map(|n| { let n = n.accesskit_node(); n.label().or(n.value()) }).collect() }
    /// Texts that are drawn with dots at their end, because their place is too narrow.
    pub fn shortened(&self) -> Vec<String> {
        fn walk(s: &egui::Shape, out: &mut Vec<String>) { match s { egui::Shape::Text(t) if t.galley.elided => out.push(t.galley.job.text.clone()), egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)), _ => {} } }
        let mut out = vec![];
        for s in &self.h.output().shapes { walk(&s.shape, &mut out) }
        out
    }
    /// See [`cut_in`].
    pub fn cut(&self) -> Vec<String> { cut_in(&self.h) }
    /// Opens these places one after the other (each a way of names to click), and every tab there, and says what
    /// [`Bench::cut`] finds: for a small window.
    pub fn cut_anywhere(&mut self, places: &[&[&str]]) -> Vec<String> {
        let mut out = vec![];
        for way in places {
            for name in *way {
                // Further down in a list only what is seen is drawn: a higher window for the click, then the small one again.
                let small = (!self.sees(name)).then(|| self.h.ctx.content_rect().size());
                if let Some(z) = small { self.h.set_size(egui::vec2(z.x, 3000.0)); self.settle() }
                self.click(name);
                if let Some(z) = small { self.h.set_size(z); self.settle() }
            }
            let tabs: Vec<String> = self.h.root().children_recursive().filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Tab).filter_map(|n| n.accesskit_node().label()).collect();
            let at = way.join(" > ");
            // A page that cannot make up its mind is drawn twice for every picture.
            let twice = |h: &Harness<'static, World>| h.ctx.cumulative_pass_nr() - h.ctx.cumulative_frame_nr();
            let before = twice(&self.h);
            self.h.run_steps(3);
            if twice(&self.h) > before { out.push(format!("{at}: drawn twice for every picture")) }
            out.extend(self.cut().into_iter().map(|t| format!("{at}: {t}")));
            for tab in tabs { if self.sees(&tab) { self.click(&tab); let before = twice(&self.h); self.h.run_steps(3); if twice(&self.h) > before { out.push(format!("{at} > {tab}: drawn twice for every picture")) } out.extend(self.cut().into_iter().map(|t| format!("{at} > {tab}: {t}"))) } }
        }
        out.dedup();
        out
    }
    /// Ops of this name that were asked for, with their arguments.
    pub fn calls(&mut self, area: &str, op: &str) -> Vec<crate::Value> { self.world().ops.asked().into_iter().filter(|(a, o, _)| a == area && o == op).map(|(_, _, v)| v).collect() }
    /// Let an op answer that [`Recording::slow`] holds back, then settle. Panics when none was asked for.
    pub fn answer(&mut self, area: &str, op: &str) { let n = self.world().ops.answer(area, op); assert!(n > 0, "{area}/{op} was not asked for"); self.settle() }
    pub fn asked(&mut self, area: &str, op: &str) -> bool { !self.calls(area, op).is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, json};
    use kit::{Icon, dialog};

    /// A list that can be cleared by a command, after a question. The page behind the question has a Cancel, too.
    #[derive(Default)]
    struct Page { empty: bool, ask: bool, behind: usize, cleared: usize }
    impl Area for Page {
        fn key(&self) -> &'static str { "page" }
        fn name(&self) -> &'static str { "Page" }
        fn icon(&self) -> Icon { Icon::List }
        fn ui(&mut self, ui: &mut egui::Ui, _: &mut Cx) {
            if ui.button("Cancel").clicked() { self.behind += 1 }
            ui.label(format!("cleared {}, behind {}", self.cleared, self.behind));
            let (mut yes, mut no) = (false, false);
            if self.ask && !dialog::show(ui.ctx(), "Clear the list?", 300.0, |ui| { ui.label("Everything in it goes."); }, |ui| { yes = ui.button("Clear").clicked(); no = ui.button("Cancel").clicked() }) { self.ask = false }
            if yes { self.cleared += 1 }
            if yes || no { self.ask = false }
        }
        fn commands(&self, _: &Cx) -> Vec<Command> { vec![Command::new("page.clear", "Clear List...", Icon::Delete).only_if(!self.empty, "The list is empty")] }
        fn run(&mut self, id: &str, _: &mut Cx) { if id == "page.clear" { self.ask = true } }
    }
    fn bench(p: Page) -> Bench { Bench::new(Module::new().area(p), Recording::default()) }

    #[test]
    fn a_menu_command_runs_by_its_id() {
        let mut t = bench(Page::default());
        t.settle();
        t.world().outbox.push(Msg::Run("page.clear".into()));
        t.settle();
        assert!(t.sees("Clear the list?"));
        t.click("Clear");
        assert!(t.sees("cleared 1, behind 0"));
        // One that is off says why and does nothing. One that nobody has does nothing.
        let mut t = bench(Page { empty: true, ..Page::default() });
        t.settle();
        t.world().outbox.extend([Msg::Run("page.clear".into()), Msg::Run("page.nothing".into())]);
        t.settle();
        assert!(t.sees("The list is empty") && !t.sees("Clear the list?"));
    }
    #[test]
    fn a_click_goes_to_the_window_in_front() {
        let mut t = bench(Page { ask: true, ..Page::default() });
        t.settle();
        t.click("Cancel");
        assert!(!t.sees("Clear the list?") && t.sees("cleared 0, behind 0"));
        t.click("Cancel");
        assert!(t.sees("cleared 0, behind 1"));
    }

    /// A page with a list that takes long to read, the way every such page does it.
    #[derive(Default)]
    struct Slow { job: Option<crate::Job>, said: String }
    impl Area for Slow {
        fn key(&self) -> &'static str { "slow" }
        fn name(&self) -> &'static str { "Slow" }
        fn icon(&self) -> Icon { Icon::List }
        fn ui(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
            let r = cx.read("net", "found", json!({}));
            r.mark(ui, cx.ops);
            if let Some(v) = r.show(ui, cx.ops, "Looking for devices...") { for d in v.as_array().into_iter().flatten() { ui.label(d.as_str().unwrap_or("")); } }
            if ui.button("Check").clicked() { self.job = Some(cx.run("net", "check", json!({}))) }
            if let Some(j) = &mut self.job {
                if j.running() && ui.button("Stop").clicked() { j.stop() }
                if let Some(r) = j.take() { self.said = match r { Ok(_) => "checked".into(), Err(e) => format!("{}: {}", e.code, e.message) } }
            }
            ui.label(format!("said {}", self.said));
        }
    }
    fn slow() -> Bench {
        let round = std::sync::atomic::AtomicUsize::new(0);
        let r = Recording::default().on("net", "found", move |_| Ok(match round.fetch_add(1, std::sync::atomic::Ordering::Relaxed) { 0 => json!(["TV"]), _ => json!(["TV", "Camera"]) })).on("net", "check", |_| Ok(json!({})));
        Bench::new(Module::new().area(Slow::default()), r.slow("net", "found").slow("net", "check"))
    }
    #[test]
    fn a_list_shows_what_was_read_before_while_new_values_come() {
        let mut t = slow();
        for _ in 0..30 { t.h.step() }
        assert!(t.sees("Looking for devices...") && !t.sees("TV"));
        t.answer("net", "found");
        assert!(t.sees("TV") && !t.names().iter().any(|n| n.starts_with("Read ")), "new: nothing to say about its age");
        t.world().ops.grow_old(std::time::Duration::from_secs(5 * 60 + 20));
        t.settle();
        assert!(t.sees("Read 5 min ago"));
        // Read again: the old list stays, with its age, until the new one is there.
        t.world().ops.refresh("net/found");
        t.settle();
        assert!(t.sees("TV") && !t.sees("Camera") && t.sees("Read 5 min ago, reading again"));
        t.answer("net", "found");
        assert!(t.sees("Camera") && !t.names().iter().any(|n| n.starts_with("Read ")));
        assert_eq!(t.calls("net", "found").len(), 2);
    }
    #[test]
    fn leaving_a_page_ends_its_reading_and_coming_back_reads_again() {
        let mut t = slow();
        t.settle();
        t.world().ops.leave("net/found");
        // Nobody looks: nothing is read, and it is no fault.
        assert_eq!(t.world().ops.answer("net", "found"), 0);
        t.settle();
        assert!(!t.sees("This could not be read"));
        t.answer("net", "found");
        assert!(t.sees("TV"));
    }
    #[test]
    fn a_stopped_job_says_so_once() {
        let mut t = slow();
        t.settle();
        t.answer("net", "found");
        t.click("Check");
        t.click("Stop");
        assert!(t.sees("said stopped: Stopped. What was done until then stays; everything is being read again.") && !t.sees("Stop"), "{:?}", t.names());
        assert!(!t.asked("net", "check"), "held back, so it never ran");
        t.click("Check");
        t.answer("net", "check");
        assert!(t.sees("said checked"));
    }

    #[test]
    fn times_follow_the_open_project() {
        let project = |clock: &str| { let clock = clock.to_string(); Recording::default().on("system", "project", move |_| Ok(json!({ "data": { "use_24hour_clock": clock, "scale": "CELSIUS", "timezone": "America/Chicago" } }))) };
        let ops = Ops::recorded(project("True"));
        crate::follow_house(&ops);
        assert_eq!(kit::when::secs(1_798_056_309).house().time(), "14:05");
        assert!(kit::when::house().celsius);
        // Something else changed: no reason to read it again. A setting of the project did: at once.
        ops.refresh("");
        crate::follow_house(&ops);
        assert_eq!(ops.asked().len(), 1);
        ops.run("system", "set_project", json!({ "field": "use_24hour_clock", "value": "true" }));
        crate::follow_house(&ops);
        assert_eq!(ops.asked().iter().filter(|a| a.1 == "project").count(), 2);
        // No system is open: nothing is asked, and nothing of the last house is left.
        let mut r = project("True");
        r.status = json!({ "state": "disconnected" });
        let ops = Ops::recorded(r);
        crate::follow_house(&ops);
        assert_eq!((kit::when::house(), ops.asked().len()), (Default::default(), 0));
    }
    #[test]
    fn the_buttons_learn_the_keys_of_the_commands() {
        let ctx = egui::Context::default();
        let on = Command::new("page.add", "Add Device...", Icon::Add).key(egui::Modifiers::NONE, egui::Key::F6);
        let off = Command::new("page.send", "Send", Icon::Add).key(egui::Modifiers::NONE, egui::Key::F7).only_if(false, "Nothing to send");
        let own = Command::new("page.delete", "Delete", Icon::Delete).shows_key("Del");
        crate::know_keys(&ctx, &[on, off, own], &[(egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::F2), "Media".into())]);
        assert_eq!(["Add device", "page.delete", "Send", "Go to Media"].map(|k| kit::keys::of(&ctx, k)), [Some("F6".to_string()), Some(kit::keys::shown(&ctx, "Del")), None, Some("F2".into())]);
    }
}

/// What is not whole in the window: beyond its edges, wider than the row of tools it stands in, or on top of its
/// neighbour in one row. The answer names it; empty is good.
pub fn cut_in<S>(h: &Harness<'_, S>) -> Vec<String> {
    use egui::accesskit::Role;
    let window = h.ctx.content_rect();
    let mut out: Vec<String> = kit::controls::cut(&h.ctx).iter().map(|(r, room)| format!("a row of tools reaches from {:.0} to {:.0}, it has {:.0} to {:.0}", r.left(), r.right(), room.left(), room.right())).collect();
    let all: Vec<(String, egui::Rect)> = h.root().children_recursive().filter_map(|n| {
        let k = n.accesskit_node();
        let pressed = k.raw_bounds().is_some() && matches!(k.role(), Role::Button | Role::Switch | Role::RadioButton | Role::Tab | Role::ComboBox | Role::TextInput | Role::SearchInput | Role::ColumnHeader);
        if !pressed { return None }
        let r = n.rect();
        // What is scrolled away above or below is no fault.
        (r.width() > 0.0 && r.top() < window.bottom() && r.bottom() > window.top()).then(|| (k.label().or(k.value()).unwrap_or_default(), r))
    }).collect();
    // The bar of a page that goes on lies on no text.
    fn texts(s: &egui::Shape, clip: egui::Rect, f: &mut impl FnMut(&egui::epaint::TextShape, egui::Rect)) { match s { egui::Shape::Text(t) => f(t, clip), egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, clip, f)), _ => {} } }
    for page in if h.ctx.memory(|m| m.top_modal_layer()).is_some() { vec![] } else { kit::scroll::goes_down(&h.ctx) } {
        let bar = page.with_min_x(page.right() - 5.0);
        for s in &h.output().shapes { texts(&s.shape, s.clip_rect, &mut |t, clip| { let r = t.visual_bounding_rect(); if !r.is_positive() { return } let r = r.intersect(clip); if r.is_positive() && page.expand(1.0).contains_rect(clip) && bar.intersects(r) { out.push(format!("\"{}\" lies under the bar at {:.0}, {:.0}", t.galley.text(), r.right(), r.top())) } }) }
    }
    // What goes sideways and has a bar for it is not cut off.
    let across = kit::scroll::goes_across(&h.ctx);
    let all: Vec<_> = all.into_iter().filter(|(_, r)| !across.iter().any(|a| a.y_range().contains(r.center().y) && r.right() > a.left())).collect();
    for (name, r) in &all { if r.right() > window.right() + 0.5 || r.left() < window.left() - 0.5 { out.push(format!("\"{name}\" reaches from {:.0} to {:.0}", r.left(), r.right())) } }
    // A window that is open lies on the page behind it, and that is right.
    let all = if h.ctx.memory(|m| m.top_modal_layer()).is_some() { vec![] } else { all };
    for (i, (a, r)) in all.iter().enumerate() { for (b, q) in &all[i + 1..] {
        let both = r.intersect(*q);
        if both.width() > 1.5 && (r.center().y - q.center().y).abs() < 2.0 && (r.height() - q.height()).abs() < 9.0 && !r.expand(1.0).contains_rect(*q) && !q.expand(1.0).contains_rect(*r) { out.push(format!("\"{a}\" and \"{b}\" lie on each other at {:.0}, {:.0}", both.left(), both.top())) }
    } }
    out
}
