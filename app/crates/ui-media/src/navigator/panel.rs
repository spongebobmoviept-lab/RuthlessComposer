//! What works one device, whatever its room does. It builds itself from two lists that every driver has: the commands it
//! takes (`programming/actions`) and what it says about itself (`tools/variables`), so a driver nobody has seen yet gets
//! its panel too. What is known gets its own place: the grid of a matrix, the levels of each output and input, power,
//! inputs, channels, the arrow keys, playing, numbers. Everything else stands below, with a form where a value is needed.
//!
//! What is pressed goes to the device itself (`programming/press`), one after the other. The room is never asked.
use super::Want;
use super::control::{grave, plain};
use area::{Cx, Jobs, LiveEvent, Value, json};
use egui::{Align2, CornerRadius, Grid, Response, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use kit::controls::{self, Tone};
use kit::theme::small;
use kit::{Icon, colors, pickers, sizes, states};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use ui_script::value::{self, Choice, Field};

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Offers { actions: Vec<Offer> }
/// One command of the device or of its driver.
#[derive(Default, Clone, Deserialize)]
#[serde(default)]
pub(super) struct Offer { pub key: String, pub label: String, pub group: String, pub kind: String, pub device: i64, pub fields: Vec<Field>, pub disabled: Option<String> }
impl Offer {
    /// The command itself: `px:SET_SPEED:1` is `SET_SPEED`.
    fn word(&self) -> &str { let k = self.key.split_once(':').map_or(self.key.as_str(), |k| k.1); if self.own() { k } else { k.split(':').next().unwrap_or(k) } }
    /// Made up by who wrote the driver, not one of its kind.
    fn own(&self) -> bool { self.key.starts_with("dw:") }
    fn field(&self, name: &str) -> Option<&Field> { self.fields.iter().find(|f| f.name == name) }
    /// "Set Eco: Set the air conditioner to [Eco]" is "Set Eco".
    fn name(&self) -> String {
        let l = if self.own() { self.key.trim_start_matches("dw:") } else if self.label.is_empty() { self.word() } else { &self.label };
        if l.chars().any(char::is_lowercase) && !l.contains('_') { l.to_string() } else { plain(l) }
    }
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Vars { variables: Vec<Var> }
#[derive(Default, Clone, Deserialize)]
#[serde(default)]
struct Var { device_id: i64, variable_id: i64, name: String, value: Value, type_name: String, hidden: bool }

fn text(v: &Value) -> String { match v { Value::Null => String::new(), Value::String(s) => s.trim().to_string(), v => v.to_string() } }
fn yes(v: &str) -> Option<bool> { match v.to_ascii_lowercase().as_str() { "1" | "true" | "on" | "yes" => Some(true), "0" | "false" | "off" | "no" => Some(false), _ => None } }

/// What was pressed, on its way to the device.
#[derive(Clone, Debug)]
pub struct Send { device: i64, key: String, values: Value, text: String, sure: bool }
impl Send {
    fn job(&self, cx: &Cx) -> area::Job {
        // A key that its driver does not list goes by its name.
        if let Some(c) = self.key.strip_prefix("raw:") { return cx.run("tools", "device_command", json!({ "device_id": self.device, "command": c, "confirm": true })) }
        let mut a = json!({ "device": self.device, "key": self.key, "values": self.values });
        if self.sure { a["confirm"] = json!(true) }
        cx.run("programming", "press", a)
    }
}

#[derive(Default)]
pub struct Panel {
    id: i64,
    queue: VecDeque<Send>,
    jobs: Jobs<Send>,
    /// What went last, and what the controller did not take.
    last: Option<(String, Option<String>)>,
    list: Option<Arc<Vars>>,
    /// What changed since the list was read.
    said: HashMap<(i64, i64), (String, Instant)>,
    /// The values typed for a command.
    forms: HashMap<String, Value>,
    /// The level under the finger, and the ones that were sent and not confirmed yet.
    moving: Option<(String, f64)>,
    sent: HashMap<String, (f64, Instant)>,
    /// How long a button is held: when it went last.
    held: Option<(egui::Id, Instant)>,
    /// What is connected to each input and output, by the number of the connection.
    wired: HashMap<String, String>,
    /// How wide the window should be: a matrix needs more than a remote.
    pub need: f32,
    all_values: bool,
    more: bool,
    find: String,
    /// When the last press was. A page can be drawn twice for one frame, and that is still the same press.
    frame: Option<u64>,
    /// The values are read once more a moment after the last press: not everything is told by itself.
    again: Option<Instant>,
}

/// The two lists while they are drawn, and what of them has its place already.
struct Known<'a> { d: i64, offers: &'a [Offer], vars: Vec<(Var, String)>, used: RefCell<HashSet<String>>, shown: RefCell<HashSet<(i64, i64)>> }
impl Known<'_> {
    fn find(&self, word: &str) -> Option<&Offer> {
        self.offers.iter().filter(|o| !o.own() && o.word() == word && o.key.matches(':').count() < 2).max_by_key(|o| o.device == self.d)
    }
    fn has(&self, word: &str) -> bool { self.find(word).is_some_and(|o| o.disabled.is_none()) }
    /// The same, and it has its place now.
    fn take(&self, word: &str) -> Option<&Offer> { let o = self.find(word)?; self.used.borrow_mut().insert(id_of(o)); o.disabled.is_none().then_some(o) }
    fn put(&self, words: &[&str]) { for w in words { let _ = self.take(w); } }
    /// The value of the first variable with one of these names.
    fn now(&self, names: &[String]) -> Option<String> {
        let (v, now) = names.iter().find_map(|n| self.vars.iter().filter(|v| v.0.name.eq_ignore_ascii_case(n)).max_by_key(|v| v.0.device_id == self.d))?;
        self.shown.borrow_mut().insert((v.device_id, v.variable_id));
        (!now.is_empty()).then(|| now.clone())
    }
    /// The variable a command sets, by its name: "Set Fan Speed" and `FAN_SPEED`, `SET_SPEED` and `CURRENT_SPEED`.
    fn set_by(&self, o: &Offer) -> Option<String> {
        let w = o.word().to_ascii_uppercase().replace([' ', '-'], "_");
        let w = w.strip_prefix("SET_").unwrap_or(&w).trim_end_matches("_LEVEL").trim_matches('_').to_string();
        if w.len() < 2 { return None }
        let near = [w.clone(), format!("{w}_LEVEL"), format!("CURRENT_{w}"), format!("CURRENT_{w}_LEVEL"), format!("{w}_STATE"), format!("{w}_TEXT")];
        self.now(&near)
    }
}
fn id_of(o: &Offer) -> String { format!("{} {}", o.device, o.key) }
/// On, off and loud of every device that says so, for a list of them.
#[derive(Default)]
pub struct States { read: [Option<Arc<Vars>>; 2], now: HashMap<(i64, i64), (i64, bool, String)> }
impl States {
    pub fn follow(&mut self, cx: &Cx) {
        for (n, text_of) in ["POWER_STATE", "VOLUME_LEVEL"].into_iter().enumerate() {
            let Some(v) = cx.ops.read::<Vars>("tools", "variables", json!({ "text": text_of })).value else { continue };
            if self.read[n].as_ref().is_some_and(|r| Arc::ptr_eq(r, &v)) { continue }
            for x in &v.variables {
                let power = x.name.eq_ignore_ascii_case("POWER_STATE");
                // Of an amplifier with many outputs no single level says how loud it is.
                if power || ["CURRENT_VOLUME_LEVEL", "VOLUME_LEVEL"].iter().any(|w| x.name.eq_ignore_ascii_case(w)) { self.now.insert((x.device_id, x.variable_id), (x.device_id, power, text(&x.value))); }
            }
            self.read[n] = Some(v);
        }
    }
    pub fn hear(&mut self, e: &LiveEvent) {
        let id = |k: &str| e.data[k].as_i64().or_else(|| e.data[k].as_str()?.trim().parse().ok());
        if let (Some(d), Some(v), Some(now)) = (id("iddevice"), id("idvariable"), e.data.get("value").filter(|v| !v.is_null())) && let Some(x) = self.now.get_mut(&(d, v)) { x.2 = text(now) }
    }
    pub fn now(&self, id: i64) -> Option<String> {
        let of = |power: bool| self.now.values().find(|x| x.0 == id && x.1 == power && !x.2.is_empty()).map(|x| x.2.clone());
        let on = yes(&of(true)?)?;
        Some(match of(false) { Some(v) if on => format!("On, volume {v}"), _ => if on { "On" } else { "Off" }.into() })
    }
}
/// What the driver page knows about the connections of a device.
#[derive(serde::Deserialize, Default, Debug)]
#[serde(default)]
struct Wires { bindings: Vec<Wire> }
#[derive(serde::Deserialize, Default, Debug)]
#[serde(default)]
struct Wire { binding_id: i64, bound: Vec<Bound> }
#[derive(serde::Deserialize, Default, Debug)]
#[serde(default)]
struct Bound { device_name: String }
impl Wires {
    /// By the number of the connection, which is also the number an input or output has in a command. An output without a
    /// cable to a device is named after the room that listens to it: `7001` is the room of output `4001`.
    fn names(&self) -> HashMap<String, String> {
        let on = |id: i64| {
            let mut l: Vec<&str> = self.bindings.iter().filter(|b| b.binding_id == id).flat_map(|b| &b.bound).map(|b| b.device_name.trim()).filter(|n| !n.is_empty()).collect();
            l.dedup();
            (!l.is_empty()).then(|| l.join(", "))
        };
        self.bindings.iter().filter_map(|b| Some((b.binding_id.to_string(), on(b.binding_id).or_else(|| if matches!(b.binding_id, 2000..3000 | 4000..5000) { on(7000 + b.binding_id % 1000) } else { None })?))).collect()
    }
}
/// The names a level or a source can have for one output. Output 4000 is called `01`; a receiver uses the name of its zone.
fn names(out: Option<&Choice>, what: &str) -> Vec<String> {
    let Some(o) = out else { return vec![format!("CURRENT_{what}"), what.to_string(), format!("OUTPUT_01_{what}")] };
    let n = text(&o.value).parse::<i64>().unwrap_or(0);
    let two = format!("{:02}", n % 1000 + 1);
    if what == "INPUT" {
        let (first, second) = if n < 3000 { ("VIDEO", "AUDIO") } else { ("AUDIO", "VIDEO") };
        return vec![format!("{first}_OUTPUT_{two}_INPUT"), format!("{second}_OUTPUT_{two}_INPUT"), format!("CURRENT_OUTPUT_-{}_INPUT", o.label), format!("OUTPUT_{two}_INPUT")]
    }
    vec![format!("OUTPUT_{two}_{what}"), format!("CURRENT_-{}_{what}", o.label)]
}
/// "Audio Input 1" is "Audio 1" at the head of a column that says it is an input.
fn short(label: &str) -> String {
    let t = label.split_whitespace().filter(|w| !matches!(w.to_ascii_lowercase().as_str(), "input" | "output" | "in" | "out")).collect::<Vec<_>>().join(" ");
    if t.is_empty() { label.to_string() } else { t }
}
/// A value as a person says it.
fn shown(name: &str, kind: &str, now: &str) -> String {
    let n = name.to_ascii_uppercase();
    if now.is_empty() { return "-".into() }
    if kind == "Boolean" && let Some(on) = yes(now) {
        let has = |l: &[&str]| l.iter().any(|w| n.contains(w));
        let (a, b) = if has(&["LOCKED"]) { ("Locked", "Unlocked") } else if has(&["OPEN"]) { ("Open", "Closed") } else if has(&["CLOSED"]) { ("Closed", "Open") } else if has(&["FLOW"]) { ("Flowing", "Not flowing") }
            else if has(&["POWER", "IS_ON", "STATE", "MUTE", "ECO", "TURBO", "DISPLAY", "PUMP", "HEATER"]) { ("On", "Off") } else { ("Yes", "No") };
        return if on { a } else { b }.into();
    }
    now.lines().next().unwrap_or("").to_string()
}

