//! Works the real program by name, the way a person would: through its accessibility tree and
//! real input events. Used by `tools/app-shot.sh` and by the click-through test.
//!
//! Steps, separated by `;`:
//! `click:Name` `dclick:Name` `rclick:Name` `hover:Name` `click#2:Name` (the second with that name)
//! `at:x,y` `type:text` `key:Ctrl+Shift+Z` `drag:From>To` (`To@0.1` upper edge, `To@0.9` lower), `hold:` the same without letting go
//! `scroll:Name,-600` `wait:500` `shot:file.png` `expect:Name` `gone:Name`
use egui::{Context, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, accesskit, pos2, vec2};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Close without a question: a run by steps has nobody to answer it.
pub fn close_now(ctx: &Context) {
    ctx.data_mut(|d| { d.insert_temp(egui::Id::unique("shell.sure_to_close"), true); });
    ctx.send_viewport_cmd(egui::ViewportCommand::Close)
}

#[derive(Clone, Debug, PartialEq)]
enum Step { Click(PointerButton, u32, usize, String), Hover(usize, String), At(Pos2), Type(String), Key(Modifiers, Key), Drag(String, String, f32, bool), Scroll(String, f32), Wait(u64), Shot(PathBuf), Expect(String, bool) }

fn parse(s: &str) -> Result<Vec<Step>, String> {
    let mut out = vec![];
    for s in s.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (what, arg) = s.split_once(':').ok_or(format!("\"{s}\" has no \":\""))?;
        let (what, nth) = what.split_once('#').map_or((what, 0), |(w, n)| (w, n.parse::<usize>().unwrap_or(1).max(1) - 1));
        let arg = arg.trim().to_string();
        out.push(match what {
            "click" => Step::Click(PointerButton::Primary, 1, nth, arg),
            "dclick" => Step::Click(PointerButton::Primary, 2, nth, arg),
            "rclick" => Step::Click(PointerButton::Secondary, 1, nth, arg),
            "hover" => Step::Hover(nth, arg),
            "at" => { let (x, y) = arg.split_once(',').ok_or("at:x,y")?; Step::At(pos2(x.trim().parse().map_err(|_| "at:x,y")?, y.trim().parse().map_err(|_| "at:x,y")?)) }
            "type" => Step::Type(arg),
            "key" => {
                let (mut m, mut key) = (Modifiers::NONE, None);
                for p in arg.split('+') { match p { "Ctrl" | "Cmd" => m = m | Modifiers::COMMAND | Modifiers::CTRL, "Shift" => m |= Modifiers::SHIFT, "Alt" => m |= Modifiers::ALT, k => key = Key::from_name(k) } }
                Step::Key(m, key.ok_or(format!("no key in \"{arg}\""))?)
            }
            "drag" | "hold" => { let (a, b) = arg.split_once('>').ok_or("drag:From>To")?; let (b, part) = b.split_once('@').map_or((b, 0.5), |(b, p)| (b, p.parse().unwrap_or(0.5))); Step::Drag(a.trim().into(), b.trim().into(), part, what == "drag") }
            "scroll" => { let (a, b) = arg.rsplit_once(',').ok_or("scroll:Name,-600")?; Step::Scroll(a.trim().into(), b.trim().parse().map_err(|_| "scroll:Name,-600")?) }
            "wait" => Step::Wait(arg.parse().map_err(|_| "wait:milliseconds")?),
            "shot" => Step::Shot(arg.into()),
            "expect" => Step::Expect(arg, true),
            "gone" => Step::Expect(arg, false),
            _ => return Err(format!("unknown step \"{what}\"")),
        });
    }
    Ok(out)
}

