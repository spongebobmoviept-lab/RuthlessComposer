//! An infrared or serial driver as a form, in the Workshop: what the device is, its codes, its inputs and outputs, and
//! its macros. Every change is saved when a field is finished, and Undo takes it back.
use area::{Call, Cx, Jobs, Value, json};
use c4_area_drivers::codes::{set_input, Code, Connection, Form, Macro, Step, pronto, serial_xml};
use egui::{Align2, Key, Ui};
use kit::controls::Tone;
use kit::{Column, Icon, Size, Table, colors, controls, dialog, menu, pane, split, states, toast, tree};
use serde::Deserialize;
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Got { sha: String, form: Form, standard: Vec<(i64, String)>, video: Vec<String>, audio: Vec<String>, bauds: Vec<String>, screen: bool, created: String, modified: String, #[serde(rename = "type")] kind: String }

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Tab { Info, #[default] Codes, Links, Macros, Text }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part { Info, Codes, Links, Macros }
type Edit = Box<dyn Fn(&mut Form)>;
/// Text in the big field that is not in the file: whose it is, what it is called, and whether it is infrared.
struct Typed { key: String, text: String, place: Place, name: String, ir: bool, values: Vec<String> }
#[derive(Clone, PartialEq, Debug)]
enum Place { Code(Who), Macro(String, Option<i64>) }
impl Place { fn key(&self) -> String { match self { Place::Code(w) => tree::key(w).to_string(), Place::Macro(k, p) => tree::key(&(k.as_str(), *p)).to_string() } } }
/// Which code it is: its number, its part of the device, and which of them when there are two.
type Who = (i64, Option<i64>, usize);

#[derive(Default)]
pub struct Codes {
    pub tab: Tab,
    codes: Table, links: Table, macros: Table,
    jobs: Jobs<(String, String, Part, Form, Form)>,
    /// Changes that wait for the one before them: each is made on the form as it is then.
    queue: VecDeque<(String, Part, Edit)>,
    /// The file as it is after the last save; the form on screen is older until it was read again.
    awaits: Option<String>,
    /// What stands in the big field and is not saved yet, and why not.
    text: Option<Typed>,
    /// The picture in which its field was drawn last.
    drawn: u64,
    /// The cursor goes into the big field.
    write_on: bool,
    paste: Option<String>,
    own: Option<String>,
    /// Which device a waiting change is for.
    folder: String,
}

fn good(t: &str, ir: bool, values: &[String]) -> Result<String, String> { if ir { pronto(t) } else { serial_xml(t, &values.iter().map(String::as_str).collect::<Vec<_>>()).map(|_| t.trim().to_string()) } }
fn who(codes: &[Code]) -> Vec<Who> { let mut n: HashMap<(i64, Option<i64>), usize> = HashMap::new(); codes.iter().map(|c| { let e = n.entry((c.id, c.proxy)).or_default(); *e += 1; (c.id, c.proxy, *e - 1) }).collect() }
fn spot(codes: &mut [Code], w: Who) -> Option<&mut Code> { let i = who(codes).iter().position(|x| *x == w)?; codes.get_mut(i) }
fn plug(class: &str) -> &str { match class { "HDMI" => "HDMI", "COMPONENT" => "Component", "COMPOSITE" => "Composite", "SVIDEO" => "S-Video", "DVI" => "DVI", "VGA" => "VGA", "STEREO" => "Stereo (RCA)", "DIGITAL_OPTICAL" => "Digital Optical", "DIGITAL_COAX" => "Digital Coax", "SPEAKER" => "Speaker", "MULTI_STEREO" => "Multi-Channel RCA", "RF_CABLE" => "Cable", "RF_UHF_VHF" => "Antenna", "RF_AM" => "AM Antenna", "RF_FM" => "FM Antenna", c => c } }
fn said(m: &Macro, form: &Form) -> String {
    if !m.code.is_empty() { return m.code.clone() }
    let name = |id: i64| form.codes.iter().find(|c| c.id == id).map_or(format!("code {id}"), |c| c.name.clone());
    m.steps.iter().map(|s| match s { Step::Code(id) => name(*id), Step::Wait(ms) => format!("wait {}", secs(*ms)), Step::Digits { value, .. } => format!("digits of the {}", value.to_lowercase()) }).collect::<Vec<_>>().join(", ")
}
fn secs(ms: i64) -> String { if ms % 1000 == 0 && ms > 0 { format!("{} s", ms / 1000) } else { format!("{ms} ms") } }

impl Codes {
    /// Something typed is not in the file yet.
    pub fn waiting(&self) -> bool { !self.queue.is_empty() || self.jobs.running(|_| true) || self.text.is_some() }
    /// Before it is checked or built: what is typed is saved. False when it has a mistake and cannot be.
    pub fn settle(&mut self) -> bool {
        let Some(t) = self.text.take() else { return true };
        match good(&t.text, t.ir, &t.values) { Ok(g) => { self.put(t.place, &t.name, g); true } Err(_) => { self.text = Some(t); false } }
    }
    pub fn forget(&mut self) { let tab = self.tab; *self = Codes { tab: if tab == Tab::Text { Tab::Codes } else { tab }, ..Codes::default() } }
    fn change(&mut self, title: impl Into<String>, part: Part, f: impl Fn(&mut Form) + 'static) { self.queue.push_back((title.into(), part, Box::new(f))) }

    /// Finished saves, and the next one.
    pub fn finish(&mut self, cx: &mut Cx) {
        for ((title, folder, part, old, new), r) in self.jobs.done() {
            match r {
                Ok(v) => {
                    let t = |k: &str| v[k].as_str().unwrap_or("").to_string();
                    self.awaits = Some(t("sha"));
                    if t("before") == t("after") { continue }
                    // The way back is the very text, or, when the driver was built in the meantime, the same fields.
                    let call = |sha: String, text: String, f: &Form| { let mut a = json!({ "folder": folder, "exact": { "was": sha, "text": text } }); fields(&mut a, part, f); Call::new("drivers", "workshop_codes_save", a) };
                    cx.did(title, call(t("sha"), t("before"), &old), call(t("was"), t("after"), &new));
                }
                Err(e) => { self.awaits = None; self.queue.clear(); cx.error(&e) }
            }
        }
        // Another row, another tab, another page: what was typed is saved, or it is said that it was not.
        if self.text.is_some() && cx.ctx.cumulative_pass_nr().saturating_sub(self.drawn) > 1 && let Some(t) = self.text.take() {
            match good(&t.text, t.ir, &t.values) { Ok(g) => self.put(t.place, &t.name, g), Err(e) => toast::warn(cx.ctx, format!("{} was not saved. {e}", t.name)) }
        }
        if !self.queue.is_empty() {
            let r = cx.ops.read::<Got>("drivers", "workshop_codes", json!({ "folder": self.folder }));
            match (&r.value, &r.error) { (Some(v), _) => { let v = v.clone(); self.next(cx, &v) } (None, Some(e)) if !r.busy => { self.queue.clear(); cx.error(e) } _ => {} }
        }
    }
    /// What the big field holds, into the code or the macro it belongs to.
    fn put(&mut self, place: Place, name: &str, t: String) {
        let title = format!("{} {name}", if t.is_empty() { "empty" } else { "fill in" });
        match place {
            Place::Code(w) => self.change(title, Part::Codes, move |f| if let Some(c) = spot(&mut f.codes, w) { c.code = t.clone() }),
            Place::Macro(k, p) => self.change(title, Part::Macros, move |f| for m in f.macros.iter_mut().filter(|m| m.key == k && m.proxy == p) { m.code = t.clone() }),
        }
    }
    fn next(&mut self, cx: &Cx, got: &Got) {
        if self.jobs.running(|_| true) || self.awaits.as_ref().is_some_and(|s| *s != got.sha) { return }
        self.awaits = None;
        let Some((title, part, f)) = self.queue.pop_front() else { return };
        let mut new = got.form.clone();
        f(&mut new);
        if new == got.form { return cx.ctx.request_repaint() }
        let mut a = json!({ "folder": self.folder, "was": got.sha });
        fields(&mut a, part, &new);
        self.jobs.start((title, self.folder.clone(), part, got.form.clone(), new), cx.run("drivers", "workshop_codes_save", a));
    }

    /// The form. Drawn in the place of the editor, except on the tab with the text.
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, folder: &str) {
        if self.folder != folder {
            // The driver that was open is saved first.
            if self.waiting() { return states::loading(ui, "Saving...") }
            self.forget();
            self.folder = folder.into()
        }
        let r = cx.ops.read::<Got>("drivers", "workshop_codes", json!({ "folder": folder }));
        let got = match (&r.value, &r.error) {
            // The text was edited by hand and has a mistake: it is repaired there.
            (_, Some(e)) if !r.busy => { if states::offer(ui, Icon::Warning, "The form cannot be shown", &e.message, &[(Icon::Xml, "Show the text"), (Icon::Refresh, "Try again")]).is_some_and(|w| { if w == 1 { cx.ops.refresh("drivers/workshop_codes") } w == 0 }) { self.tab = Tab::Text } return }
            (Some(v), _) => v.clone(),
            _ => return states::loading(ui, "Opening the driver..."),
        };
        match self.tab { Tab::Info => self.info(ui, &got), Tab::Codes => self.code_page(ui, cx, &got), Tab::Links => self.links(ui, &got), Tab::Macros => self.macro_page(ui, &got), Tab::Text => {} }
        self.windows(ui, cx, &got);
    }

    fn info(&mut self, ui: &mut Ui, g: &Got) {
        let i = &g.form.info;
        egui::ScrollArea::vertical().id_salt("device info").auto_shrink([false, false]).show(ui, |ui| controls::padded(ui, |ui| {
            // Never wider than the pane: in a small window the fields ran out of it.
            ui.set_max_width(ui.available_width().min(640.0));
            controls::heading(ui, "Device Info");
            controls::row(ui, "Device Type", |ui| controls::value(ui, &g.kind));
            controls::row(ui, "Control Method", |ui| controls::value(ui, if g.form.control == "ir" { "IR" } else { "Serial" }));
            for (label, now, k) in [("Name", &i.name, 0), ("Manufacturer", &i.manufacturer, 1), ("Model", &i.model, 2)] {
                if let Some(t) = controls::row(ui, label, |ui| controls::typed(ui, label, now, label, 0.0)) {
                    if t.trim().is_empty() { toast::warn(ui.ctx(), format!("{label} cannot be empty.")) } else { self.change(area::said("change", &format!("{label} of {}", i.name), now, t.trim()), Part::Info, move |f| *match k { 0 => &mut f.info.name, 1 => &mut f.info.manufacturer, _ => &mut f.info.model } = t.trim().into()) }
                }
            }
            // Composer lets these two be empty.
            for (label, now, creator) in [("Driver Creator", &i.creator, true), ("Copyright", &i.copyright, false)] {
                if let Some(t) = controls::row(ui, label, |ui| controls::typed(ui, label, now, label, 0.0)) { self.change(area::said("change", &format!("{label} of {}", i.name), now, t.trim()), Part::Info, move |f| *if creator { &mut f.info.creator } else { &mut f.info.copyright } = t.trim().into()) }
            }
            for (label, day) in [("Created", &g.created), ("Modified", &g.modified)] { if !day.is_empty() { controls::row(ui, label, |ui| controls::value(ui, day)); } }
            controls::heading(ui, "Power");
            let mut p = i.power.clone();
            let mut ways = vec![("AlwaysOn", "Always on: it is never turned on or off"), ("ToggleCode", "One code turns it on and off (Power Toggle)"), ("DiscreteCodes", "One code for on, one for off"), ("Macro", "The macros On and Off")];
            // A driver made in Composer may watch the device: that stays, and can be chosen away.
            if let Some(w) = [("VideoSensing", "It watches the video signal"), ("ContactSensing", "It watches a contact"), ("DirectControl", "It switches a relay")].into_iter().find(|w| w.0 == p) { ways.push(w) }
            let ways: Vec<(String, &str)> = ways.into_iter().map(|(k, t)| (k.to_string(), t)).collect();
            if controls::row(ui, "Power", |ui| controls::choice(ui, "Power", &mut p, &ways, 0.0)) { self.change("change how it is turned on and off", Part::Info, move |f| f.info.power = p.clone()) }
            if i.power != "AlwaysOn" {
                if let Some(n) = number(ui, "Time to Start", "How long the device needs after it was turned on until it listens to the next command.", i.power_delay, "seconds", 0..=600) { self.change("change the time to start", Part::Info, move |f| f.info.power_delay = n) }
                if let Some(n) = number(ui, "Command Delay", "How long to wait between two power commands.", i.power_command_delay, "ms", 0..=60_000) { self.change("change the command delay", Part::Info, move |f| f.info.power_command_delay = n) }
            }
            if g.form.control == "ir" {
                controls::heading(ui, "Infrared");
                let mut s = i.ir.clone();
                if controls::row(ui, "Signal", |ui| controls::choice(ui, "Signal", &mut s, &[(String::new(), "Normal"), ("direct".into(), "Direct"), ("nocarrier".into(), "No carrier"), ("inverted".into(), "Inverted")], 220.0)) { self.change("change the infrared signal", Part::Info, move |f| f.info.ir = s.clone()) }
            } else {
                controls::heading(ui, "Serial (RS-232)");
                let now: Vec<String> = i.serial.split_whitespace().map(String::from).collect();
                let bauds: Vec<(String, &str)> = g.bauds.iter().map(|b| (b.clone(), b.as_str())).collect();
                let own = |l: &[(&str, &'static str)]| l.iter().map(|(a, b)| (a.to_string(), *b)).collect::<Vec<(String, &str)>>();
                for (at, label, list) in [(0, "Baud Rate", bauds), (1, "Data Bits", own(&[("8", "8"), ("7", "7")])), (2, "Parity", own(&[("none", "None"), ("even", "Even"), ("odd", "Odd"), ("mark", "Mark"), ("space", "Space")])), (3, "Stop Bits", own(&[("1", "1"), ("2", "2")])), (4, "Flow Control", own(&[("none", "None"), ("software", "Xon/Xoff"), ("hardware", "Hardware")]))] {
                    let mut v = now.get(at).cloned().unwrap_or_default();
                    if controls::row(ui, label, |ui| controls::choice(ui, label, &mut v, &list, 160.0)) { self.change(format!("change {label}"), Part::Info, move |f| { let mut s: Vec<String> = f.info.serial.split_whitespace().map(String::from).collect(); s.resize(5, "none".into()); s[at] = v.clone(); f.info.serial = s.join(" ") }) }
                }
            }
        }));
    }

    fn code_page(&mut self, ui: &mut Ui, cx: &mut Cx, g: &Got) {
        const COLS: &[Column] = &[Column::new("name", "Code", 150.0).grow(), Column::new("state", "Status", 84.0), Column::new("repeat", "Repeat", 64.0).right()];
        let (ir, codes) = (g.form.control == "ir", &g.form.codes);
        let ids = who(codes);
        let filled = codes.iter().filter(|c| !c.code.is_empty()).count();
        let [list, side] = sides(ui, "drivers.codes");
        pane(ui, list, |ui| {
            controls::toolbar(ui, |ui| {
                if controls::button(ui, Icon::Add, "Add Code...").on_hover_text("A code of your own, for a button that is not on the list").clicked() { self.own = Some(String::new()) }
                if controls::button(ui, Icon::Copy, "Paste Codes...").on_hover_text("Several at once, from a code list").clicked() { self.paste = Some(String::new()) }
                controls::hint(ui, &format!("{filled} filled in"));
            });
            // The power codes do nothing as long as the device counts as always on.
            let has = |id: i64| codes.iter().any(|c| c.id == id && !c.code.is_empty());
            if g.form.info.power == "AlwaysOn" && (has(101) && has(102) || has(103)) { ui.push_id("power", |ui| controls::toolbar(ui, |ui| {
                Icon::Info.show_with(ui, kit::sizes().icon, colors().muted);
                controls::hint(ui, "Set to Always on: the power codes are not used.");
                let (way, title) = if has(101) && has(102) { ("DiscreteCodes", "use the codes for on and off") } else { ("ToggleCode", "use the code for on and off") };
                if controls::link(ui, "Use them").clicked() { self.change(title, Part::Info, move |f| f.info.power = way.into()) }
            })); }
            let c = colors();
            let out = self.codes.view(if ir { COLS } else { &COLS[..2] }, codes.len(), |r| tree::key(&ids[r])).single()
                .tone(|r| codes[r].code.is_empty().then_some(c.muted))
                .icon(|r| (if codes[r].code.is_empty() { Icon::None } else { Icon::Check }, Some(c.green)))
                .text(|r, i| match i { 0 => codes[r].name.as_str().into(), 1 => if codes[r].code.is_empty() { "Empty" } else { "Filled in" }.into(), _ => if codes[r].code.is_empty() { "".into() } else { codes[r].repeat.to_string().into() } }).show(ui);
            out.menu(|ui, id| if let Some(at) = ids.iter().position(|w| tree::key(w) == id) {
                let (w, name) = (ids[at], codes[at].name.clone());
                if menu::item_with(ui, Icon::Close, "Empty this code", "", None, if codes[at].code.is_empty() { "It is empty" } else { "" }).clicked() { self.empty(w, &name) }
                if menu::item_with(ui, Icon::Delete, "Delete Code", "", None, if w.0 < 1000 { "A usual code stays on the list. Empty it instead" } else { "" }).clicked() { self.change(format!("delete the code {name}"), Part::Codes, move |f| if let Some(i) = who(&f.codes).iter().position(|x| *x == w) { f.codes.remove(i); }) }
            });
            // The first empty one is where the work goes on.
            if self.codes.selected.is_empty() && let Some(i) = codes.iter().position(|c| c.code.is_empty()).or((!codes.is_empty()).then_some(0)) { self.codes.select(tree::key(&ids[i])) }
        });
        pane(ui, side, |ui| {
            let Some(at) = self.codes.one().and_then(|id| ids.iter().position(|w| tree::key(w) == id)) else { return states::empty(ui, Icon::Remote, "Select a code", "Then paste or type what is sent.") };
            let (w, c) = (ids[at], &codes[at]);
            egui::ScrollArea::vertical().id_salt("one code").auto_shrink([false, false]).show(ui, |ui| controls::padded(ui, |ui| {
                controls::heading(ui, &c.name);
                if w.0 >= 1000 && let Some(t) = controls::row(ui, "Name", |ui| controls::typed(ui, "Name of the code", &c.name, "Name", 0.0)) && !t.trim().is_empty() { self.change(area::said("rename", &c.name, "", t.trim()), Part::Codes, move |f| if let Some(c) = spot(&mut f.codes, w) { c.name = t.trim().into() }) }
                self.big(ui, Place::Code(w), &c.code, &c.name, ir, &[]);
                if ir {
                    controls::hint(ui, "Paste it from the maker's code list. It starts with 0000.");
                    let name = c.name.clone();
                    if let Some(n) = number(ui, "Repeat", "How often it is sent for one press.", c.repeat, "times", 0..=100) { self.change(format!("change Repeat of {name}"), Part::Codes, move |f| if let Some(c) = spot(&mut f.codes, w) { c.repeat = n }) }
                    if let Some(n) = number(ui, "Delay After", "How long to wait until the next code is sent.", c.delay, "ms", 0..=60_000) { self.change(format!("change Delay After of {name}"), Part::Codes, move |f| if let Some(c) = spot(&mut f.codes, w) { c.delay = n }) }
                    let mut hold = c.hold;
                    if controls::switch(ui, &mut hold, "Send it as long as the button is held").changed() { self.change(format!("change how {name} is sent"), Part::Codes, move |f| if let Some(c) = spot(&mut f.codes, w) { c.hold = hold }) }
                    if let Some(t) = controls::row(ui, "Second Code", |ui| controls::typed(ui, "Second Code", &c.alt, "Rarely needed", 0.0)) { match pronto(&t) { Ok(t) => self.change(format!("change the second code of {name}"), Part::Codes, move |f| if let Some(c) = spot(&mut f.codes, w) { c.alt = t.clone() }), Err(e) => cx.error(&area::AreaError::bad_request(e)) } }
                } else { controls::hint(ui, "Text between quotation marks, bytes as $0D, a wait in milliseconds as #500."); }
                if ui.available_height() > 40.0 && !c.code.is_empty() && let Some(next) = (at + 1..codes.len()).chain(0..at).find(|i| codes[*i].code.is_empty()) && controls::button(ui, Icon::Down, &format!("Next empty: {}", codes[next].name)).clicked() { self.codes.select(tree::key(&ids[next])); self.write_on = true }
            }));
        });
    }
    fn empty(&mut self, w: Who, name: &str) { self.text = None; self.change(format!("empty the code {name}"), Part::Codes, move |f| if let Some(c) = spot(&mut f.codes, w) { c.code.clear() }) }
    /// The field a code is typed or pasted into. It is kept when it is right, and says at once what is wrong.
    fn big(&mut self, ui: &mut Ui, place: Place, now: &str, what: &str, ir: bool, values: &[&str]) {
        // The empty field prompts in words, not a hex example: a ghost code looked like a filled-in one.
        let (name, hint) = if ir { ("Infrared Code (Pronto Hex)", "Paste the infrared code here") } else { ("Serial Data", "Type what is sent, e.g. \"PWR ON\" $0D") };
        let key = place.key();
        let values: Vec<String> = values.iter().map(|v| v.to_string()).collect();
        self.drawn = ui.ctx().cumulative_pass_nr();
        controls::hint(ui, if ir { "Infrared code, as Pronto hex" } else { "What is sent" });
        // Of another row: it is finished in the next picture, see `finish`.
        let mine = self.text.as_ref().is_none_or(|x| x.key == key);
        if !mine { self.drawn = 0 }
        let mut t = match &self.text { Some(x) if mine => x.text.clone(), _ => now.to_string() };
        let edit = egui::TextEdit::multiline(&mut t).font(kit::theme::mono()).desired_rows(if ir { 7 } else { 2 }).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(8, 6)).return_key(None).align(Align2::LEFT_TOP).hint_text(egui::RichText::new(hint).color(colors().faint));
        let r = controls::named(ui.push_id(&key, |ui| ui.add_enabled(mine, edit)).inner, name);
        if !mine { return ui.ctx().request_repaint() }
        if std::mem::take(&mut self.write_on) { r.request_focus() }
        let good = good(&t, ir, &values);
        let (enter, esc, pasted) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape), i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))));
        if r.changed() { self.text = Some(Typed { key, text: t.clone(), place: place.clone(), name: what.into(), ir, values }) }
        if (r.has_focus() || r.lost_focus()) && esc { self.text = None; return r.surrender_focus() }
        // Finished: Enter, or on to something else. A whole code that was pasted needs neither.
        let done = r.lost_focus() || r.has_focus() && enter || ir && r.changed() && pasted;
        match &good {
            Ok(g) if t == now || g == now => if done { self.text = None },
            Ok(g) if done => { self.text = None; self.put(place, what, g.clone()); if enter { r.surrender_focus() } }
            Ok(_) => {}
            Err(e) => { ui.add(egui::Label::new(egui::RichText::new(format!("Not saved. {e}")).color(colors().danger)).wrap()); }
        }
    }

    fn links(&mut self, ui: &mut Ui, g: &Got) {
        const COLS: &[Column] = &[Column::new("name", "Name", 140.0).grow(), Column::new("way", "Input/Output", 96.0), Column::new("video", "Video", 130.0).grow(), Column::new("audio", "Audio", 130.0).grow()];
        let l = &g.form.connections;
        let key = |c: &Connection| tree::key(&(c.n, c.output));
        let [list, side] = sides(ui, "drivers.links");
        let mut add = None;
        pane(ui, list, |ui| {
            controls::toolbar(ui, |ui| {
                if controls::button(ui, Icon::Add, "Add Input").clicked() { add = Some(false) }
                if controls::button_with(ui, Icon::Add, "Add Output", Tone::Normal, !g.screen, "The room itself is the output of a screen").clicked() { add = Some(true) }
            });
            if l.is_empty() { return states::empty(ui, Icon::AreaConnections, "No inputs yet", "Add one for each socket on the back of the device.") }
            let many = |v: &[String]| v.iter().map(|c| plug(c)).collect::<Vec<_>>().join(", ");
            let out = self.links.view(COLS, l.len(), |r| key(&l[r])).single().icon(|r| (if l[r].output { Icon::Upload } else { Icon::Download }, None)).tone(|r| l[r].fixed.then(|| colors().muted))
                .text(|r, i| match i { 0 => l[r].name.as_str().into(), 1 => if l[r].output { "Output" } else { "Input" }.into(), 2 => many(&l[r].video).into(), _ => many(&l[r].audio).into() }).show(ui);
            out.menu(|ui, id| if let Some(c) = l.iter().find(|c| key(c) == id && !c.fixed) && menu::danger(ui, Icon::Delete, "Delete", "").clicked() { self.unplug(c) });
        });
        if let Some(output) = add {
            // The next number that neither sound nor picture has.
            let n = (if output { 0 } else { 1 }..1000).find(|n| !l.iter().any(|c| c.output == output && c.n == *n)).unwrap_or(1);
            let name = if output { format!("Output {}", n + 1) } else { format!("Input {n}") };
            self.links.select(tree::key(&(n, output)));
            self.change(format!("add {name}"), Part::Links, move |f| { let both = !f.types.iter().any(|t| matches!(t.as_str(), "cd" | "tuner" | "aswitch")); f.connections.push(Connection { n, output, name: name.clone(), video: if both { vec!["HDMI".into()] } else { vec![] }, audio: vec!["STEREO".into()], ..Default::default() }) });
        }
        pane(ui, side, |ui| {
            let Some(c) = self.links.one().and_then(|id| l.iter().find(|c| key(c) == id)) else { return if !l.is_empty() { states::empty(ui, Icon::AreaConnections, "Select an input or output", "") } };
            egui::ScrollArea::vertical().id_salt("one plug").auto_shrink([false, false]).show(ui, |ui| controls::padded(ui, |ui| {
                controls::heading(ui, &c.name);
                if c.fixed { controls::hint(ui, "It joins two parts of this device, so it stays as it is."); return }
                let at = (c.n, c.output);
                if let Some(t) = controls::row(ui, "Name", |ui| controls::typed(ui, "Name of the input or output", &c.name, "As it is printed on the device", 0.0)) && !t.trim().is_empty() {
                    let old = c.name.clone();
                    self.change(area::said("rename", &old, "", t.trim()), Part::Links, move |f| {
                        for c in f.connections.iter_mut().filter(|c| (c.n, c.output) == at) { c.name = t.trim().into() }
                        // The macro that chooses it is called after it.
                        for m in f.macros.iter_mut().filter(|m| m.key == format!("SET_INPUT_{}", at.0) && !at.1) { m.name = set_input(t.trim()) }
                    });
                }
                for (head, all, now, video) in [("Video", &g.video, &c.video, true), ("Audio", &g.audio, &c.audio, false)] {
                    controls::heading(ui, head);
                    let list: Vec<&String> = all.iter().chain(now.iter().filter(|n| !all.contains(n))).collect();
                    ui.push_id(head, |ui| for class in list {
                        let mut on = now.contains(class);
                        let last = on && c.video.len() + c.audio.len() == 1;
                        if ui.add_enabled(!last, egui::Checkbox::new(&mut on, plug(class))).on_disabled_hover_text("It needs at least one plug. Tick another one first.").changed() {
                            let (class, name) = (class.clone(), c.name.clone());
                            self.change(format!("change the plugs of {name}"), Part::Links, move |f| for c in f.connections.iter_mut().filter(|c| (c.n, c.output) == at) { let l = if video { &mut c.video } else { &mut c.audio }; if on { if !l.contains(&class) { l.push(class.clone()) } } else { l.retain(|x| *x != class) } });
                        }
                    });
                }
                ui.add_space(8.0);
                if controls::danger(ui, Icon::Delete, "Delete").on_hover_text("The macros for it go with it. Undo brings them back.").clicked() { self.unplug(c) }
            }));
        });
    }
    fn unplug(&mut self, c: &Connection) { let at = (c.n, c.output); self.change(format!("delete {}", c.name), Part::Links, move |f| f.connections.retain(|c| (c.n, c.output) != at)) }

    fn macro_page(&mut self, ui: &mut Ui, g: &Got) {
        const COLS: &[Column] = &[Column::new("name", "Macro", 190.0).grow(), Column::new("does", "What it sends", 200.0).grow()];
        let (ir, l) = (g.form.control == "ir", &g.form.macros);
        let key = |m: &Macro| tree::key(&(m.key.as_str(), m.proxy));
        let [list, side] = sides(ui, "drivers.macros");
        pane(ui, list, |ui| {
            let c = colors();
            self.macros.view(COLS, l.len(), |r| key(&l[r])).single().icon(|r| (if l[r].steps.is_empty() && l[r].code.is_empty() { Icon::None } else { Icon::Check }, Some(c.green)))
                .tone(|r| (l[r].steps.is_empty() && l[r].code.is_empty()).then_some(c.muted))
                .text(|r, i| if i == 0 { l[r].name.as_str().into() } else { let s = said(&l[r], &g.form); if s.is_empty() { "Empty".into() } else { s.into() } }).empty("This kind of device needs no macros. With inputs, there is one for each of them.").show(ui);
            if self.macros.selected.is_empty() && let Some(m) = l.first() { self.macros.select(key(m)) }
        });
        pane(ui, side, |ui| {
            let Some(m) = self.macros.one().and_then(|id| l.iter().find(|m| key(m) == id)) else { return states::empty(ui, Icon::Command, "Select a macro", "A macro sends several codes, one after the other.") };
            let (who, name) = ((m.key.clone(), m.proxy), m.name.clone());
            let mut steps = m.steps.clone();
            let mut new: Option<String> = None;
            egui::ScrollArea::vertical().id_salt("one macro").auto_shrink([false, false]).show(ui, |ui| controls::padded(ui, |ui| {
                controls::heading(ui, &m.name);
                if !ir {
                    let values: Vec<&str> = m.params.iter().map(String::as_str).collect();
                    self.big(ui, Place::Macro(who.0.clone(), who.1), &m.code, &m.name, false, &values);
                    controls::hint(ui, "Text between quotation marks, bytes as $0D, a wait in milliseconds as #500.");
                    for v in &values {
                        let v = *v;
                        ui.horizontal_wrapped(|ui| { for (say, code) in [(format!("Insert the {} as 3 digits", v.to_lowercase()), format!("%03d{v}")), ("as one byte".into(), format!("%1ED{v}"))] { if controls::button(ui, Icon::Add, &say).clicked() { new = Some(code) } } });
                    }
                    return
                }
                if steps.is_empty() { controls::hint(ui, "Nothing is sent yet. Add the codes in the order they are sent."); }
                let list: Vec<&Code> = g.form.codes.iter().filter(|c| !c.code.is_empty() || m.steps.contains(&Step::Code(c.id))).collect();
                let names: Vec<(i64, &str)> = list.iter().map(|c| (c.id, c.name.as_str())).collect();
                let (mut gone, mut swap) = (None, None);
                let n = steps.len();
                for (i, s) in steps.iter_mut().enumerate() { ui.push_id(i, |ui| ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let w = ui.available_width() - 96.0;
                    match s {
                        Step::Code(id) => { controls::choice(ui, &format!("Code {}", i + 1), id, &names, w); }
                        Step::Wait(ms) => { controls::hint(ui, "Wait"); if let Some(v) = controls::typed(ui, "Wait in milliseconds", &ms.to_string(), "500", 80.0).and_then(|t| t.trim().parse().ok()) { *ms = v } controls::hint(ui, "ms"); let rest = w - 146.0; ui.add_space(rest.max(0.0)); }
                        Step::Digits { value, length, delay } => { controls::hint(ui, &format!("{}: digits", if value == "CHANNEL" { "Channel" } else if value == "DISC" { "Disc" } else if value == "TRACK" { "Track" } else { "Level" })); if let Some(v) = controls::typed(ui, "How many digits", &length.to_string(), "3", 40.0).and_then(|t| t.trim().parse().ok()) { *length = v } controls::hint(ui, "ms between"); if let Some(v) = controls::typed(ui, "Milliseconds between digits", &delay.to_string(), "250", 56.0).and_then(|t| t.trim().parse().ok()) { *delay = v } }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if controls::icon_button(ui, Icon::Close, "Take it out").clicked() { gone = Some(i) }
                        if i + 1 < n && controls::icon_button(ui, Icon::Down, "Later").clicked() { swap = Some((i, i + 1)) }
                        if i > 0 && controls::icon_button(ui, Icon::Up, "Earlier").clicked() { swap = Some((i - 1, i)) }
                    });
                })); }
                if let Some((a, b)) = swap { steps.swap(a, b) }
                if let Some(i) = gone { steps.remove(i); }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    menu::button(ui, Icon::Add, "Add Code", |ui| { if names.is_empty() { controls::hint(ui, "No code is filled in yet. Fill them in under Codes."); } for (id, t) in &names { if menu::item(ui, Icon::None, t, "").clicked() { steps.push(Step::Code(*id)) } } });
                    if controls::button(ui, Icon::Timer, "Add Delay").clicked() { steps.push(Step::Wait(500)) }
                    for v in &m.params { if controls::button(ui, Icon::Add, &format!("Add the {}", v.to_lowercase())).on_hover_text("Sends the number codes for it, one after the other").clicked() { steps.push(Step::Digits { value: v.clone(), length: if v == "CHANNEL" { 3 } else { 2 }, delay: 250 }) } }
                });
                if m.key.starts_with("SET_INPUT") || m.key.starts_with("SET_OUTPUT_INPUT") { controls::hint(ui, "Sent when somebody chooses what is connected to this input."); }
            }));
            if let Some(code) = new { let me = who.clone(); self.change(format!("change the macro {name}"), Part::Macros, move |f| for m in f.macros.iter_mut().filter(|m| (&m.key, m.proxy) == (&me.0, me.1)) { m.code = format!("{} {code}", m.code).trim().into() }) }
            else if steps != m.steps { self.change(format!("change the macro {name}"), Part::Macros, move |f| for m in f.macros.iter_mut().filter(|m| (&m.key, m.proxy) == (&who.0, who.1)) { m.steps = steps.clone() }) }
        });
    }

    fn windows(&mut self, ui: &mut Ui, cx: &mut Cx, g: &Got) {
        let ir = g.form.control == "ir";
        if let Some(name) = &mut self.own {
            let (mut yes, mut no, mut enter) = (false, false, false);
            let taken = g.form.codes.iter().any(|c| c.name.eq_ignore_ascii_case(name.trim()));
            let why = if name.trim().is_empty() { "Type a name first" } else if taken { "There is a code with this name" } else { "" };
            let open = dialog::show(ui.ctx(), "Add Code", 420.0, |ui| {
                let r = controls::row(ui, "Name", |ui| controls::start_here(controls::field(ui, name, "For example HDMI 1", 0.0)));
                enter = why.is_empty() && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                controls::hint(ui, if taken { "There is a code with this name." } else { "It can be used in macros, and in programming." });
            }, |ui| { yes = controls::button_with(ui, Icon::None, "Add", Tone::Primary, why.is_empty(), why).clicked(); no = controls::button(ui, Icon::None, "Cancel").clicked(); });
            if yes || enter {
                let (name, id) = (name.trim().to_string(), free(&g.form));
                self.own = None;
                self.codes.select(tree::key(&(id, None::<i64>, 0usize)));
                self.change(format!("add the code {name}"), Part::Codes, move |f| f.codes.push(Code { id, name: name.clone(), repeat: 1, ..Default::default() }));
            } else if no || !open { self.own = None }
        }
        if let Some(text) = &mut self.paste {
            let (mut yes, mut no) = (false, false);
            let known: Vec<(i64, String)> = g.form.codes.iter().map(|c| (c.id, c.name.clone())).chain(g.standard.iter().filter(|s| !g.form.codes.iter().any(|c| c.id == s.0)).cloned()).collect();
            let (good, bad) = code_list(text, &known, ir);
            let open = dialog::show(ui.ctx(), "Paste Codes", 620.0, |ui| {
                controls::hint(ui, if ir { "One code on each line: its name, then the code. For example: Power On 0000 006D 0022 0000 0157 ..." } else { "One code on each line: its name, then = and what is sent. For example: Power On = \"PWR ON\" $0D" });
                egui::ScrollArea::vertical().id_salt("paste").max_height(220.0).show(ui, |ui| controls::start_here(controls::lines(ui, text, "Codes", "Paste the list here", 9)));
                if !good.is_empty() || !bad.is_empty() {
                    egui::ScrollArea::vertical().id_salt("found").max_height(170.0).auto_shrink([false, true]).show(ui, |ui| {
                        for (id, name, _) in &good { let to = id.and_then(|i| known.iter().find(|k| k.0 == i)).map(|k| k.1.as_str()); ui.horizontal(|ui| { Icon::Check.show_with(ui, kit::sizes().icon, colors().green); ui.label(match to { Some(t) if t == name => name.clone(), Some(t) => format!("{name}, goes to {t}"), None => format!("{name}, a new code of your own") }); }); }
                        for b in &bad { states::note(ui, Icon::Warning, b) }
                    });
                }
            }, |ui| {
                yes = controls::button_with(ui, Icon::None, &match good.len() { 1 => "Add 1 Code".into(), n => format!("Add {n} Codes") }, Tone::Primary, !good.is_empty(), "No line has a name and a code yet").clicked();
                no = controls::button(ui, Icon::None, "Cancel").clicked();
            });
            if yes {
                self.paste = None;
                self.text = None;
                let n = good.len();
                self.change(if n == 1 { "add 1 code".into() } else { format!("add {n} codes") }, Part::Codes, move |f| for (id, name, code) in &good {
                    match id.and_then(|i| f.codes.iter().position(|c| c.id == i)) { Some(i) => f.codes[i].code = code.clone(), None => { let id = id.unwrap_or_else(|| free(f)); f.codes.push(Code { id, name: name.clone(), code: code.clone(), repeat: 1, ..Default::default() }) } }
                });
                if !bad.is_empty() { toast::warn(cx.ctx, format!("{} left out.", crate::data::count(bad.len(), "line was", "lines were"))) }
            } else if no || !open { self.paste = None }
        }
    }
}
/// The changed part of the form. Inputs take their macros along, so that both come back together.
fn fields(a: &mut Value, part: Part, f: &Form) { match part { Part::Info => a["info"] = json!(f.info), Part::Codes => a["codes"] = json!(f.codes), Part::Macros => a["macros"] = json!(f.macros), Part::Links => { a["connections"] = json!(f.connections); let gone = |m: &Macro| m.at.is_none() && m.steps.is_empty() && m.code.is_empty(); a["macros"] = json!(f.macros.iter().filter(|m| !gone(m) && !orphan(m, f)).collect::<Vec<_>>()) } } }
/// A macro for an input or output that is not there.
fn orphan(m: &Macro, f: &Form) -> bool {
    let has = |output: bool, n: &str| f.connections.iter().any(|c| c.output == output && c.n.to_string() == n);
    if let Some(n) = m.key.strip_prefix("SET_INPUT_") { return !has(false, n) }
    if let Some((o, i)) = m.key.strip_prefix("SET_OUTPUT_INPUT_").and_then(|k| k.split_once('_')) { return !has(true, o) || !has(false, i) }
    ["OUTPUT_VOLUME_UP_", "OUTPUT_VOLUME_DOWN_", "OUTPUT_MUTE_ON_", "OUTPUT_MUTE_OFF_", "OUTPUT_MUTE_TOGGLE_", "SET_OUTPUT_VOLUME_"].iter().find_map(|p| m.key.strip_prefix(p)).is_some_and(|n| !has(true, n))
}
/// The next number for a code of its own.
fn free(f: &Form) -> i64 { f.codes.iter().map(|c| c.id).filter(|i| *i >= 1000).max().map_or(1000, |m| m + 1) }
/// The list, and what is selected on it: beside each other, or under each other where it is narrow.
fn sides(ui: &mut Ui, id: &str) -> [egui::Rect; 2] { if ui.available_width() < 620.0 { split::rows(ui, &format!("{id}.low"), [Size::Rest(200.0), Size::Fixed((ui.available_height() * 0.5).min(300.0), 150.0)]) } else { split::columns(ui, id, [Size::Rest(280.0), Size::Fixed(380.0, 290.0)]) } }
/// A number with what it means beside it.
fn number(ui: &mut Ui, label: &str, tip: &str, now: i64, means: &str, room: std::ops::RangeInclusive<i64>) -> Option<i64> {
    let t = controls::row(ui, label, |ui| { let t = controls::typed(ui, label, &now.to_string(), "0", 76.0); controls::hint(ui, means).on_hover_text(tip); t })?;
    match t.trim().parse::<i64>() { Ok(n) if room.contains(&n) => Some(n), _ => { toast::warn(ui.ctx(), format!("{label} is a number from {} to {}.", room.start(), room.end())); None } }
}