/// The keys of a remote, where a hand looks for them. `None`: an empty place.
const PAD: [[Option<(&str, &str, Icon)>; 3]; 3] = [
    [Some(("MENU", "Menu", Icon::Menu)), Some(("UP", "Up", Icon::Up)), Some(("INFO", "Info", Icon::Info))],
    [Some(("LEFT", "Left", Icon::Left)), Some(("ENTER", "OK", Icon::None)), Some(("RIGHT", "Right", Icon::Right))],
    [Some(("CANCEL", "Back", Icon::Undo)), Some(("DOWN", "Down", Icon::Down)), Some(("GUIDE", "Guide", Icon::List))],
];
const PLAYING: [(&str, &str, Icon); 8] = [("SKIP_REV", "Previous", Icon::Previous), ("SCAN_REV", "Rewind", Icon::Rewind), ("PLAY", "Play", Icon::Play), ("PAUSE", "Pause", Icon::Pause), ("STOP", "Stop", Icon::Stop), ("SCAN_FWD", "Fast forward", Icon::FastForward), ("SKIP_FWD", "Next", Icon::Next), ("RECORD", "Record", Icon::Record)];
/// What can be set for an output, how it is stepped, and what its value is called.
const LEVELS: [(&str, &str, &str, &str); 4] = [("Volume", "SET_VOLUME_LEVEL", "VOL", "VOLUME_LEVEL"), ("Bass", "SET_BASS_LEVEL", "BASS", "BASS_LEVEL"), ("Treble", "SET_TREBLE_LEVEL", "TREBLE", "TREBLE_LEVEL"), ("Balance", "SET_BALANCE", "BALANCE", "BALANCE_LEVEL")];
/// On, off and toggle of an output, and what its value is called.
const SWITCHES: [(&str, &str); 2] = [("Mute", "MUTE"), ("Loudness", "LOUDNESS")];

