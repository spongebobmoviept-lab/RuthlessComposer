//! The button for the errors. Alone in its program: the log is one for all, and other tests write errors into it.
use area::record::Recording;
use area::{Ops, json, log};
use composer::App;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ui_shell::desk::Shared;

/// The errors were read and the log was closed: the button is still there, and opens the same ones again.
#[test]
fn the_errors_button_stays() {
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("errors-home");
    std::fs::create_dir_all(&d).unwrap();
    unsafe { std::env::set_var("COMPOSER_CONFIG", d) }
    let mut r = Some(Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui-system/tests/session.json")).unwrap().on("shell", "account_status", |_| Ok(json!({ "ready": true, "signed_in": false, "systems": [] }))));
    let mut h = Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(move |ui, app: &mut Option<App>| {
        let ctx = ui.ctx().clone();
        app.get_or_insert_with(|| App::new(&ctx, vec![ui_system::module(), ui_shell::module_with(Shared::default())], |_| Ops::recorded(r.take().unwrap()), None)).show(ui);
    }, None);
    h.run_steps(8);
    let click = |h: &mut Harness<'static, Option<App>>, n: &str| { h.get_all_by_label(n).last().unwrap_or_else(|| panic!("no \"{n}\"")).click(); h.run_steps(8) };
    let sees = |h: &Harness<'static, Option<App>>, n: &str| h.query_all_by_label(n).next().is_some();
    let of = || log::log().find(&log::Filter { level: Some(log::Level::Error), ..Default::default() }, 99).len();
    // What this recording does not know is an error too: all of that has to be over first.
    h.run_steps(60);
    log::log().push(log::Entry::new(log::Level::Error, log::Source::Ui, "test", "The lamp in the attic did not answer 4711"));
    h.run_steps(8);
    let n = of();
    let chip = h.query_all_by_label_contains(" error").filter_map(|n| egui_kittest::kittest::NodeT::accesskit_node(&n).label()).find(|l| l.split(' ').next().is_some_and(|n| n.parse::<u32>().is_ok())).expect("the errors are counted");
    click(&mut h, &chip);
    assert!(sees(&h, "Close the log"));
    click(&mut h, "Close the log");
    assert_eq!(of(), n, "nothing new went wrong on the way");
    assert!(!sees(&h, "Close the log") && sees(&h, "Errors"), "read and closed: quiet, and there");
    click(&mut h, "Errors");
    assert!(sees(&h, "Close the log") && h.query_all_by_label_contains("attic did not answer 4711").next().is_some());
}
