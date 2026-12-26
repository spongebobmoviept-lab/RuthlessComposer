//! The page Guides alone, with what is really on this computer, to look at it: on a private display (`xvfb-run`), with
//! `C4D_DATA_DIR` set to a folder of its own.
//!
//! `--device FILE@ROOM` (again and again: a made-up project; without any it is the one of the controller, `C4_HOST`),
//! `--tab ID` (only the Documentation tab of that item),
//! `--size 1400x880`, `--theme light`, `--steps STEPS` (see `app/src/pilot.rs`), `--shot FILE`, `--set KEY=JSON`.
#[path = "../../../src/pilot.rs"]
#[allow(dead_code)]
mod pilot;

use area::{Area, Cx, Live, LiveEvent, Msg, OpSet, Ops, Settings, Shared, Undo, Value, json};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// The made-up project: driver files and rooms.
static HOUSE: OnceLock<Vec<(String, String)>> = OnceLock::new();
fn items(n: usize) -> Value { let (f, room) = &HOUSE.get().unwrap()[n]; json!([{ "id": n + 100, "device": n + 100, "name": f.trim_end_matches(".c4z").trim_end_matches(".c4i"), "room": room, "icon": if f.contains("keypad") || f.contains("kcb") { "keypad" } else if f.contains("light") || f.contains("dim") { "dimmer" } else { "controller" } }]) }

/// The real ops, but the project is the made-up one.
async fn docs(op: String, args: Value, ctx: area::Ctx) -> area::AreaResult {
    let house = HOUSE.get().unwrap();
    if house.is_empty() { return Box::pin(c4_area_docs::dispatch(&op, args, &ctx)).await }
    let one = |n: usize, look: bool| { let (ctx, file) = (ctx.clone(), house[n].0.clone()); async move { let mut v = Box::pin(c4_area_docs::dispatch("for_model", json!({ "file": file, "look": look }), &ctx)).await?; v["items"] = items(n); Ok::<_, area::AreaError>(v) } };
    match op.as_str() {
        "for_project" => { let mut all = vec![]; for n in 0..house.len() { all.push(one(n, false).await?) } Ok(json!({ "devices": all })) }
        "for_item" => one(args["id"].as_u64().unwrap_or(100) as usize - 100, args["look"] == true).await,
        "note_get" | "note_set" if args["id"].is_u64() => { let mut a = args.clone(); a["file"] = json!(house[args["id"].as_u64().unwrap() as usize - 100].0); a.as_object_mut().unwrap().remove("id"); Box::pin(c4_area_docs::dispatch(&op, a, &ctx)).await }
        _ => Box::pin(c4_area_docs::dispatch(&op, args, &ctx)).await,
    }
}

struct Host { area: Box<dyn Area>, tab: Option<(i64, ui_docs::DeviceGuides)>, ops: Ops, shared: Shared, settings: Settings, undo: Undo, outbox: Vec<Msg>, times: Vec<f32>, start: Instant }
impl eframe::App for Host {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let t = Instant::now();
        let ctx = ui.ctx().clone();
        let mail = std::mem::take(&mut self.outbox);
        let events: Vec<LiveEvent> = self.ops.take_events();
        let mut cx = Cx { ctx: &ctx, ops: &self.ops, shared: &mut self.shared, settings: &mut self.settings, undo: &mut self.undo, outbox: &mut self.outbox };
        for m in mail { if let Msg::Run(id) = &m { self.area.run(id, &mut cx) } else if self.area.accepts(&m) { self.area.receive(m, &mut cx) } else { println!("sent: {m:?}") } }
        for e in events { self.area.on_event(&e, &mut cx) }
        for c in self.area.commands(&cx) { if let Some(s) = c.shortcut && c.off.is_none() && ctx.input_mut(|i| i.consume_shortcut(&s)) { self.area.run(c.id, &mut cx) } }
        ui.painter().rect_filled(ui.max_rect(), 0.0, kit::colors().pane);
        match &mut self.tab { Some((id, t)) => t.show(ui, &mut cx, *id), None => self.area.ui(ui, &mut cx) }
        kit::end_frame(&ctx);
        let took = t.elapsed().as_secs_f32() * 1000.0;
        if took > 8.0 { println!("frame {}: {took:.1} ms", self.times.len()) }
        self.times.push(took);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.times.sort_by(f32::total_cmp);
        let at = |p: f32| self.times.get((self.times.len().saturating_sub(1) as f32 * p) as usize).copied().unwrap_or(0.0);
        println!("{} frames in {:.1} s: middle {:.2} ms, 95 of 100 under {:.2} ms, longest {:.2} ms", self.times.len(), self.start.elapsed().as_secs_f32(), at(0.5), at(0.95), at(1.0));
    }
}

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    let (mut size, mut theme, mut steps, mut house, mut tab, mut settings) = ((1400.0, 880.0), String::from("dark"), String::new(), vec![], None, Settings::default());
    while let Some(a) = args.next() {
        let mut next = || args.next().expect("a value");
        match a.as_str() {
            "--size" => { let v = next(); size = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).expect("1400x880") }
            "--theme" => theme = next(),
            "--steps" => steps += &next(),
            "--shot" => steps += &format!(";shot:{}", next()),
            "--device" => { let v = next(); let (f, r) = v.split_once('@').expect("FILE@ROOM"); house.push((f.to_string(), r.to_string())) }
            "--tab" => tab = next().parse::<i64>().ok(),
            "--set" => { let v = next(); let (k, v) = v.split_once('=').expect("KEY=JSON"); settings.set(k, serde_json::from_str::<Value>(v).expect("JSON")) }
            a => panic!("unknown option {a}"),
        }
    }
    let _ = HOUSE.set(house);
    static SETS: Mutex<Option<Ops>> = Mutex::new(None);
    let viewport = egui::ViewportBuilder::default().with_inner_size([size.0, size.1]).with_title("Guides");
    eframe::run_native("Guides", eframe::NativeOptions { viewport, ..Default::default() }, Box::new(move |cc| {
        let mut t = kit::theme::Theme::default();
        t.preset = kit::theme::Preset::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(&theme)).ok_or("no such theme")?;
        kit::theme::setup(&cc.egui_ctx, &t);
        let set = OpSet { key: "docs", ops: c4_area_docs::OPS, dispatch: |op, args, ctx| Box::pin(docs(op, args, ctx)) };
        let ops = Ops::live(Live { ctx: area::Ctx::from_env(), sets: vec![set] }, false);
        ops.attach(&cc.egui_ctx);
        ops.want_events(vec!["docs."]);
        *SETS.lock().unwrap() = Some(ops.clone());
        if !steps.is_empty() { let o = ops.clone(); cc.egui_ctx.add_plugin(pilot::Pilot::new(&steps, move || o.running() > 0)?) }
        let area = ui_docs::module().areas.pop().unwrap();
        Ok(Box::new(Host { area, tab: tab.map(|id| (id, Default::default())), ops, shared: Shared::default(), settings, undo: Undo::default(), outbox: vec![], times: vec![], start: Instant::now() }))
    }))
}