/// A list of codes as people keep them: one on each line, the name first. What a line is for is found by its name;
/// another name becomes a code of its own.
fn code_list(text: &str, known: &[(i64, String)], ir: bool) -> (Vec<(Option<i64>, String, String)>, Vec<String>) {
    let flat = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric() || matches!(c, '+' | '-' | '*' | '#')).collect::<String>();
    let find = |name: &str| {
        let n = flat(name);
        let digit = (n.len() == 1 && n.as_bytes()[0].is_ascii_digit()).then(|| format!("number{n}"));
        let n = digit.unwrap_or(n);
        if let Some(k) = known.iter().find(|k| flat(&k.1) == n) { return Some(k.0) }
        Some(match n.as_str() { "on" => 101, "off" => 102, "power" | "powertoggle" | "onoff" => 103, "channelup" | "ch+" | "chup" | "channel+" => 104, "channeldown" | "ch-" | "chdown" | "channel-" => 105, "vol+" | "volup" | "volume+" | "volumeup" => 106, "vol-" | "voldown" | "volume-" | "volumedown" => 107, "back" => 109, "ok" | "select" | "enter" => 111, "input" | "source" | "inputtoggle" => 30, "mute" | "mutetoggle" => 139, "exit" => 121, "rewind" | "rew" => 7, "fastforward" | "ff" => 6, "next" => 4, "previous" | "prev" => 5, "cursorup" => 113, "cursordown" => 114, "cursorleft" => 115, "cursorright" => 116, _ => return None }).filter(|id| known.iter().any(|k| k.0 == *id))
    };
    let (mut good, mut bad): (Vec<(Option<i64>, String, String)>, Vec<String>) = (vec![], vec![]);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let got = if ir {
            let w: Vec<&str> = line.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '=' | '|')).filter(|s| !s.is_empty()).collect();
            // The code is what is left when the name is taken off: the first place from which on it is a whole one.
            // A code starts with a whole group of four; only where none does, one without its leading zeros.
            let from = (1..w.len()).filter(|i| w[*i].len() == 4).chain((1..w.len()).filter(|i| w[*i].len() < 4));
            match from.into_iter().find_map(|i| pronto(&w[i..].join(" ")).ok().filter(|c| !c.is_empty()).map(|c| (w[..i].join(" "), c))) {
                Some((n, c)) => Ok((n, c)),
                None => Err(w.iter().position(|x| x.len() == 4 && x.starts_with("00")).filter(|i| *i > 0).and_then(|i| pronto(&w[i..].join(" ")).err().map(|e| format!("{}: {e}", w[..i].join(" ")))).unwrap_or_else(|| format!("No code found on this line: {}", line.chars().take(50).collect::<String>()))),
            }
        } else { match line.split_once(['\t', '=']).or_else(|| line.split_once(": ")) { Some((n, c)) if !n.trim().is_empty() && !c.trim().is_empty() => serial_xml(c, &[]).map(|_| (n.trim().to_string(), c.trim().to_string())).map_err(|e| format!("{}: {e}", n.trim())), _ => Err(format!("No = between the name and what is sent: {}", line.chars().take(50).collect::<String>())) } };
        match got {
            Ok((n, c)) => { let name = n.trim_matches(|c: char| matches!(c, ':' | '-' | '"' | '\'') || c.is_whitespace()).to_string(); let name = if name.is_empty() { n } else { name }; let id = find(&name); match good.iter_mut().find(|g| id.is_some() && g.0 == id || g.1 == name) { Some(g) => g.2 = c, None => good.push((id, name, c)) } }
            Err(e) => bad.push(e),
        }
    }
    (good, bad)
}

