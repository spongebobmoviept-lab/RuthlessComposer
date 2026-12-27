//! An AI that was connected to another copy of Composer goes on starting that one. It is said once, and left when it is meant so.
//! In a file of its own: it writes the settings of an AI program into the folder that all tests of a file share.
use area::record::Recording;
use area::{Ops, json};
use composer::App;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ui_shell::desk::{Keep, Shared};

fn window(keep: Keep) -> (Harness<'static, Option<App>>, Shared) {
    let desk = Shared::default();
    desk.get().keep = keep;
    let d = desk.clone();
    let mut r = Some(Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui-system/tests/session.json")).unwrap().on("shell", "account_status", |_| Ok(json!({ "ready": true, "signed_in": false, "systems": [] }))));
    let mut h = Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(move |ui, app: &mut Option<App>| {
        let ctx = ui.ctx().clone();
        app.get_or_insert_with(|| App::new(&ctx, vec![ui_system::module(), ui_shell::module_with(d.clone())], |_| Ops::recorded(r.take().unwrap()), None)).show(ui);
    }, None);
    // The files are read beside the window.
    for _ in 0..20 { h.run_steps(4); std::thread::sleep(std::time::Duration::from_millis(10)) }
    (h, desk)
}
#[test]
fn an_ai_that_starts_another_copy_is_said_once() {
    let home = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ai-elsewhere-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("COMPOSER_CONFIG", &home); std::env::remove_var("COMPOSER_VISITOR") }
    let file = home.join(".claude.json");
    let sees = |h: &Harness<'static, Option<App>>, t: &str| h.query_all_by_label_contains(t).next().is_some();
    const SAID: &str = "Claude Code still starts another copy of Composer";

    // Nothing of ours in it: nothing to say.
    std::fs::write(&file, r#"{ "mcpServers": { "other": { "command": "/opt/other" } } }"#).unwrap();
    assert!(!sees(&window(Keep::default()).0, SAID));

    let old = r#"{ "mcpServers": { "composer": { "command": "/opt/composer-0.2.2/composer", "args": ["--mcp"] } } }"#;
    std::fs::write(&file, old).unwrap();
    let (mut h, desk) = window(Keep::default());
    assert!(sees(&h, SAID));
    h.get_by_label("Leave It").click();
    h.run_steps(8);
    let keep = desk.get().keep.clone();
    assert_eq!(keep.ai_left.len(), 1);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), old, "nothing is changed without a click on Connect");
    assert!(!sees(&window(keep).0, SAID), "it was left as it is");

    // The other button leads to where it is changed, and changes nothing by itself.
    let (mut h, _) = window(Keep::default());
    h.get_by_label("Use This One...").click();
    for _ in 0..10 { h.run_steps(4); std::thread::sleep(std::time::Duration::from_millis(10)) }
    assert!(sees(&h, "Leads elsewhere"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), old);
    let _ = std::fs::remove_dir_all(&home);
}
