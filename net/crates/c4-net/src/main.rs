//! The Network tools as a program of their own: a window with one page in it. No controller, no
//! project. The same page stands in Composer; see CONTRACT.md there.
use area::{Area, Command, Cx, Live, Msg, Ops, Settings, Shared, Undo, log};
use composer::pilot::Pilot;
use egui::Ui;
use std::path::PathBuf;

#[path = "../../ui-net/tests/common/demo.rs"]
mod demo;
#[cfg(feature = "demo")]
#[path = "../../ui-net/tests/common/house.rs"]
mod house;
#[cfg(feature = "demo")]
#[path = "../../ui-net/tests/common/walks.rs"]
mod walks;

const HELP: &str = "c4-net [options]     the Network tools alone
  --size WxH      window size (default 1360x860)
  --theme NAME    dark, light, black, classic
  --density NAME  compact, normal, roomy
  --data DIR      where jobs and saved scans are kept
  --steps STEPS   work the program by name, then close it (see composer/src/pilot.rs)
  --shot FILE     save a picture after the steps
  --session FILE  a recorded project in place of a controller, for pictures and tests
  --hurry         do not wait between the steps for what is still running
  --demo HOUSE    a made-up house without any network: empty, house, project, other (build with --features demo)
  --walk NAME     the steps of one walk of ui-net/tests/common/walks.rs, in its house
  --to FOLDER     where the pictures of the walk go
  --area KEY      the page: net (the usual one) or ovrc";

/// The pages Network and OvrC. Without the bar of the program at the left: `show` is the one on screen.
struct App { areas: Vec<Box<dyn Area>>, show: usize, ops: Ops, shared: Shared, settings: Settings, undo: Undo, outbox: Vec<Msg> }
impl App {
    fn with<R>(&mut self, ctx: &egui::Context, f: impl FnOnce(&mut dyn Area, &mut Cx) -> R) -> R {
        let App { areas, show, ops, shared, settings, undo, outbox } = self;
        f(areas[*show].as_mut(), &mut Cx { ctx, ops, shared, settings, undo, outbox })
    }
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        log::begin_frame(&ctx);
        for m in std::mem::take(&mut self.outbox) {
            let App { areas, ops, shared, settings, undo, outbox, .. } = self;
            match &m {
                area::Msg::Show(k) => if let Some(i) = areas.iter().position(|a| a.key() == *k) { self.show = i },
                area::Msg::Other { to, .. } => if let Some(a) = areas.iter_mut().find(|a| a.key() == *to) { a.receive(m.clone(), &mut Cx { ctx: &ctx, ops, shared, settings, undo, outbox }) },
                _ => {}
            }
        }
        for e in self.ops.take_events() { self.with(&ctx, |a, cx| if a.events().iter().any(|w| e.name.starts_with(w)) { a.on_event(&e, cx) }) }
        if ctx.memory(|m| m.top_modal_layer().is_none()) {
            let all: Vec<Command> = self.with(&ctx, |a, cx| a.commands(cx));
            for c in all.iter().filter(|c| c.off.is_none()) { if let Some(s) = &c.shortcut && ctx.input_mut(|i| i.consume_shortcut(s)) { self.with(&ctx, |a, cx| a.run(c.id, cx)) } }
        }
        let r = ui.max_rect();
        ui.painter().rect_filled(r, 0, kit::colors().window);
        kit::pane(ui, r, |ui| self.with(&ctx, |a, cx| a.ui(ui, cx)));
        kit::end_frame(&ctx);
        log::end_frame(&ctx, "net");
    }
}