impl Panel {
    /// Another device: nothing of the one before is left, but what was pressed still goes.
    fn begin(&mut self, id: i64) { let (queue, jobs) = (std::mem::take(&mut self.queue), std::mem::take(&mut self.jobs)); *self = Panel { id, queue, jobs, ..Default::default() } }
    pub fn send(&mut self, s: Send) {
        // A level that was moved again before the last one went: only the newest counts.
        if let Some(l) = self.queue.back_mut() && l.device == s.device && l.key == s.key && l.values != s.values && s.values.get("LEVEL").is_some() && l.values["OUTPUT"] == s.values["OUTPUT"] && l.values["INPUT"] == s.values["INPUT"] { *l = s; return }
        self.queue.push_back(s)
    }
    /// Called in every frame, also while no panel is on screen.
    pub fn work(&mut self, cx: &mut Cx) {
        for (s, r) in self.jobs.done() {
            self.last = Some(match r { Ok(_) => (s.text, None), Err(e) => { self.sent.clear(); self.queue.clear(); (s.text, Some(e.message)) } });
            self.again = Some(Instant::now() + Duration::from_millis(1500));
            cx.ctx.request_repaint_after(Duration::from_millis(1550));
        }
        if !self.jobs.any() && let Some(s) = self.queue.pop_front() { let job = s.job(cx); self.jobs.start(s, job); }
        if !self.jobs.any() && self.again.is_some_and(|t| Instant::now() >= t) { self.again = None; cx.ops.refresh("tools/variables") }
    }
    pub fn hear(&mut self, e: &LiveEvent) {
        if self.id == 0 { return }
        let id = |k: &str| e.data[k].as_i64().or_else(|| e.data[k].as_str()?.trim().parse().ok());
        let (Some(d), Some(v), Some(now)) = (id("iddevice"), id("idvariable"), e.data.get("value").filter(|v| !v.is_null())) else { return };
        if self.list.as_ref().is_some_and(|l| l.variables.iter().any(|x| x.device_id == d && x.variable_id == v)) { self.said.insert((d, v), (text(now), Instant::now())); }
    }