#[cfg(test)]
mod tests {
    use super::*;
    const IR: &str = "0000 006D 0002 0001 0157 00AC 0016 0040 0016 0600";
    fn known() -> Vec<(i64, String)> { [(101, "Power On"), (103, "Power Toggle"), (106, "Volume Up"), (111, "Enter"), (12, "NUMBER_2"), (13, "Number 3")].map(|(i, n)| (i, n.to_string())).to_vec() }
    #[test]
    fn a_pasted_list_finds_the_usual_names() {
        let (good, bad) = code_list(&format!("Power On {IR}\nVOL+: {IR}\n\n3\t{IR}\nNumber 2, {IR}\nOK = {IR}\nHDMI 1 {IR}\nMute 0000 006D 0002 0001 0157\nhello"), &known(), true);
        assert_eq!(good.iter().map(|g| (g.0, g.1.as_str())).collect::<Vec<_>>(), [(Some(101), "Power On"), (Some(106), "VOL+"), (Some(13), "3"), (Some(12), "Number 2"), (Some(111), "OK"), (None, "HDMI 1")]);
        assert!(good.iter().all(|g| g.2 == IR.to_lowercase()));
        assert!(bad.len() == 2 && bad[0].starts_with("Mute: The code is too short") && bad[1].starts_with("No code found"), "{bad:?}");
    }
    #[test]
    fn a_pasted_serial_list_is_checked_line_by_line() {
        let (good, bad) = code_list("Power On = \"PWR ON\" $0D\nInput 1\t\"IN 1\"\nMute = PWR\nnothing", &known(), false);
        assert_eq!(good, [(Some(101), "Power On".to_string(), "\"PWR ON\" $0D".to_string()), (None, "Input 1".into(), "\"IN 1\"".into())]);
        assert!(bad[0].contains("quotation marks") && bad[1].starts_with("No = between"));
    }
    #[test]
    fn an_input_that_goes_takes_its_macros_along() {
        let c = |n, output| Connection { n, output, ..Default::default() };
        let m = |k: &str| Macro { key: k.into(), steps: vec![Step::Wait(1)], ..Default::default() };
        let f = Form { connections: vec![c(1, false), c(0, true)], ..Default::default() };
        assert_eq!(["SET_INPUT_1", "SET_INPUT_2", "SET_OUTPUT_INPUT_0_1", "SET_OUTPUT_INPUT_1_1", "OUTPUT_VOLUME_UP_0", "OUTPUT_VOLUME_UP_3", "SET_CHANNEL", "SET_VOLUME"].map(|k| orphan(&m(k), &f)), [false, true, false, true, false, true, false, false]);
    }
    #[test]
    fn two_codes_with_one_number_are_told_apart() {
        let c = |id, name: &str| Code { id, name: name.into(), ..Default::default() };
        let mut l = vec![c(1, "a"), c(2, "b"), c(1, "c")];
        assert_eq!(who(&l), [(1, None, 0), (2, None, 0), (1, None, 1)]);
        assert_eq!(spot(&mut l, (1, None, 1)).unwrap().name, "c");
        assert_eq!(free(&Form { codes: vec![c(103, "x"), c(1004, "y")], ..Default::default() }), 1005);
    }
}
