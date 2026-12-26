//! Hands for a program outside: `--steps -` reads JSON lines from standard input, does each one with real input
//! events in the real window, waits until nothing runs any more, and answers with one JSON line on standard output.
//! The click-through test works the program with it (`tools/clickthrough.sh`); `pilot.rs` is the same for a fixed list of steps.
//!
//! `{"do":"click","x":10,"y":20}` (also `"button":"right"`, `"times":2`, `"keys":"Ctrl"`, `"aim"`: the id of what should be hit)
//! `move` `down` `up` (the same place), `{"do":"wheel","x":10,"y":20,"by":-300}` `{"do":"text","text":"den"}` `{"do":"key","key":"Ctrl+Z"}`
//! `{"do":"look"}`: everything on screen; `{"do":"log","since":12}` `{"do":"shot","file":"x.png"}` `{"do":"size","w":1100,"h":700}` `{"do":"wait","ms":500}`
//! Every step takes `"calm"` (ms without anything running before it counts as done, 350) and `"max"` (20000).
use area::log::{Filter, log};
use area::{Value, json};
use egui::{Context, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, ViewportCommand, accesskit, pos2, vec2};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// How long the last whole frame took, painting included (microseconds).
static SPENT: AtomicU32 = AtomicU32::new(0);
pub fn spent(seconds: Option<f32>) { SPENT.store((seconds.unwrap_or(0.0) * 1e6) as u32, Ordering::Relaxed) }

enum Do { Events(Vec<Event>), Window(ViewportCommand), Nothing }
struct Step {
    what: Value,
    queue: VecDeque<Do>,
    began: Instant,
    /// How many pictures were drawn since the last step was done: with nothing going on there should be none.
    drawn: u64,
    calm: Duration,
    max: Duration,
    /// Since when nothing runs.
    quiet: Option<Instant>,
    /// The first press, key or text went in here.
    acted: Option<Instant>,
    /// The picture before it, and what was on it.
    before: (Vec<egui::epaint::ClippedShape>, u64),
    /// Until the picture changed (ms), and whether the painting of that frame is in it.
    first: Option<(f32, bool)>,
    /// Until what is on screen (names, values, places) was different.
    changed: Option<f32>,
    aim: Option<u64>,
    hit: bool,
    shot: Option<std::sync::Mutex<Receiver<Result<(), String>>>>,
}
pub struct Hand { lines: std::sync::Mutex<Receiver<String>>, busy: Box<dyn Fn() -> usize + Send + Sync>, step: Option<Step>, at: Pos2, frame: (Instant, u32), over: bool, /** What the program copied last. */ clipboard: String, /** The last picture of the step before. */ done: u64, /** What asked for the pictures since then, and how often. */ why: std::collections::BTreeMap<String, u32> }

fn button(v: &Value) -> PointerButton { match v["button"].as_str() { Some("right") => PointerButton::Secondary, Some("middle") => PointerButton::Middle, _ => PointerButton::Primary } }
fn mods(s: &str) -> Modifiers { s.split('+').fold(Modifiers::NONE, |m, p| match p { "Ctrl" | "Cmd" => m | Modifiers::COMMAND | Modifiers::CTRL, "Shift" => m | Modifiers::SHIFT, "Alt" => m | Modifiers::ALT, _ => m }) }

