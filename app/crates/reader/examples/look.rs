//! The reader alone, to look at it: `xvfb-run -a target/debug/examples/look FILE [options]` with a private display.
//!
//! `--size 1100x800`, `--theme light`, `--find WORDS`, `--page 3`, `--dark`, `--steps STEPS` (see the program's
//! `src/pilot.rs`: `click:Larger; wait:500; shot:/tmp/a.png`), `--shot FILE`. At the end it says how long frames took.
//! `--roll 60`: rolls through the whole document and back, 60 points in every frame, and counts how often a page in view
//! had no picture yet.
#[path = "../../../src/pilot.rs"]
#[allow(dead_code)]
mod pilot;

use reader::{Paper, Reader};
use std::time::Instant;

struct Look { reader: Reader, paper: Paper, times: Vec<f32>, start: Instant, most: usize, roll: Option<Roll> }
/// Rolling through the document.
struct Roll { by: f32, frames: usize, blank: usize, still: usize, at: String }
impl eframe::App for Look {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let t = Instant::now();
        self.reader.open(ui.ctx(), &self.paper);
        if let Some(l) = self.reader.show(ui) { println!("link: {l}") }
        kit::end_frame(ui.ctx());
        self.times.push(t.elapsed().as_secs_f32() * 1000.0);
        self.most = self.most.max(self.reader.bytes());
        self.roll(ui.ctx());
    }
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(r) = self.roll.as_ref().filter(|_| self.start.elapsed().as_millis() > 1500) else { return };
        raw.events.push(egui::Event::PointerMoved(ctx.content_rect().center()));
        raw.events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -r.by), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: egui::Modifiers::NONE });
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.times.sort_by(f32::total_cmp);
        let at = |p: f32| self.times.get((self.times.len().saturating_sub(1) as f32 * p) as usize).copied().unwrap_or(0.0);
        println!("{} frames in {:.1} s: middle {:.2} ms, 95 of 100 under {:.2} ms, longest {:.2} ms; pictures took up to {} MB", self.times.len(), self.start.elapsed().as_secs_f32(), at(0.5), at(0.95), at(1.0), self.most >> 20);
    }
}

impl Look {
    fn roll(&mut self, ctx: &egui::Context) {
        let Some(r) = self.roll.as_mut() else { return };
        ctx.request_repaint();
        if self.start.elapsed().as_millis() < 1500 { self.times.clear(); return }
        r.frames += 1;
        r.blank += self.reader.blank() as usize;
        // At the end it turns round; at the start again it is over.
        let at = self.reader.place();
        if at == r.at { r.still += 1 } else { (r.still, r.at) = (0, at) }
        if r.still < 40 { return }
        if r.by < 0.0 { println!("rolled there and back in {} frames; {} of them had a page without a picture", r.frames, r.blank); self.roll = None; ctx.send_viewport_cmd(egui::ViewportCommand::Close); return }
        (r.by, r.still) = (-r.by, 0);
    }
}

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("a file");
    let (mut size, mut theme, mut steps, mut reader, mut roll) = ((1100.0, 800.0), String::from("dark"), String::new(), Reader::default(), None);
    while let Some(a) = args.next() {
        let mut next = || args.next().expect("a value");
        match a.as_str() {
            "--size" => { let v = next(); size = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).expect("1100x800") }
            "--theme" => theme = next(),
            "--dark" => reader.dark = true,
            "--roll" => roll = next().parse().ok().map(|by| Roll { by, frames: 0, blank: 0, still: 0, at: String::new() }),
            "--steps" => steps += &next(),
            "--shot" => steps += &format!(";shot:{}", next()),
            "--find" => { let w = next(); steps = format!("click:Find in this document; type:{w}; wait:400;") + &steps }
            "--page" => { let p = next(); steps = format!("click:Page; key:Ctrl+A; type:{p}; key:Enter; wait:300;") + &steps }
            a => panic!("unknown option {a}"),
        }
    }
    let path = std::path::PathBuf::from(&file);
    let format = match path.extension().and_then(|e| e.to_str()).unwrap_or("") { "pdf" => "pdf", "html" | "htm" => "html", "md" => "markdown", _ => "text" }.to_string();
    let paper = Paper { id: file.clone(), title: path.file_stem().unwrap_or_default().to_string_lossy().to_string(), path, format, stamp: 0 };
    let viewport = egui::ViewportBuilder::default().with_inner_size([size.0, size.1]).with_title("Reader");
    eframe::run_native("Reader", eframe::NativeOptions { viewport, ..Default::default() }, Box::new(move |cc| {
        let mut t = kit::theme::Theme::default();
        t.preset = kit::theme::Preset::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(&theme)).ok_or("no such theme")?;
        kit::theme::setup(&cc.egui_ctx, &t);
        if !steps.is_empty() { cc.egui_ctx.add_plugin(pilot::Pilot::new(&steps, || false)?) }
        Ok(Box::new(Look { reader, paper, times: vec![], start: Instant::now(), most: 0, roll }))
    }))
}