    /// Draw it. `apart`: the usual things of its kind stand above already, so only what its driver adds is open from the
    /// start. False when it has no command at all: then it can only be played in a room.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, id: i64, whose: Option<i64>, kind: &str, apart: bool, locked: bool, wants: &mut Vec<Want>) -> bool {
        if self.id != id { self.begin(id); cx.ops.refresh("tools/variables") }
        let vars = cx.ops.read::<Vars>("tools", "variables", json!({ "device": id }));
        if let Some(v) = &vars.value && !self.list.as_ref().is_some_and(|l| Arc::ptr_eq(l, v)) {
            self.list = Some(v.clone());
            // What came while it was read can be newer than the list.
            self.said.retain(|_, s| s.1.elapsed() < Duration::from_secs(20));
        }
        let Some(all) = cx.ops.read::<Offers>("programming", "actions", json!({ "id": id })).show(ui, cx.ops, "Reading what it takes...") else { return true };
        // A driver with several devices in it keeps its own commands to itself: they stand in each of them.
        let own = self.list.as_ref().and_then(|l| l.variables.iter().map(|v| v.device_id).min()).into_iter().chain(whose).filter(|d| *d > 0 && *d < id).min();
        let more = own.filter(|_| !all.actions.iter().any(Offer::own)).and_then(|d| cx.ops.read::<Offers>("programming", "actions", json!({ "id": d })).value.map(|o| (d, o)));
        let more: Vec<Offer> = more.iter().flat_map(|(d, o)| o.actions.iter().filter(|a| a.own()).map(|a| { let mut a = a.clone(); if a.device == 0 { a.device = *d } a })).collect();
        let offers: Vec<Offer> = all.actions.iter().chain(&more).filter(|a| a.kind == "command").map(|a| {
            let mut a = a.clone();
            if a.device == 0 { a.device = id }
            // "Leave it to the device" is an answer in programming. Here a person looks at the real outputs.
            for f in a.fields.iter_mut().filter(|f| f.name == "OUTPUT" && f.options.len() > 1) { f.options.retain(|o| o.label != "Leave it to the device") }
            a
        }).collect();
        // Only what has inputs to choose from is asked what is connected to them.
        self.need = 640.0;
        if offers.iter().any(|o| o.word() == "SET_INPUT") {
            if let Some(w) = cx.ops.read::<Wires>("drivers", "device", json!({ "id": id })).value { self.wired = w.names() }
        }
        // A receiver has a tuner and more in it, each with its own line in the tree: only the parts this panel works.
        let parts: HashSet<i64> = offers.iter().map(|o| o.device).chain([id]).collect();
        let list = self.list.clone();
        let family: Vec<&Var> = list.iter().flat_map(|l| &l.variables).collect();
        let tops: HashSet<i64> = family.iter().map(|v| v.device_id).collect();
        // The driver itself, which stands before its parts.
        let driver = tops.iter().min().copied();
        let now = |v: &Var| self.said.get(&(v.device_id, v.variable_id)).map(|s| s.0.clone()).unwrap_or_else(|| text(&v.value));
        let k = Known { d: id, vars: family.iter().filter(|v| parts.contains(&v.device_id) || Some(v.device_id) == driver).map(|v| ((*v).clone(), now(v))).collect(), offers: &offers, used: Default::default(), shown: Default::default() };
        let mut go = Vec::new();
        self.told(ui, locked);
        ui.add_enabled_ui(!locked, |ui| {
            if !apart {
                self.power(ui, &k, &mut go);
                self.matrix(ui, &k, &mut go);
                self.outputs(ui, &k, &mut go);
                self.gains(ui, &k, &mut go);
                self.channel(ui, &k, &mut go);
                self.keys(ui, &k, kind, &mut go);
            }
            self.rest(ui, cx, &k, apart, &mut go);
        });
        self.values(ui, &k);
        let frame = ui.ctx().cumulative_frame_nr();
        if !go.is_empty() && self.frame.replace(frame) == Some(frame) { go.clear() }
        for s in go {
            let command = s.key.split_once(':').map_or(s.key.as_str(), |x| x.1).to_string();
            if grave(kind, &command) { wants.push(Want::Sure { title: s.text.clone(), text: format!("Send \"{}\" now?", s.text), yes: "Send".into(), then: Box::new(Want::Send(Send { sure: true, ..s })) }) } else { self.send(s) }
        }
        !offers.is_empty()
    }

    /// What is connected to an input or output.
    fn on(&self, c: &Choice) -> &str { self.wired.get(&text(&c.value)).map_or("", |s| s) }
    /// What went last, in one line that is always there, so nothing jumps.
    fn told(&mut self, ui: &mut Ui, locked: bool) {
        if locked { return }
        if let Some((what, Some(why))) = &self.last { states::note(ui, Icon::Warning, &format!("{what}: {why}")); return }
        ui.horizontal(|ui| {
            let going = self.jobs.any() || !self.queue.is_empty();
            controls::hint(ui, &match &self.last { _ if going => "Sending...".to_string(), Some((what, _)) => format!("Sent: {what}"), None => "These buttons go straight to this device, whatever its room does.".into() });
        });
    }
    fn press(&self, o: &Offer, values: Value, text: impl Into<String>) -> Send { Send { device: o.device, key: o.key.clone(), values, text: text.into(), sure: false } }
    /// Pressed, or held for a while: then it goes again and again, never faster than the device takes it.
    fn held(&mut self, r: &Response) -> bool {
        if r.clicked() { return !matches!(self.held.take(), Some((id, _)) if id == r.id) }
        if !r.is_pointer_button_down_on() { return false }
        let long = r.ctx.input(|i| i.pointer.press_start_time().is_some_and(|t| i.time - t > 0.5));
        r.ctx.request_repaint_after(Duration::from_millis(60));
        if !long || !self.queue.is_empty() || self.jobs.any() || self.held.is_some_and(|h| h.0 == r.id && h.1.elapsed() < Duration::from_millis(150)) { return false }
        self.held = Some((r.id, Instant::now()));
        true
    }

    /// A level, sent when it is let go. `now`: what the device says, if it does.
    fn level(&mut self, ui: &mut Ui, id: &str, name: &str, now: Option<f64>, range: (f64, f64), width: f32) -> Option<f64> {
        let (lo, hi) = range;
        // What was sent stands until the device says so, or did not for a while.
        if self.sent.get(id).is_some_and(|s| now.is_some_and(|n| (n - s.0).abs() < 0.5) || (now.is_some() && s.1.elapsed() > Duration::from_secs(5))) { self.sent.remove(id); }
        let at = self.moving.as_ref().filter(|m| m.0 == id).map(|m| m.1).or_else(|| self.sent.get(id).map(|s| s.0)).or(now);
        let mut v = at.unwrap_or(lo).clamp(lo, hi);
        let r = ui.scope(|ui| { ui.spacing_mut().slider_width = width; controls::named(controls::slider(ui, egui::Slider::new(&mut v, lo..=hi).step_by(1.0).show_value(false)), name) }).inner;
        ui.add_sized(vec2(26.0, sizes().control), egui::Label::new(RichText::new(at.map_or("-".into(), |a| format!("{a:.0}"))).font(small()).color(if at.is_some() { colors().text } else { colors().faint }))).on_hover_text(if at.is_some() { name } else { "The device does not say how it is" });
        if r.changed() { self.moving = Some((id.into(), v)) }
        if r.dragged() || r.is_pointer_button_down_on() { return None }
        let (_, v) = self.moving.take_if(|m| m.0 == id)?;
        self.sent.insert(id.into(), (v, Instant::now()));
        ui.ctx().request_repaint_after(Duration::from_millis(5100));
        Some(v)
    }

    fn power(&mut self, ui: &mut Ui, k: &Known, go: &mut Vec<Send>) {
        let words = [("ON", "On"), ("OFF", "Off"), ("TOGGLE", "Toggle"), ("POWER_TOGGLE", "Toggle")];
        if !words.iter().any(|w| k.has(w.0)) { return }
        let on = k.now(&["POWER_STATE".into(), "IS_ON".into(), "STATE".into()]).and_then(|v| yes(&v));
        controls::row(ui, "Power", |ui| {
            for (w, name) in words {
                let Some(o) = k.take(w) else { continue };
                let lit = (w == "ON" && on == Some(true)) || (w == "OFF" && on == Some(false));
                if controls::button_with(ui, if w == "TOGGLE" { Icon::None } else { Icon::Power }, name, if lit { Tone::Primary } else { Tone::Normal }, true, "").clicked() { go.push(self.press(o, json!({}), name)) }
            }
            if let Some(on) = on { controls::hint(ui, if on { "It is on" } else { "It is off" }); }
        });
    }

    /// Every input against every output.
    fn matrix(&mut self, ui: &mut Ui, k: &Known, go: &mut Vec<Send>) {
        let Some(set) = k.take("SET_INPUT") else { return };
        let Some(ins) = set.field("INPUT").map(|f| &f.options).filter(|o| !o.is_empty()) else { return };
        let next = k.take("INPUT_TOGGLE");
        let Some(outs) = set.field("OUTPUT").map(|f| &f.options).filter(|o| !o.is_empty()) else {
            // A TV: one screen.
            let now = k.now(&names(None, "INPUT"));
            controls::row(ui, "Input", |ui| {
                let mut at = ins.iter().position(|i| Some(text(&i.value)) == now).map(|i| i as i64);
                let items: Vec<pickers::Item> = ins.iter().enumerate().map(|(i, c)| pickers::Item::new(i as i64, plain(&c.label), self.on(c), Icon::None)).collect();
                if pickers::pick(ui, "Input", &mut at, &items, "Choose an input", 260.0) && let Some(c) = at.and_then(|i| ins.get(i as usize)) { go.push(self.press(set, json!({ "INPUT": c.value }), format!("Input {}", plain(&c.label)))) }
                if let Some(o) = next && controls::button(ui, Icon::None, "Next input").clicked() { go.push(self.press(o, json!({}), "Next input")) }
            });
            return;
        };
        let off = k.take("DISCONNECT_OUTPUT");
        self.need = 1130.0;
        controls::card(ui, "Which input goes to which output", |ui| {
            let c = colors();
            if ins.len() > 24 {
                for o in outs {
                    let now = k.now(&names(Some(o), "INPUT"));
                    controls::row(ui, &o.label, |ui| {
                        let mut at = ins.iter().position(|i| Some(text(&i.value)) == now).map(|i| i as i64);
                        let items: Vec<pickers::Item> = ins.iter().enumerate().map(|(i, c)| pickers::Item::new(i as i64, c.label.clone(), self.on(c), Icon::None)).collect();
                        if pickers::pick(ui, &format!("Input of {}", o.label), &mut at, &items, "Nothing", 260.0) && let Some(c) = at.and_then(|i| ins.get(i as usize)) { go.push(self.press(set, json!({ "INPUT": c.value, "OUTPUT": o.value }), format!("{} to {}", c.label, o.label))) }
                        if let Some(d) = off && controls::named(controls::button(ui, Icon::None, "Off"), &format!("Nothing to {}", o.label)).clicked() { go.push(self.press(d, json!({ "OUTPUT": o.value }), format!("Nothing to {}", o.label))) }
                    });
                }
                return;
            }
            egui::ScrollArea::horizontal().id_salt("matrix").show(ui, |ui| Grid::new("matrix").spacing(vec2(4.0, 4.0)).show(ui, |ui| {
                let wide = 84.0;
                let head = |ui: &mut Ui, t: &str, all: &str, on: &str, w: f32, left: bool| {
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
                    let lay = |t: &str, ink| { let mut job = egui::text::LayoutJob::simple_singleline(t.into(), small(), ink); job.wrap = egui::text::TextWrapping::truncate_at_width(w - 4.0); ui.painter().layout_job(job) };
                    let lines: Vec<_> = if on.is_empty() { vec![lay(t, c.muted)] } else { vec![lay(t, c.muted), lay(on, c.strong)] };
                    let mut y = r.center().y - lines.iter().map(|g| g.size().y).sum::<f32>() / 2.0;
                    for g in lines { let s = g.size(); ui.painter().galley(egui::pos2(if left { r.left() } else { r.center().x - s.x / 2.0 }, y), g, c.muted); y += s.y }
                    resp.on_hover_text(if on.is_empty() { format!("{all}. Nothing is connected") } else { format!("{all}: {on}") });
                };
                ui.allocate_exact_size(vec2(130.0, 34.0), Sense::hover());
                for i in ins { head(ui, &short(&i.label), &i.label, self.on(i), wide, false) }
                if off.is_some() { ui.allocate_ui(vec2(60.0, 34.0), |ui| ui.centered_and_justified(|ui| ui.label(RichText::new("Nothing").font(small()).color(c.muted)).on_hover_text("Takes the output off its input"))); }
                ui.end_row();
                for o in outs {
                    let now = k.now(&names(Some(o), "INPUT"));
                    head(ui, &short(&o.label), &o.label, self.on(o), 130.0, true);
                    let mut lit = false;
                    for i in ins {
                        let on = now.as_deref() == Some(text(&i.value).as_str());
                        lit |= on;
                        if cell(ui, wide, on, &format!("{} to {}", i.label, o.label)).clicked() { go.push(self.press(set, json!({ "INPUT": i.value, "OUTPUT": o.value }), format!("{} to {}", i.label, o.label))) }
                    }
                    if let Some(d) = off && cell(ui, 60.0, now.is_some() && !lit, &format!("Nothing to {}", o.label)).clicked() { go.push(self.press(d, json!({ "OUTPUT": o.value }), format!("Nothing to {}", o.label))) }
                    ui.end_row();
                }
            }));
        });
    }

    /// Volume, sound and mute, for each output there is.
    fn outputs(&mut self, ui: &mut Ui, k: &Known, go: &mut Vec<Send>) {
        let (level, switch): (Vec<_>, Vec<_>) = (LEVELS.iter().filter(|l| k.has(l.1) || k.has(&format!("PULSE_{}_UP", l.2))).collect(), SWITCHES.iter().filter(|s| ["ON", "OFF", "TOGGLE"].iter().any(|e| k.has(&format!("{}_{e}", s.1)))).collect());
        let mode = k.take("SET_SURROUND_MODE").filter(|o| o.field("SURROUND_MODE").is_some());
        if level.is_empty() && switch.is_empty() && mode.is_none() { return }
        for l in &level { k.put(&[&format!("START_{}_UP", l.2), &format!("STOP_{}_UP", l.2), &format!("START_{}_DOWN", l.2), &format!("STOP_{}_DOWN", l.2)]) }
        // Of the command with the most of them: some work for every zone, some for one.
        let mut outs: Vec<Option<Choice>> = k.offers.iter().filter(|o| !o.own() && k.used.borrow().contains(&id_of(o))).chain(level.iter().filter_map(|l| k.find(l.1).or_else(|| k.find(&format!("PULSE_{}_UP", l.2))))).filter_map(|o| Some(&o.field("OUTPUT")?.options)).max_by_key(|o| o.len()).map(|l| l.iter().cloned().map(Some).collect()).unwrap_or_default();
        if outs.is_empty() { outs.push(None) }
        let one = outs.len() == 1;
        let of = |o: &Offer, out: Option<&Choice>, mut v: Value| { if let (Some(f), Some(c)) = (o.field("OUTPUT"), out) { if f.options.iter().any(|x| x.value == c.value) { v["OUTPUT"] = c.value.clone() } else { return None } } Some(v) };
        let draw = |me: &mut Panel, ui: &mut Ui, out: Option<&Choice>, what: &str, go: &mut Vec<Send>| {
            let whose = out.filter(|_| !one).map_or(String::new(), |c| format!(" of {}", c.label));
            if let Some((name, set, step, var)) = LEVELS.iter().find(|l| l.0 == what) {
                let now = k.now(&names(out, var)).and_then(|v| v.parse::<f64>().ok());
                let steps = [k.take(&format!("PULSE_{step}_DOWN")), k.take(&format!("PULSE_{step}_UP"))];
                if let Some((o, v)) = steps[0].and_then(|o| Some((o, of(o, out, json!({}))?))) { let r = controls::icon_button(ui, Icon::Remove, &format!("{name} down{whose}")); if me.held(&r) { go.push(me.press(o, v, format!("{name} down{whose}"))) } }
                match k.take(set).and_then(|o| Some((o, of(o, out, json!({}))?))) {
                    Some((o, mut v)) => { let f = o.field("LEVEL"); if let Some(n) = me.level(ui, &format!("{set}{whose}"), &format!("{name}{whose}"), now, (f.and_then(|f| f.min).unwrap_or(0.0), f.and_then(|f| f.max).unwrap_or(100.0)), if *name == "Volume" { 120.0 } else { 74.0 }) { v["LEVEL"] = json!(n.round() as i64); go.push(me.press(o, v, format!("{name}{whose}: {n:.0}"))) } }
                    None => { ui.label(now.map_or("-".into(), |n| format!("{n:.0}"))); }
                }
                if let Some((o, v)) = steps[1].and_then(|o| Some((o, of(o, out, json!({}))?))) { let r = controls::icon_button(ui, Icon::Add, &format!("{name} up{whose}")); if me.held(&r) { go.push(me.press(o, v, format!("{name} up{whose}"))) } }
            } else if let Some((name, word)) = SWITCHES.iter().find(|s| s.0 == what) {
                let now = k.now(&names(out, word)).and_then(|v| yes(&v));
                let [on, off, turn] = ["ON", "OFF", "TOGGLE"].map(|e| k.take(&format!("{word}_{e}")).and_then(|o| Some((o, of(o, out, json!({}))?))));
                if now.is_some() || turn.is_some() {
                    let pick = match now { Some(true) => off.or(turn), Some(false) => on.or(turn), None => turn };
                    if let Some((o, v)) = pick && controls::named(controls::chip(ui, name, now == Some(true)), &format!("{name}{whose}")).on_hover_text(match now { Some(true) => format!("{name} is on"), Some(false) => format!("{name} is off"), None => "The device does not say whether it is on".into() }).clicked() { go.push(me.press(o, v, format!("{name}{whose}{}", match now { Some(true) => " off", Some(false) => " on", None => "" }))) }
                } else { for ((o, v), w) in on.into_iter().zip(["on"]).chain(off.into_iter().zip(["off"])) { if controls::named(controls::button(ui, Icon::None, &format!("{name} {w}")), &format!("{name} {w}{whose}")).clicked() { go.push(me.press(o, v, format!("{name} {w}{whose}"))) } } }
            } else if let Some(o) = mode && let Some(mut v) = of(o, out, json!({})) {
                let l = &o.field("SURROUND_MODE").expect("looked for above").options;
                let now = k.now(&names(out, "SURROUND_MODE"));
                let mut at = l.iter().position(|c| Some(text(&c.value)) == now).map(|i| i as i64);
                let items: Vec<pickers::Item> = l.iter().enumerate().map(|(i, c)| pickers::Item::new(i as i64, plain(&c.label), "", Icon::None)).collect();
                if pickers::pick(ui, &format!("Surround{whose}"), &mut at, &items, "Choose", 190.0) && let Some(c) = at.and_then(|i| l.get(i as usize)) { v["SURROUND_MODE"] = c.value.clone(); go.push(me.press(o, v, format!("Surround{whose}: {}", plain(&c.label)))) }
            }
        };
        let mut heads: Vec<&str> = level.iter().map(|l| l.0).collect();
        heads.extend(switch.iter().map(|s| s.0));
        if mode.is_some() { heads.push("Surround") }
        if one {
            // The switches stand behind the volume.
            let beside: Vec<&str> = switch.iter().map(|s| s.0).collect();
            for (n, h) in heads.iter().filter(|h| !beside.contains(h)).enumerate() { controls::row(ui, h, |ui| { draw(self, ui, outs[0].as_ref(), h, go); if n == 0 { for b in &beside { draw(self, ui, outs[0].as_ref(), b, go) } } }); }
            if level.is_empty() && mode.is_none() { controls::row(ui, "Sound", |ui| for b in &beside { draw(self, ui, outs[0].as_ref(), b, go) }); }
        } else {
            self.need = 1130.0;
            controls::card(ui, "Levels of each output", |ui| egui::ScrollArea::horizontal().id_salt("outputs").show(ui, |ui| Grid::new("outputs").spacing(vec2(14.0, 4.0)).show(ui, |ui| {
                controls::hint(ui, "Output");
                for h in &heads { controls::hint(ui, h); }
                ui.end_row();
                for o in &outs {
                    let Some(c) = o else { continue };
                    let on = self.on(c); ui.label(if on.is_empty() { short(&c.label) } else { format!("{} ({on})", short(&c.label)) }).on_hover_text(&c.label);
                    for h in &heads { ui.horizontal(|ui| { ui.spacing_mut().item_spacing.x = 3.0; draw(self, ui, Some(c), h, go) }); }
                    ui.end_row();
                }
            })));
        }
        if let Some(o) = k.take("PULSE_SUR_UP") && controls::button(ui, Icon::None, "Next surround mode").clicked() { go.push(self.press(o, json!({}), "Next surround mode")) }
    }

    /// The gain of each input.
    fn gains(&mut self, ui: &mut Ui, k: &Known, go: &mut Vec<Send>) {
        for word in ["SET_INPUTGAIN_LEVEL", "SET_INPUT_GAIN_LEVEL"] {
            let Some(o) = k.take(word) else { continue };
            let (Some(f), Some(l)) = (o.field("INPUT"), o.field("LEVEL")) else { continue };
            controls::card(ui, "Level of each input", |ui| Grid::new("gains").num_columns(4).spacing(vec2(14.0, 4.0)).show(ui, |ui| for (n, i) in f.options.iter().enumerate() {
                let on = self.on(i); ui.label(if on.is_empty() { short(&i.label) } else { format!("{} ({on})", short(&i.label)) }).on_hover_text(&i.label);
                let two = text(&i.value).parse::<i64>().map_or(String::new(), |v| format!("{:02}", v % 1000 + 1));
                let now = k.now(&[format!("INPUT_{two}_GAIN_LEVEL"), format!("INPUT_{two}_INPUTGAIN_LEVEL"), format!("INPUT_{two}_GAIN")]).and_then(|v| v.parse().ok());
                ui.horizontal(|ui| if let Some(v) = self.level(ui, &format!("{word}{}", i.label), &format!("Level of {}", i.label), now, (l.min.unwrap_or(0.0), l.max.unwrap_or(100.0)), 120.0) { go.push(self.press(o, json!({ "LEVEL": v.round() as i64, "INPUT": i.value }), format!("Level of {}: {v:.0}", i.label))) });
                if n % 2 == 1 { ui.end_row() }
            }));
        }
    }

    fn channel(&mut self, ui: &mut Ui, k: &Known, go: &mut Vec<Send>) {
        k.put(&["START_CH_UP", "STOP_CH_UP", "START_CH_DOWN", "STOP_CH_DOWN"]);
        let [down, up, set, back] = ["PULSE_CH_DOWN", "PULSE_CH_UP", "SET_CHANNEL", "RECALL"].map(|w| k.take(w));
        if down.is_none() && up.is_none() && set.is_none() { if let Some(o) = back { k.used.borrow_mut().remove(&id_of(o)); } return }
        controls::row(ui, "Channel", |ui| {
            for (o, icon, name) in [(down, Icon::Remove, "Channel down"), (up, Icon::Add, "Channel up")] { if let Some(o) = o { let r = controls::icon_button(ui, icon, name); if self.held(&r) { go.push(self.press(o, json!({}), name)) } } }
            if let Some(o) = set {
                let t = self.forms.entry("channel".into()).or_insert(json!(""));
                let mut s = text(t);
                let r = controls::named(controls::field(ui, &mut s, "Number", 84.0), "Channel number");
                *t = json!(s);
                let ready = s.parse::<i64>().is_ok();
                if (controls::button_with(ui, Icon::None, "Go", Tone::Normal, ready, "Type the number first").clicked() || (ready && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))) && let Ok(n) = s.parse::<i64>() { go.push(self.press(o, json!({ "CHANNEL": n }), format!("Channel {n}"))) }
            }
            if let Some(o) = back && controls::button(ui, Icon::None, "Last channel").clicked() { go.push(self.press(o, json!({}), "Last channel")) }
            if let Some(n) = k.now(&["CURRENT_CHANNEL".into(), "LAST_CHANNEL".into()]).filter(|n| n != "0") { controls::hint(ui, &format!("Now {n}")); }
        });
    }

    /// Arrows, playing and numbers, side by side.
    fn keys(&mut self, ui: &mut Ui, k: &Known, kind: &str, go: &mut Vec<Send>) {
        let (pad, playing, digits) = (["UP", "DOWN", "ENTER"].iter().any(|w| k.has(w)), PLAYING.iter().any(|w| k.has(w.0)), k.has("NUMBER_1"));
        if !pad && !playing && !digits { return }
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::left_to_right(egui::Align::TOP).with_main_wrap(true), |ui| {
            ui.spacing_mut().item_spacing = vec2(18.0, 10.0);
            if pad {
                ui.allocate_ui(vec2(212.0, 130.0), |ui| Grid::new("pad").spacing(vec2(5.0, 5.0)).show(ui, |ui| for line in PAD {
                    for (word, name, icon) in line.into_iter().flatten() {
                        let o = k.take(word);
                        let r = key(ui, name, icon, vec2(66.0, 38.0), true, if o.is_some() { "" } else { "The driver does not list this key. It is sent all the same." });
                        if self.held(&r) { go.push(match o { Some(o) => self.press(o, json!({}), name), None => Send { device: k.d, key: format!("raw:{word}"), values: json!({}), text: name.into(), sure: false } }) }
                    }
                    ui.end_row();
                }));
            }
            if digits {
                ui.allocate_ui(vec2(150.0, 170.0), |ui| Grid::new("digits").spacing(vec2(5.0, 5.0)).show(ui, |ui| for line in [["1", "2", "3"], ["4", "5", "6"], ["7", "8", "9"], ["*", "0", "#"]] {
                    for n in line {
                        let o = match n { "*" => k.take("STAR"), "#" => k.take("POUND"), n => k.take(&format!("NUMBER_{n}")) };
                        let r = key(ui, n, Icon::None, vec2(44.0, 34.0), o.is_some(), "");
                        if let Some(o) = o && self.held(&r) { go.push(self.press(o, json!({}), n)) }
                    }
                    ui.end_row();
                }));
            }
            if playing {
                ui.allocate_ui(vec2(190.0, 90.0), |ui| Grid::new("playing").spacing(vec2(5.0, 5.0)).show(ui, |ui| for (n, (word, name, icon)) in PLAYING.into_iter().filter(|p| k.has(p.0)).enumerate() {
                    if n > 0 && n % 4 == 0 { ui.end_row() }
                    if let Some(o) = k.take(word) && key(ui, name, icon, vec2(42.0, 36.0), true, name).clicked() { go.push(self.press(o, json!({}), name)) }
                }));
            }
        });
        // The keys that devices of this kind often take, although not every driver lists them.
        if pad && matches!(kind, "av" | "") {
            ui.horizontal_wrapped(|ui| for (word, name) in [("HOME", "Home"), ("EXIT", "Exit"), ("PAGE_UP", "Page up"), ("PAGE_DOWN", "Page down")] {
                let o = k.take(word);
                if controls::button(ui, Icon::None, name).on_hover_text(if o.is_some() { name } else { "The driver does not list this key. It is sent all the same." }).clicked() { go.push(match o { Some(o) => self.press(o, json!({}), name), None => Send { device: k.d, key: format!("raw:{word}"), values: json!({}), text: name.into(), sure: false } }) }
            });
        }
    }

    /// Everything that has no place of its own yet, in the groups of its driver.
    fn rest(&mut self, ui: &mut Ui, cx: &mut Cx, k: &Known, apart: bool, go: &mut Vec<Send>) {
        let left: Vec<&Offer> = k.offers.iter().filter(|o| !k.used.borrow().contains(&id_of(o))).filter(|o| {
            // Start and stop of a key that can be pressed once.
            let w = o.word();
            !["START_", "STOP_"].iter().any(|p| w.strip_prefix(p).is_some_and(|r| k.find(&format!("PULSE_{r}")).is_some()))
        }).collect();
        if left.is_empty() { if k.offers.is_empty() { controls::hint(ui, "Its driver takes no commands of its own."); } return }
        let first = |o: &Offer| o.own() || o.group == "Keys of this driver";
        let few = !apart && left.len() <= 24;
        let (open, more): (Vec<&Offer>, Vec<&Offer>) = left.into_iter().partition(|o| few || first(o));
        self.groups(ui, cx, k, &open, go);
        if more.is_empty() { return }
        if !self.more { if controls::link(ui, &format!("All its commands ({} more)", more.len())).clicked() { self.more = true } return }
        controls::search(ui, &mut self.find, "Find a command", 260.0);
        let typed = self.find.trim().to_lowercase();
        let some: Vec<&Offer> = more.into_iter().filter(|o| typed.is_empty() || format!("{} {} {}", o.label, o.group, o.key).to_lowercase().contains(&typed)).collect();
        if some.is_empty() { controls::hint(ui, "No command with these words."); }
        self.groups(ui, cx, k, &some, go);
    }
    fn groups(&mut self, ui: &mut Ui, cx: &mut Cx, k: &Known, list: &[&Offer], go: &mut Vec<Send>) {
        let mut names: Vec<&str> = Vec::new();
        for o in list { if !names.contains(&o.group.as_str()) { names.push(&o.group) } }
        for g in names {
            let (bare, asks): (Vec<&Offer>, Vec<&Offer>) = list.iter().copied().filter(|o| o.group == g).partition(|o| o.fields.is_empty());
            controls::card(ui, if g.is_empty() { "Commands" } else { g }, |ui| {
                if !bare.is_empty() {
                    ui.horizontal_wrapped(|ui| for o in bare {
                        let r = controls::button_with(ui, Icon::None, &o.name(), Tone::Normal, o.disabled.is_none(), o.disabled.as_deref().unwrap_or(""));
                        if (if o.disabled.is_none() { r.on_hover_text(&o.label) } else { r }).clicked() { go.push(self.press(o, json!({}), o.name())) }
                    });
                }
                for o in asks { ui.push_id(&o.key, |ui| self.form(ui, cx, k, o, go)); }
            });
        }
    }
    /// A command with values. One short list is a row of buttons, one number a slider, and anything else a form.
    fn form(&mut self, ui: &mut Ui, cx: &mut Cx, k: &Known, o: &Offer, go: &mut Vec<Send>) {
        let name = o.name();
        if let Some(why) = &o.disabled { controls::row(ui, &name, |ui| controls::hint(ui, why)); return }
        let now = k.set_by(o);
        if let [f] = &o.fields[..] {
            let send = |v: Value| { let mut a = json!({}); a[f.name.as_str()] = v; a };
            let same = |c: &Choice| now.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(&text(&c.value)) || n.eq_ignore_ascii_case(&c.label) || yes(n).is_some_and(|n| yes(&c.label) == Some(n)));
            if f.kind == "list" && !f.options.is_empty() && f.options.len() <= 8 {
                controls::row(ui, &name, |ui| ui.horizontal_wrapped(|ui| for c in &f.options {
                    if controls::named(controls::chip(ui, &c.label, same(c)), &format!("{name}: {}", c.label)).clicked() { go.push(self.press(o, send(c.value.clone()), format!("{name}: {}", c.label))) }
                }));
                return;
            }
            if f.kind == "list" && !f.options.is_empty() {
                controls::row(ui, &name, |ui| {
                    let mut at = f.options.iter().position(same).map(|i| i as i64);
                    let items: Vec<pickers::Item> = f.options.iter().enumerate().map(|(i, c)| pickers::Item::new(i as i64, c.label.clone(), "", Icon::None)).collect();
                    if pickers::pick(ui, &name, &mut at, &items, "Choose, and it is sent", 280.0) && let Some(c) = at.and_then(|i| f.options.get(i as usize)) { go.push(self.press(o, send(c.value.clone()), format!("{name}: {}", c.label))) }
                });
                return;
            }
            if let ("int", Some(lo), Some(hi)) = (f.kind.as_str(), f.min, f.max) && hi > lo && hi - lo <= 360.0 {
                controls::row(ui, &name, |ui| {
                    if let Some(v) = self.level(ui, &id_of(o), &name, now.and_then(|n| n.parse().ok()), (lo, hi), 180.0) { go.push(self.press(o, send(json!(v.round() as i64)), format!("{name}: {v:.0}{}", f.unit))) }
                    if !f.unit.is_empty() { controls::hint(ui, &f.unit); }
                });
                return;
            }
        }
        // A value out of a variable is for a script.
        let mut fields = o.fields.clone();
        for f in &mut fields { f.allow_variable = false }
        if fields.iter().any(|f| f.kind == "variable" || f.name == "source") { controls::row(ui, &name, |ui| controls::hint(ui, "Takes its value from a variable: only in Programming.")); return }
        ui.label(RichText::new(&name).color(colors().strong)).on_hover_text(&o.label);
        let mut v = self.forms.remove(&id_of(o)).unwrap_or_else(|| json!({}));
        value::show(ui, cx, &o.key, o.device, &fields, &mut v, &[], &mut false);
        if controls::named(controls::button(ui, Icon::Play, "Send"), &format!("Send {name}")).clicked() { go.push(self.press(o, v.clone(), name)) }
        self.forms.insert(id_of(o), v);
        ui.add_space(6.0);
    }

    /// What it says about itself, as it is now.
    fn values(&mut self, ui: &mut Ui, k: &Known) {
        if k.vars.is_empty() { return }
        let dull = |v: &Var, now: &str| v.hidden || now.is_empty() || v.type_name == "XML" || v.name.starts_with("TRANSPORTS_") || k.shown.borrow().contains(&(v.device_id, v.variable_id));
        let list: Vec<&(Var, String)> = k.vars.iter().filter(|(v, now)| self.all_values || !dull(v, now)).collect();
        let hidden = k.vars.len() - list.len();
        controls::card(ui, "How it is now", |ui| {
            if list.is_empty() { controls::hint(ui, "Everything it says stands above."); }
            let two = ui.available_width() > 440.0;
            let w = if two { (ui.available_width() - 20.0) / 2.0 } else { ui.available_width() };
            Grid::new("values").num_columns(if two { 2 } else { 1 }).spacing(vec2(20.0, 5.0)).show(ui, |ui| for (n, (v, now)) in list.iter().enumerate() {
                ui.allocate_ui(vec2(w, 18.0), |ui| ui.horizontal(|ui| {
                    ui.set_width(w);
                    let t = shown(&v.name, &v.type_name, now);
                    ui.allocate_ui(vec2(w * 0.55, 18.0), |ui| { ui.set_width(w * 0.55); ui.add(egui::Label::new(RichText::new(plain(&v.name)).color(colors().muted)).truncate()) });
                    ui.add(egui::Label::new(RichText::new(&t).color(colors().strong)).truncate()).on_hover_text(format!("{}: {}", v.name, now.chars().take(600).collect::<String>()));
                }));
                if !two || n % 2 == 1 { ui.end_row() }
            });
            if hidden > 0 { if controls::link(ui, &format!("Everything it says ({hidden} more)")).clicked() { self.all_values = true } } else if self.all_values && controls::link(ui, "Only what matters").clicked() { self.all_values = false }
        });
    }
}