impl Hand {
    /// `busy`: how many ops run now.
    pub fn new(ctx: &Context, busy: impl Fn() -> usize + Send + Sync + 'static) -> Hand {
        let (to, lines) = channel();
        let ctx = ctx.clone();
        // A line wakes the window; between two lines it sleeps as it always does.
        std::thread::spawn(move || {
            for l in std::io::stdin().lock().lines() { let Ok(l) = l else { break }; if !l.trim().is_empty() && to.send(l).is_err() { break } ctx.request_repaint() }
            drop(to);
            ctx.request_repaint();
        });
        Hand { lines: std::sync::Mutex::new(lines), busy: Box::new(busy), step: None, at: Pos2::ZERO, frame: (Instant::now(), 0), over: false, clipboard: String::new(), done: 0, why: Default::default() }
    }
    fn begin(&mut self, line: &str) -> Result<Step, String> {
        let what: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let (n, s) = (|k: &str| what[k].as_f64(), |k: &str| what[k].as_str().unwrap_or(""));
        if let (Some(x), Some(y)) = (n("x"), n("y")) { self.at = pos2(x as f32, y as f32) }
        let (at, m) = (self.at, mods(s("keys")));
        let mut queue = VecDeque::new();
        let press = |pressed| Do::Events(vec![Event::PointerButton { pos: at, button: button(&what), pressed, modifiers: m }]);
        let hover = [Do::Events(vec![Event::PointerMoved(at)]), Do::Nothing];
        match s("do") {
            "click" => { queue.extend(hover); for _ in 0..what["times"].as_u64().unwrap_or(1) { queue.extend([press(true), press(false)]) } }
            "move" => queue.extend(hover),
            "down" => { queue.extend(hover); queue.push_back(press(true)) }
            "up" => { queue.extend(hover); queue.push_back(press(false)) }
            "wheel" => { queue.extend(hover); queue.push_back(Do::Events(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, n("by").unwrap_or(-300.0) as f32), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: m }])) }
            "text" => queue.push_back(Do::Events(vec![Event::Text(s("text").into())])),
            "key" => {
                let (k, m) = (s("key"), mods(s("key")));
                match k {
                    // What the window library makes of these keys, with the computer's own clipboard.
                    "Ctrl+C" => queue.push_back(Do::Window(ViewportCommand::RequestCopy)),
                    "Ctrl+X" => queue.push_back(Do::Window(ViewportCommand::RequestCut)),
                    "Ctrl+V" => queue.push_back(Do::Window(ViewportCommand::RequestPaste)),
                    _ => { let key = k.rsplit('+').next().and_then(Key::from_name).ok_or(format!("no key in \"{k}\""))?; if m.command && !m.shift && !m.alt && let Some(e) = match key { Key::C => Some(Event::Copy), Key::X => Some(Event::Cut), Key::V => Some(Event::Paste(self.clipboard.clone())), _ => None } { queue.push_back(Do::Events(vec![e])) } for pressed in [true, false] { queue.push_back(Do::Events(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: m }])) } }
                }
            }
            "size" => queue.push_back(Do::Window(ViewportCommand::InnerSize(vec2(n("w").unwrap_or(1440.0) as f32, n("h").unwrap_or(900.0) as f32)))),
            "look" | "log" | "wait" | "shot" => {}
            o => return Err(format!("unknown \"{o}\"")),
        }
        let ms = |k: &str, or: u64| Duration::from_millis(what[k].as_u64().unwrap_or(or));
        let still = matches!(s("do"), "look" | "log" | "shot");
        Ok(Step { calm: ms("calm", if still { 0 } else { 350 }).max(ms("ms", 0)), max: ms("max", 20_000), aim: what["aim"].as_u64(), what, queue, began: Instant::now(), drawn: 0, quiet: None, acted: None, before: Default::default(), first: None, changed: None, hit: false, shot: None })
    }
    fn say(v: Value) { let mut o = std::io::stdout().lock(); let _ = writeln!(o, "{v}"); let _ = o.flush(); }
}

