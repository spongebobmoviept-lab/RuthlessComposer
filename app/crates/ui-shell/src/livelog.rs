//! Tools > Composer Logs: what the program, the controller and an AI just did, as it happens.
use crate::{Tone, button, button_with};
use area::log::{Entry, Filter, Level, Source, log};
use area::{Cx, Msg};
use egui::{Align, Layout, Ui};
use kit::{Column, Icon, Size, Table, colors, controls, pane, split, toast};
use std::borrow::Cow;

/// Enough to scroll through; everything older is in the file.
const SHOWN: usize = 3000;
#[derive(Default)]
pub struct View { level: usize, source: usize, find: String, cause: u64, pause: bool, since: u64, table: Table, rows: Vec<Entry>, made: Option<(u64, usize, usize, String, u64, u64)>, watching: bool, reveal: Option<u64> }
const LEVELS: [(usize, &str); 4] = [(0, "All"), (1, "Info"), (2, "Warnings"), (3, "Errors")];
const SOURCES: [(usize, &str); 6] = [(0, "All"), (1, "Clicks"), (2, "Actions"), (3, "Controller"), (4, "AI"), (5, "Program")];
fn time(ms: u64) -> String { format!("{}{}", kit::when::ms(ms as i64).exact(), if ms == 0 { String::new() } else { format!("  .{:03}", ms % 1000) }) }
fn source(s: Source) -> &'static str { match s { Source::Ui => "Click", Source::Op => "Action", Source::Director => "Controller", Source::Mcp => "AI", Source::App => "Program" } }