#[derive(Default)]
struct State {
    steps: VecDeque<Step>,
    /// Events for the next frames, one list per frame.
    queue: VecDeque<Vec<Event>>,
    /// Everything on screen that has a name.
    seen: Vec<(String, Rect)>,
    /// The rows of trees and tables among them.
    rows: Vec<(String, Rect)>,
    quiet: Option<Instant>,
    waiting: Option<Instant>,
    step_started: Option<Instant>,
    shooting: bool,
    pointer: Pos2,
    /// What the program copied last.
    clipboard: String,
    failed: Option<String>,
    done: bool,
}
/// The hands and eyes. Add it to the window as a plugin.
pub struct Pilot { state: Arc<Mutex<State>>, busy: Box<dyn Fn() -> bool + Send + Sync>, timeout: Duration }

impl Pilot {
    /// `busy`: ops are running. Every step waits until nothing runs.
    pub fn new(steps: &str, busy: impl Fn() -> bool + Send + Sync + 'static) -> Result<Pilot, String> {
        Ok(Pilot { state: Arc::new(Mutex::new(State { steps: parse(steps)?.into(), ..Default::default() })), busy: Box::new(busy), timeout: Duration::from_secs(20) })
    }
    fn events(m: Modifiers, at: Pos2, button: PointerButton, times: u32) -> VecDeque<Vec<Event>> {
        let mut v = VecDeque::from([vec![Event::PointerMoved(at)], vec![]]);
        for _ in 0..times { for pressed in [true, false] { v.push_back(vec![Event::PointerButton { pos: at, button, pressed, modifiers: m }]) } }
        v
    }
}
fn find(seen: &[(String, Rect)], name: &str, nth: usize) -> Option<Rect> {
    seen.iter().filter(|(n, _)| n == name).nth(nth).or_else(|| seen.iter().filter(|(n, _)| n.to_lowercase().contains(&name.to_lowercase())).nth(nth)).map(|(_, r)| *r)
}
/// The one that is meant by a name.
fn best(seen: &[(String, Rect)], rows: &[(String, Rect)], modal: Option<Rect>, name: &str, nth: usize) -> Option<Rect> {
    let same: Vec<Rect> = seen.iter().filter(|(n, _)| n == name).map(|(_, r)| *r).collect();
    if nth > 0 || same.len() < 2 { return find(seen, name, nth) }
    if let Some(m) = modal && let Some(r) = same.iter().find(|r| m.contains(r.center())) { return Some(*r) }
    rows.iter().find(|(n, _)| n == name).map(|(_, r)| *r).or(Some(same[0]))
}