impl egui::plugin::Plugin for Hand {
    fn debug_name(&self) -> &'static str { "hand" }
    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        // The real mouse stays out of it.
        input.events.retain(|e| !matches!(e, Event::PointerMoved(_) | Event::PointerButton { .. } | Event::PointerGone | Event::MouseWheel { .. }));
        input.focused = true;
        self.frame.0 = Instant::now();
        let Some(s) = &mut self.step else { return };
        let Some(d) = s.queue.pop_front() else { return };
        match d {
            Do::Nothing => {}
            Do::Window(c) => { s.acted.get_or_insert_with(Instant::now); ctx.send_viewport_cmd(c) }
            Do::Events(e) => {
                for e in &e { if let Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } = e { input.events.push(Event::ModifiersChanged(*modifiers)); } }
                if e.iter().any(|e| !matches!(e, Event::PointerMoved(_))) { s.acted.get_or_insert_with(Instant::now); }
                input.events.extend(e);
            }
        }
    }
    fn output_hook(&mut self, ctx: &Context, out: &mut FullOutput) {
        ctx.enable_accesskit();
        for c in &out.platform_output.commands { if let egui::OutputCommand::CopyText(t) = c { self.clipboard = t.clone() } }
        // How long the last frame painted after it was drawn: that belongs to the time until it could be seen.
        let painted = SPENT.load(Ordering::Relaxed).saturating_sub(self.frame.1) as f32 / 1000.0;
        self.frame.1 = self.frame.0.elapsed().as_micros() as u32;
        let now = Instant::now();
        let sign = out.platform_output.accesskit_update.as_ref().map_or(0, signature);
        if self.step.is_none() {
            for c in ctx.repaint_causes() { *self.why.entry(c.to_string()).or_default() += 1 }
            let next = self.lines.lock().unwrap().try_recv();
            match next {
                Ok(l) => match self.begin(&l) { Ok(mut s) => { s.before = (out.shapes.clone(), sign); s.drawn = ctx.cumulative_frame_nr().saturating_sub(self.done + 1); self.step = Some(s) } Err(e) => Self::say(json!({ "ok": false, "error": e })) },
                Err(std::sync::mpsc::TryRecvError::Disconnected) if !self.over => { self.over = true; ctx.send_viewport_cmd(ViewportCommand::Close) }
                Err(_) => {}
            }
            if self.step.is_some() { ctx.request_repaint() }
            return;
        }
        ctx.request_repaint();
        let running = (self.busy)();
        let s = self.step.as_mut().unwrap();
        match s.acted {
            // Before the press: this is the picture to compare with, and the pointer shows what it is over.
            None => { s.before = (out.shapes.clone(), sign); if let Some(aim) = s.aim { s.hit |= ctx.interaction_snapshot(|i| i.hovered.iter().any(|i| i.value() == aim)) } }
            Some(t) => {
                let ms = t.elapsed().as_secs_f32() * 1000.0;
                match &mut s.first { Some((ms, whole @ false)) => { *ms += painted; *whole = true } None if out.shapes != s.before.0 => s.first = Some((ms, false)), _ => {} }
                if s.changed.is_none() && sign != s.before.1 { s.changed = Some(ms) }
            }
        }
        if !s.queue.is_empty() { return }
        if running > 0 { s.quiet = None } else if s.quiet.is_none() { s.quiet = Some(now) }
        let calm = s.quiet.is_some_and(|q| now - q >= s.calm);
        if !calm && now - s.began < s.max { return }
        // The first frame has no list of what is on screen yet.
        if s.what["do"] == "look" && out.platform_output.accesskit_update.is_none() { return }
        // A picture is taken by the window, a frame later.
        if s.what["do"] == "shot" && s.shot.is_none() {
            let (to, got) = channel();
            let (path, c) = (std::path::PathBuf::from(s.what["file"].as_str().unwrap_or("shot.png")), ctx.clone());
            ctx.request_screenshot(move |img| { let _ = to.send(crate::pilot::save(&path, &img)); c.request_repaint(); });
            s.shot = Some(got.into());
            return;
        }
        let mut said = json!({ "ok": true, "quiet": calm, "running": running, "log": log().last(), "took": s.began.elapsed().as_millis() as u64, "drawn": s.drawn, "why": std::mem::take(&mut self.why) });
        if let Some(r) = &s.shot { match r.lock().unwrap().try_recv() { Ok(Ok(())) => {} Ok(Err(e)) => { said["ok"] = json!(false); said["error"] = json!(e) } Err(_) => return } }
        if s.aim.is_some() { said["hit"] = json!(s.hit) }
        if let Some((ms, _)) = s.first { said["first"] = json!(ms) }
        if let Some(ms) = s.changed { said["changed"] = json!(ms) }
        if s.what["do"] == "look" { said["frame"] = json!(SPENT.load(Ordering::Relaxed) as f32 / 1000.0); look(ctx, out, &mut said) }
        if s.what["do"] == "log" { said["entries"] = json!(log().find(&Filter { since: s.what["since"].as_u64().unwrap_or(0), ..Default::default() }, s.what["limit"].as_u64().unwrap_or(4000) as usize)) }
        Self::say(said);
        self.step = None;
        self.done = ctx.cumulative_frame_nr();
    }
}