impl View {
    /// Show the errors and nothing else, with this one picked (the status bar's "1 error").
    pub fn errors(&mut self, seq: Option<u64>) {
        (self.level, self.source, self.cause, self.pause) = (3, 0, 0, false);
        self.find.clear();
        self.made = None;
        self.table.selected.clear();
        if let Some(s) = seq { self.table.select(s as i64); self.reveal = Some(s) }
    }
    fn read(&mut self) {
        let last = if self.pause { self.made.as_ref().map_or(log().last(), |m| m.0) } else { log().last() };
        let key = (last, self.level, self.source, self.find.clone(), self.cause, self.since);
        if self.made.as_ref() == Some(&key) { return }
        let f = Filter { since: self.since, level: [None, Some(Level::Info), Some(Level::Warn), Some(Level::Error)][self.level], source: [None, Some(Source::Ui), Some(Source::Op), Some(Source::Director), Some(Source::Mcp), Some(Source::App)][self.source], area: String::new(), text: self.find.trim().into() };
        let mut rows = log().find(&f, if self.cause != 0 { area::log::KEEP } else { SHOWN });
        rows.retain(|e| e.seq <= last && (self.cause == 0 || e.cause == self.cause));
        self.rows = rows;
        self.made = Some(key);
        // Stay at the newest, unless a line is being read.
        if self.table.selected.is_empty() && !self.pause && !self.rows.is_empty() { self.table.rows.reveal(self.rows.len() - 1) }
        if let Some(i) = self.reveal.take().and_then(|s| self.rows.iter().position(|e| e.seq == s)) { self.table.rows.reveal(i) }
    }
    /// True: close it.
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) -> bool {
        if !self.watching { self.watching = true; log().watch(cx.ctx) }
        let mut close = false;
        controls::toolbar(ui, |ui| {
            controls::segments(ui, &mut self.level, &LEVELS);
            controls::choice(ui, "From", &mut self.source, &SOURCES, 104.0);
            controls::search(ui, &mut self.find, "Search the log", (ui.available_width() - 330.0).clamp(80.0, 260.0));
            if self.cause != 0 && button_with(ui, Icon::Close, "One click only", Tone::Quiet, true, "").on_hover_text("Show everything again").clicked() { self.cause = 0 }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = controls::icon_button(ui, Icon::Close, "Close the log").clicked();
                if controls::icon_button(ui, Icon::Save, "Save To File...").clicked() { match self.save() { Ok(p) => toast::ok(ui.ctx(), format!("Saved as {p}")), Err(e) => toast::error(ui.ctx(), format!("The log could not be saved: {e}")) } }
                if controls::icon_button(ui, Icon::Copy, "Copy these lines").clicked() { ui.ctx().copy_text(self.lines()); toast::ok(ui.ctx(), format!("{} lines copied", self.rows.len())) }
                if controls::icon_button(ui, Icon::Delete, "Clear (nothing is deleted)").clicked() { self.since = log().last(); self.table.selected.clear() }
                if controls::icon_toggle(ui, if self.pause { Icon::Play } else { Icon::Pause }, if self.pause { "Go On" } else { "Pause Scrolling" }, self.pause).clicked() { self.pause ^= true }
            });
        });
        self.read();
        let one = self.table.one().and_then(|id| self.rows.iter().find(|e| e.seq as i64 == id)).cloned();
        if let Some(e) = one {
            let [list, more] = split::columns(ui, "shell.log", [Size::Rest(300.0), Size::Fixed((ui.available_width() * 0.35).clamp(220.0, 360.0), 220.0)]);
            pane(ui, list, |ui| self.table(ui));
            pane(ui, more, |ui| kit::scroll(ui, "entry", |ui| controls::padded(ui, |ui| self.entry(ui, &e, cx))));
        } else { let r = ui.available_rect_before_wrap(); pane(ui, r, |ui| self.table(ui)) }
        close
    }
    fn table(&mut self, ui: &mut Ui) {
        const COLS: &[Column] = &[Column::new("time", "Time", 126.0).unsorted(), Column::new("source", "From", 82.0).unsorted(), Column::new("what", "What", 190.0).unsorted(), Column::new("text", "Details", 300.0).grow().unsorted(), Column::new("ms", "ms", 54.0).right().unsorted()];
        let (rows, c) = (&self.rows, colors());
        self.table.view(COLS, rows.len(), |r| rows[r].seq as i64).single()
            .icon(|r| match rows[r].level { Level::Error => (Icon::Error, Some(c.danger)), Level::Warn => (Icon::Warning, Some(c.warn)), Level::Info => (Icon::Info, Some(c.faint)), Level::Debug => (Icon::None, None) })
            .tone(|r| match rows[r].level { Level::Error => Some(c.danger), Level::Warn => Some(c.warn), Level::Debug => Some(c.muted), _ => None })
            .text(|r, col| -> Cow<str> { let e = &rows[r]; match col { 0 => time(e.ms).into(), 1 => source(e.source).into(), 2 => if e.area.is_empty() { e.op.as_str().into() } else { format!("{} / {}", e.area, e.op).into() }, 3 => { let t = e.text.lines().next().unwrap_or(""); if e.count > 1 { format!("{t} (x{})", e.count).into() } else { t.into() } } _ => e.took.map(|t| t.to_string()).unwrap_or_default().into() } })
            .empty("Nothing in the log for this choice").show(ui);
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) && ui.ctx().memory(|m| m.top_modal_layer().is_none()) { self.table.selected.clear() }
    }
    fn entry(&mut self, ui: &mut Ui, e: &Entry, cx: &mut Cx) {
        ui.horizontal(|ui| {
            controls::hint(ui, &format!("{}  {}  number {}", time(e.ms), source(e.source), e.seq));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| if controls::icon_button(ui, Icon::Close, "Close the details").clicked() { self.table.selected.clear() });
        });
        controls::heading(ui, &if e.area.is_empty() { e.op.clone() } else { format!("{} / {}", e.area, e.op) });
        controls::code(ui, &e.text);
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if button(ui, Icon::Copy, "Copy line").clicked() { ui.ctx().copy_text(e.line()) }
            if button_with(ui, Icon::Filter, "What belongs to it", Tone::Normal, e.cause != 0, "It was not started by a click").on_hover_text("The click that led here, and everything it caused").clicked() { self.cause = e.cause; self.level = 0; self.source = 0 }
            let page = match e.area.as_str() { "programming" => "script", "system" | "connections" | "media" | "agents" | "tools" | "drivers" | "script" => e.area.as_str(), _ => "" };
            if !page.is_empty() && button(ui, Icon::Jump, "Go to the page").clicked() { let p = ["script", "system", "connections", "media", "agents", "tools", "drivers"].into_iter().find(|p| *p == page).unwrap_or("system"); cx.publish(Msg::Show(p)) }
        });
    }
    fn lines(&self) -> String { self.rows.iter().map(|e| e.line() + "\n").collect() }
    fn save(&self) -> std::io::Result<String> { crate::windows::save_file(&format!("composer-log-{}.txt", chrono::Local::now().format("%Y-%m-%d-%H%M%S")), &self.lines()) }
}