impl egui::plugin::Plugin for Pilot {
    fn debug_name(&self) -> &'static str { "pilot" }
    fn input_hook(&mut self, _: &Context, input: &mut RawInput) {
        // The real mouse stays out of it.
        input.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. } | Event::PointerGone | Event::MouseWheel { .. }));
        input.focused = true;
        if let Some(e) = self.state.lock().unwrap().queue.pop_front() {
            for e in &e { if let Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } = e { input.events.push(Event::ModifiersChanged(*modifiers)); } }
            input.events.extend(e);
        }
    }
    fn output_hook(&mut self, ctx: &Context, out: &mut FullOutput) {
        ctx.enable_accesskit();
        ctx.request_repaint_after(Duration::from_millis(16));
        let mut s = self.state.lock().unwrap();
        for c in &out.platform_output.commands { if let egui::OutputCommand::CopyText(t) = c { s.clipboard = t.clone() } }
        if let Some(u) = &out.platform_output.accesskit_update { s.seen = names(u, out.pixels_per_point, |_| true); s.rows = names(u, out.pixels_per_point, |r| matches!(r, accesskit::Role::TreeItem | accesskit::Role::Row)) }
        if s.done || s.shooting || !s.queue.is_empty() { return }
        // Loaded: nothing has run for a moment.
        let now = Instant::now();
        if (self.busy)() && !s.steps.is_empty() { s.quiet = None } else if s.quiet.is_none() { s.quiet = Some(now) }
        if s.quiet.is_none_or(|q| now - q < Duration::from_millis(350)) && s.step_started.is_none_or(|t| now - t < self.timeout) { s.step_started.get_or_insert(now); return }
        if s.waiting.is_some_and(|w| now < w) { return }
        s.waiting = None;
        let started = *s.step_started.get_or_insert(now);
        let Some(step) = s.steps.front().cloned() else { s.done = true; close_now(ctx); return };
        // Of several with one name: the one in the window that is open on top, else a row of a tree or list (its name may
        // stand in a title too). `#2` counts all of them.
        let modal = ctx.memory(|m| m.top_modal_layer().and_then(|l| m.area_rect(l.id)));
        let at = |s: &State, name: &str, nth: usize| best(&s.seen, &s.rows, modal, name, nth);
        // What is dragged is a row; the same name may also stand in a title.
        let row = |s: &State, name: &str| s.rows.iter().find(|(n, _)| n == name).map(|(_, r)| *r).or_else(|| find(&s.seen, name, 0));
        let missing = match &step {
            Step::Click(b, times, nth, name) => match at(&s, name, *nth) { Some(r) => { s.queue = Self::events(Modifiers::NONE, r.center(), *b, *times); s.pointer = r.center(); None } None => Some(name.clone()) },
            Step::Hover(nth, name) => match at(&s, name, *nth) { Some(r) => { s.queue.push_back(vec![Event::PointerMoved(r.center())]); s.pointer = r.center(); s.waiting = Some(now + Duration::from_millis(600)); None } None => Some(name.clone()) },
            Step::At(p) => { s.queue = Self::events(Modifiers::NONE, *p, PointerButton::Primary, 1); None }
            Step::Type(t) => { s.queue.push_back(vec![Event::Text(t.clone())]); None }
            Step::Key(m, k) => {
                // A window system sends these three as what they mean, not as keys.
                if m.command && !m.shift && !m.alt && let Some(e) = match k { Key::C => Some(Event::Copy), Key::X => Some(Event::Cut), Key::V => Some(Event::Paste(s.clipboard.clone())), _ => None } { s.queue.push_back(vec![e]) }
                for pressed in [true, false] { s.queue.push_back(vec![Event::Key { key: *k, physical_key: None, pressed, repeat: false, modifiers: *m }]) }
                s.queue.push_back(vec![Event::ModifiersChanged(Modifiers::NONE)]);
                None
            }
            Step::Scroll(name, by) => match at(&s, name, 0) { Some(r) => { s.queue.push_back(vec![Event::PointerMoved(r.center())]); s.queue.push_back(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, *by), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: Modifiers::NONE }]); s.waiting = Some(now + Duration::from_millis(400)); None } None => Some(name.clone()) },
            Step::Drag(a, b, part, drop) => match (row(&s, a), row(&s, b)) {
                (Some(ra), Some(rb)) => {
                    let (from, to) = (ra.center(), pos2(rb.center().x, rb.top() + rb.height() * part.clamp(0.03, 0.97)));
                    s.queue = VecDeque::from([vec![Event::PointerMoved(from)], vec![], vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]]);
                    for i in 1..=12 { s.queue.push_back(vec![Event::PointerMoved(from.lerp(to, i as f32 / 12.0))]) }
                    s.queue.push_back(vec![Event::PointerMoved(to)]);
                    if *drop { s.queue.push_back(vec![Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]) }
                    None
                }
                (None, _) => Some(a.clone()), _ => Some(b.clone()),
            },
            Step::Wait(ms) => { s.waiting = Some(now + Duration::from_millis(*ms)); None }
            Step::Expect(name, want) => (at(&s, name, 0).is_some() != *want).then(|| name.clone()),
            Step::Shot(path) => {
                s.shooting = true;
                let (path, st, c) = (path.clone(), self.state.clone(), ctx.clone());
                ctx.request_screenshot(move |img| {
                    let r = save(&path, &img);
                    let mut s = st.lock().unwrap();
                    s.shooting = false;
                    if let Err(e) = r { s.failed = Some(format!("{}: {e}", path.display())) } else { println!("saved {} ({} x {})", path.display(), img.resolution()[0], img.resolution()[1]) }
                    c.request_repaint();
                });
                None
            }
        };
        if let Some(name) = missing {
            // It may still be on its way.
            if now - started < Duration::from_secs(4) { return }
            let have: Vec<&str> = s.seen.iter().map(|(n, _)| n.as_str()).take(120).collect();
            eprintln!("step {step:?} failed: \"{name}\". On screen: {}", have.join(" | "));
            s.failed = Some(name);
            // Later pictures are still useful; later clicks are not.
            s.steps.retain(|s| matches!(s, Step::Shot(_)));
            if !matches!(step, Step::Shot(_)) && s.steps.is_empty() { s.done = true; drop(s); FAILED.store(true, std::sync::atomic::Ordering::Relaxed); close_now(ctx); return }
            FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
        } else { s.steps.pop_front(); }
        s.step_started = None;
        s.quiet = None;
    }
}
static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// A step did not find what it looked for.
pub fn failed() -> bool { FAILED.load(std::sync::atomic::Ordering::Relaxed) }