/// One crossing of the matrix.
fn cell(ui: &mut Ui, wide: f32, on: bool, name: &str) -> Response {
    let c = colors();
    let (r, resp) = ui.allocate_exact_size(vec2(wide, 30.0), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, name));
    ui.painter().rect(r, CornerRadius::same(5), if on { c.accent } else if resp.is_pointer_button_down_on() { c.press } else if resp.hovered() { c.hover } else { c.raised }, Stroke::new(1.0, if resp.has_focus() { c.focus } else if on { c.accent } else { c.line_strong }), StrokeKind::Inside);
    if on { Icon::Ok.paint(ui.painter(), r.center(), 14.0, c.on_accent) }
    resp.on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// A key of a remote. `tip`: what else there is to say.
fn key(ui: &mut Ui, name: &str, icon: Icon, size: egui::Vec2, on: bool, tip: &str) -> Response {
    let c = colors();
    let (r, resp) = ui.allocate_exact_size(size, if on { Sense::click() } else { Sense::hover() });
    let enabled = ui.is_enabled() && on;
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    let ink = if !enabled { c.faint } else if tip.is_empty() || tip == name { c.strong } else { c.muted };
    ui.painter().rect(r, CornerRadius::same(7), if resp.is_pointer_button_down_on() { c.press } else if resp.hovered() && on { c.hover } else { c.raised }, Stroke::new(1.0, if resp.has_focus() { c.focus } else { c.line_strong }), StrokeKind::Inside);
    if icon == Icon::None { ui.painter().text(r.center(), Align2::CENTER_CENTER, name, kit::theme::body(), ink); } else { icon.paint(ui.painter(), r.center(), 18.0, ink) }
    if tip.is_empty() { resp.on_hover_text(name) } else { resp.on_hover_text(if tip == name { name.to_string() } else { format!("{name}. {tip}") }) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn choice(v: &str, l: &str) -> Choice { Choice { value: json!(v), label: l.into() } }
    #[test]
    fn an_output_finds_its_values() {
        assert_eq!(names(Some(&choice("4000", "Audio Output 1")), "VOLUME_LEVEL")[0], "OUTPUT_01_VOLUME_LEVEL");
        assert_eq!(names(Some(&choice("4000", "Audio Output 1")), "INPUT")[0], "AUDIO_OUTPUT_01_INPUT");
        assert_eq!(names(Some(&choice("2110", "Video")), "INPUT")[0], "VIDEO_OUTPUT_111_INPUT");
        assert!(names(Some(&choice("4001", "Zone2 Output")), "INPUT").contains(&"CURRENT_OUTPUT_-Zone2 Output_INPUT".to_string()));
    }
    #[test]
    fn an_input_is_named_after_what_is_plugged_in() {
        let b = |id: i64, on: &[&str]| json!({ "binding_id": id, "bound": on.iter().map(|n| json!({ "device_name": n })).collect::<Vec<_>>() });
        let w: super::Wires = serde_json::from_value(json!({ "bindings": [b(3000, &[]), b(9000, &["Apple TV"]), b(4000, &[]), b(4001, &["Patio Speakers"]), b(7000, &["Kitchen", "Kitchen"]), b(7001, &["Patio"])] })).unwrap();
        let n = w.names();
        assert_eq!((n.get("3000"), n["9000"].as_str(), n["4000"].as_str(), n["4001"].as_str()), (None, "Apple TV", "Kitchen", "Patio Speakers"));
        assert_eq!(["HDMI_3", "PULSE_INPUT", "TV", "SAT_CBL2"].map(super::plain), ["HDMI 3", "Pulse input", "TV", "SAT CBL2"]);
    }
    #[test]
    fn values_and_names_read_as_words() {
        assert_eq!([shown("POWER_STATE", "Boolean", "0"), shown("ONLINE", "Boolean", "1"), shown("WATER_FLOW", "Boolean", "1"), shown("DOOR_OPEN", "Boolean", "False"), shown("PM25", "Number", "21"), shown("X", "String", "")], ["Off", "Yes", "Flowing", "Closed", "21", "-"]);
        assert_eq!([short("Audio Input 1"), short("INPUT VCR"), short("Output")], ["Audio 1", "VCR", "Output"]);
        let o = Offer { key: "dw:Set Eco".into(), label: "Set Eco: Set it".into(), ..Default::default() };
        assert_eq!((o.word(), o.name()), ("Set Eco", "Set Eco".to_string()));
        assert_eq!(Offer { key: "px:SET_BUTTON_COLOR:1".into(), ..Default::default() }.word(), "SET_BUTTON_COLOR");
    }
}