#[cfg(feature = "demo")]
fn made_up(house: &str, ctx: &c4_ctx::Ctx, rt: &tokio::runtime::Handle) -> Option<area::record::Recording> { Some(house::recording(ctx, rt, house::Start::named(house)?, &Default::default())) }
#[cfg(feature = "demo")]
use walks::steps as walk_steps;
#[cfg(not(feature = "demo"))]
fn made_up(_: &str, _: &c4_ctx::Ctx, _: &tokio::runtime::Handle) -> Option<area::record::Recording> { None }
#[cfg(not(feature = "demo"))]
fn walk_steps(_: &str) -> Option<(&'static str, String)> { None }

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    let (mut size, mut theme, mut density, mut data, mut steps, mut hurry, mut session) = ((1360.0, 860.0), None, kit::theme::Density::Normal, None::<PathBuf>, String::new(), false, None::<PathBuf>);
    let (mut demo, mut walk, mut to) = (None::<String>, None::<String>, String::from("."));
    let mut page = String::from("net");
    while let Some(a) = args.next() {
        let mut next = || args.next().unwrap_or_else(|| { eprintln!("{a} needs a value\n{HELP}"); std::process::exit(2) });
        match a.as_str() {
            "--size" => { let v = next(); size = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or(size) }
            "--theme" => theme = Some(next()),
            "--density" => density = match next().as_str() { "compact" => kit::theme::Density::Compact, "roomy" => kit::theme::Density::Roomy, _ => kit::theme::Density::Normal },
            "--data" => data = Some(PathBuf::from(next())),
            "--steps" => steps += &(";".to_string() + &next()),
            "--shot" => steps += &format!(";shot:{}", next()),
            "--hurry" => hurry = true,
            "--session" => session = Some(PathBuf::from(next())),
            "--demo" => demo = Some(next()),
            "--walk" => walk = Some(next()),
            "--area" => page = next(),
            "--to" => to = next(),
            "--help" | "-h" => { println!("{HELP}"); return Ok(()) }
            _ => { eprintln!("unknown option {a}\n{HELP}"); std::process::exit(2) }
        }
    }
    if let Some(w) = walk {
        let Some((start, s)) = walk_steps(&w) else { eprintln!("there is no walk \"{w}\", or this was built without --features demo"); std::process::exit(2) };
        demo = Some(start.into());
        let s = match s.strip_prefix("area:ovrc;") { Some(rest) => { page = "ovrc".into(); rest.to_string() } None => s };
        for step in s.split(';') { steps += &match step.strip_prefix("shot:") { Some(name) => format!(";shot:{to}/{name}.png"), None => format!(";{step}") } }
    }
    let viewport = egui::ViewportBuilder::default().with_inner_size([size.0, size.1]).with_min_inner_size([860.0, 540.0]).with_title("Network").with_app_id("c4net");
    let r = eframe::run_native("Network", eframe::NativeOptions { viewport, ..Default::default() }, Box::new(move |cc| {
        let preset = match theme { Some(t) => kit::theme::Preset::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(&t)).ok_or("no such theme")?, None => Default::default() };
        kit::theme::setup(&cc.egui_ctx, &kit::theme::Theme { preset, density, ..Default::default() });
        let m = ui_net::module();
        let mut cfg = c4_ctx::CtxConfig::default();
        if let Some(d) = data { cfg.data_dir = d }
        let ctx = c4_ctx::Ctx::new(cfg);
        let ops = if session.is_none() && demo.is_none() { Ops::live(Live { ctx, sets: m.ops }, false) } else {
            // The engine is the real one; only the project comes from the file. In the made-up house everything does.
            let rt: &'static tokio::runtime::Runtime = Box::leak(Box::new(tokio::runtime::Builder::new_multi_thread().thread_stack_size(16 << 20).enable_all().build()?));
            let rec = match (demo, session) { (Some(d), _) => made_up(&d, &ctx, rt.handle()).ok_or(HELP)?, (_, Some(f)) => demo::engine(demo::project(area::record::Recording::load(f)?), &ctx, rt.handle(), |_| true), _ => unreachable!() };
            let ops = Ops::recorded(rec);
            let (me, mut hub) = (ops.clone(), ctx.hub());
            rt.spawn(async move { loop { match hub.recv().await { Ok(m) => me.put(area::LiveEvent { kind: m.kind, name: m.name.clone(), data: m.data.clone() }), Err(tokio::sync::broadcast::error::RecvError::Closed) => return, _ => {} } } });
            ops
        };
        ops.attach(&cc.egui_ctx);
        ops.want_events(vec!["net."]);
        if !steps.trim_matches([';', ' ']).is_empty() { let o = ops.clone(); cc.egui_ctx.add_plugin(Pilot::new(&steps, move || !hurry && o.running() > 0)?) }
        let show = m.areas.iter().position(|a| a.key() == page).ok_or("--area is net or ovrc")?;
        Ok(Box::new(App { areas: m.areas, show, ops, shared: Shared::default(), settings: Settings::default(), undo: Undo::default(), outbox: vec![] }))
    }));
    if composer::pilot::failed() { std::process::exit(3) }
    r
}