fn name(n: &accesskit::Node) -> Option<&str> { n.label().or(n.value()).or(n.placeholder()).filter(|t| !t.is_empty()) }
/// A number that changes when something on screen gets another name, value, state or place.
fn signature(u: &accesskit::TreeUpdate) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    for (_, n) in &u.nodes {
        (n.role() as u8, n.label(), n.value(), n.is_disabled(), n.is_selected(), n.toggled().map(|t| t as u8)).hash(&mut h);
        if let Some(b) = n.bounds() { (b.x0 as i32, b.y0 as i32, b.x1 as i32, b.y1 as i32).hash(&mut h) }
    }
    h.finish()
}
/// Everything that has a name or can be worked: `id`, `role`, `name`, `value`, its place `at` [x, y, w, h], `in` (the entry
/// around it), its `level` in a tree, what of it is not covered (`see`: a point in it), and its states.
fn look(ctx: &Context, out: &FullOutput, said: &mut Value) {
    let Some(u) = &out.platform_output.accesskit_update else { said["seen"] = json!([]); return };
    let k = if u.nodes.iter().any(|(_, n)| n.transform().is_some()) { 1.0 } else { out.pixels_per_point };
    let by: HashMap<u64, &accesskit::Node> = u.nodes.iter().map(|(i, n)| (i.0, n)).collect();
    let mut parent: HashMap<u64, u64> = HashMap::new();
    for (i, n) in &u.nodes { for c in n.children() { parent.insert(c.0, i.0); } }
    type Spot = (egui::LayerId, egui::Rect, bool, bool);
    let spots: HashMap<u64, Spot> = ctx.viewport(|v| v.prev_pass.widgets.layers().flat_map(|(l, w)| w.iter().map(|w| (w.id.value(), (*l, w.interact_rect, w.enabled && w.sense.senses_click(), w.enabled && w.sense.senses_drag())))).collect());
    let mut seen = vec![];
    for (i, n) in &u.nodes {
        let spot = spots.get(&i.0);
        let works = spot.is_some_and(|s| s.2 || s.3);
        if name(n).is_none() && !works { continue }
        let b = n.bounds().map(|b| [b.x0, b.y0, b.x1 - b.x0, b.y1 - b.y0].map(|v| (v as f32 / k * 10.0).round() / 10.0)).unwrap_or_default();
        let mut around = parent.get(&i.0).copied();
        while let Some(p) = around && by.get(&p).is_none_or(|n| name(n).is_none()) { around = parent.get(&p).copied() }
        let mut e = json!({ "id": i.0, "role": format!("{:?}", n.role()), "name": name(n), "at": b });
        if let Some(v) = n.value().filter(|_| n.label().is_some()) { e["value"] = json!(v) }
        if let Some(p) = around { e["in"] = json!(p) }
        if n.is_disabled() { e["off"] = json!(true) }
        if let Some(t) = n.toggled() { e["on"] = json!(t == accesskit::Toggled::True) } else if let Some(t) = n.is_selected() { e["on"] = json!(t) }
        if let Some(o) = n.is_expanded() { e["open"] = json!(o) }
        if let Some(l) = n.level() { e["level"] = json!(l) }
        if u.focus == *i { e["focus"] = json!(true) }
        if let Some((layer, r, click, drag)) = spot {
            e["layer"] = json!(format!("{:?}", layer.order));
            if *click { e["click"] = json!(true) }
            if *drag { e["drag"] = json!(true) }
            // The middle of what is left of it, or another point when something lies over the middle.
            let free = |p: Pos2| ctx.layer_id_at(p) == Some(*layer);
            if r.is_positive() && let Some(p) = [(0.5, 0.5), (0.2, 0.5), (0.8, 0.5), (0.5, 0.2), (0.5, 0.8)].map(|(x, y)| pos2(r.left() + r.width() * x, r.top() + r.height() * y)).into_iter().find(|p| free(*p)) { e["see"] = json!([p.x, p.y]) }
        }
        seen.push(e);
    }
    said["seen"] = json!(seen);
    said["modal"] = json!(ctx.memory(|m| m.top_modal_layer().is_some()));
    said["popup"] = json!(egui::Popup::is_any_open(ctx));
    said["typing"] = json!(ctx.text_edit_focused());
}