/// Name and place of everything in the accessibility tree.
fn names(u: &accesskit::TreeUpdate, scale: f32, want: impl Fn(accesskit::Role) -> bool) -> Vec<(String, Rect)> {
    let k = if u.nodes.iter().any(|(_, n)| n.transform().is_some()) { 1.0 } else { scale };
    // The name in front of a control is not the control: a click there would go beside it.
    let front = |n: &accesskit::Node| n.author_id() == Some(kit::controls::ROW) && u.nodes.iter().any(|(_, o)| o.author_id().is_none() && o.label() == n.label());
    u.nodes.iter().filter(|(_, n)| want(n.role()) && !front(n)).filter_map(|(_, n)| {
        let name = n.label().or(n.value()).or(n.placeholder())?;
        let b = n.bounds()?;
        Some((name.to_string(), Rect::from_min_max(pos2(b.x0 as f32 / k, b.y0 as f32 / k), pos2(b.x1 as f32 / k, b.y1 as f32 / k))))
    }).filter(|(n, r)| !n.is_empty() && r.is_positive()).collect()
}
pub(crate) fn save(path: &std::path::Path, img: &egui::ColorImage) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), img.resolution()[0] as u32, img.resolution()[1] as u32);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = img.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
    e.write_header().and_then(|mut w| w.write_image_data(&data)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_steps() {
        let s = parse("click:Kitchen; rclick#2:Light 1; key:Ctrl+Shift+Z; drag:A>B@0.1; wait:20; shot:/x.png").unwrap();
        assert_eq!(s.len(), 6);
        assert_eq!(s[1], Step::Click(PointerButton::Secondary, 1, 1, "Light 1".into()));
        assert_eq!(s[3], Step::Drag("A".into(), "B".into(), 0.1, true));
        assert!(parse("fly:away").is_err());
    }
    #[test]
    fn of_two_with_one_name_the_right_one_is_meant() {
        let r = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(10.0, 10.0));
        let seen = vec![("Den".to_string(), r(0.0, 0.0)), ("Den".into(), r(50.0, 50.0)), ("Cancel".into(), r(5.0, 90.0)), ("Cancel".into(), r(60.0, 60.0))];
        let rows = vec![("Den".to_string(), r(50.0, 50.0))];
        let window = Rect::from_min_size(pos2(40.0, 40.0), vec2(40.0, 40.0));
        assert_eq!(best(&seen, &rows, None, "Den", 0), Some(r(50.0, 50.0)), "the row, not the title");
        assert_eq!(best(&seen, &rows, None, "Den", 1), Some(r(50.0, 50.0)));
        assert_eq!((best(&seen, &[], Some(window), "Cancel", 0), best(&seen, &[], None, "Cancel", 0)), (Some(r(60.0, 60.0)), Some(r(5.0, 90.0))));
    }
}
