//! #34: a close request that did not come from the button of the window. A test program of its own: what is running is one list
//! for the whole program.
use area::Ops;
use area::c4_ctx::work;
use area::record::Recording;
use composer::App;
use egui::{ViewportCommand, ViewportEvent, ViewportId, ViewportInfo};
use egui_kittest::{Harness, kittest::Queryable};

fn asked(minimized: bool) -> ViewportInfo { ViewportInfo { events: vec![ViewportEvent::Close], minimized: Some(minimized), ..Default::default() } }
/// What the program orders while its window is not drawn.
fn unseen(app: &mut App, ctx: &egui::Context, info: ViewportInfo) -> Vec<ViewportCommand> {
    let raw = egui::RawInput { viewports: [(ViewportId::ROOT, info)].into_iter().collect(), ..Default::default() };
    let mut out = ctx.run_logic(&raw, |ctx| eframe::App::logic(app, ctx, &mut eframe::Frame::_new_kittest()));
    out.viewport_commands.remove(&ViewportId::ROOT).unwrap_or_default()
}
#[test]
fn a_close_message_is_the_close_button() {
    let app = |ctx: &egui::Context| App::new(ctx, composer::modules::modules(), |_| Ops::recorded(Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/crates/ui-system/tests/session.json")).map(|mut r| { r.status["read_only"] = true.into(); r }).unwrap()), None);
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(|ui, a: &mut Option<App>| { let ctx = ui.ctx().clone(); a.get_or_insert_with(|| app(&ctx)).show(ui) }, None);
    h.run_steps(8);
    let ctx = h.ctx.clone();
    // Nothing runs: nothing holds it back, drawn or not.
    assert_eq!(unseen(h.state_mut().as_mut().unwrap(), &ctx, asked(true)), []);
    assert_eq!(composer::parting::may_end(&work::now()), Ok(()));
    // A restore runs and the window is minimized: it stays, comes up and asks.
    let w = work::begin("the restore");
    let out = unseen(h.state_mut().as_mut().unwrap(), &ctx, asked(true));
    for c in [ViewportCommand::CancelClose, ViewportCommand::Minimized(false), ViewportCommand::Focus] { assert!(out.contains(&c), "{c:?} in {out:?}") }
    assert!(composer::parting::may_end(&work::now()).unwrap_err().contains("the restore"));
    h.run_steps(3);
    assert!(h.query_by_label_contains("Not finished yet: the restore").is_some());
    // It ends while nobody looks: closing was what was wanted.
    drop(w);
    assert_eq!(unseen(h.state_mut().as_mut().unwrap(), &ctx, ViewportInfo::default()), [ViewportCommand::Close]);
    assert_eq!(unseen(h.state_mut().as_mut().unwrap(), &ctx, asked(true)), []);

    // Something was changed (nobody knows for sure: yes) and nothing runs: the same question as with File > Exit, once.
    let app = |ctx: &egui::Context| App::new(ctx, composer::modules::modules(), |_| Ops::recorded(Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/crates/ui-system/tests/session.json")).unwrap()), None);
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(|ui, a: &mut Option<App>| { let ctx = ui.ctx().clone(); a.get_or_insert_with(|| app(&ctx)).show(ui) }, None);
    h.run_steps(8);
    let ctx = h.ctx.clone();
    let out = unseen(h.state_mut().as_mut().unwrap(), &ctx, asked(true));
    for c in [ViewportCommand::CancelClose, ViewportCommand::Minimized(false)] { assert!(out.contains(&c), "{c:?} in {out:?}") }
    h.run_steps(4);
    assert!(h.query_by_label_contains("Make a backup first?").is_some());
    // The answer is yes, close: it does not ask again.
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(ui_shell::SURE), true));
    assert_eq!(unseen(h.state_mut().as_mut().unwrap(), &ctx, asked(false)), []);
}
/// "Restart to Update" is on Issues and Updates, which is no page to start on. Pressed right after another page was opened, the
/// new version opened the page before that one: the settings are saved every two seconds only.
#[cfg(feature = "field")]
#[test]
fn the_next_start_opens_the_page_that_was_open() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().to_path_buf();
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(move |ui, a: &mut Option<App>| {
        let ctx = ui.ctx().clone();
        a.get_or_insert_with(|| App::new(&ctx, composer::modules::modules(), |_| Ops::recorded(Recording::default()), Some(at.clone()))).show(ui)
    }, None);
    h.run_steps(4);
    assert!(h.state_mut().as_mut().unwrap().show_area("tools"));
    h.run_steps(2);
    assert!(h.state_mut().as_mut().unwrap().show_area("field"));
    h.run_steps(2);
    eframe::App::on_exit(h.state_mut().as_mut().unwrap(), None);
    let said: String = std::fs::read_dir(dir.path()).unwrap().flatten().filter_map(|f| std::fs::read_to_string(f.path()).ok()).collect();
    assert!(said.replace(' ', "").contains("\"page\":\"tools\""), "{said:.400}");
}
