//! Runs the decoders of this area over real replies captured from a controller.
//!
//! The captures show a real project, so they are not in the repository. Point
//! `C4_TOOLS_CAPTURES` at a folder that holds `lab_items.xml` (a `GetItems` reply),
//! `lab_code.xml` (`GetAllCodeItems`), `lab_vars.xml` (`GetVariables`) and
//! `lab-project.xml` (an exported project). Without the variable the test does nothing.

use c4_ctx::c4_core::{decode, Element, Response};
use c4_ctx::Items;

fn captures() -> Option<std::path::PathBuf> {
    std::env::var_os("C4_TOOLS_CAPTURES").map(std::path::PathBuf::from)
}

#[test]
fn decoders_hold_on_real_replies() {
    let Some(dir) = captures() else { return };
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));

    let response = Response::parse(read("lab_items.xml")).expect("items parse");
    let items = Items {
        flat: decode::items_flat(&response.root),
        tree: decode::item_tree(&response.root),
        fetched_at: std::time::SystemTime::now(),
        response,
    };
    assert!(items.len() > 50);

    let declared = c4_area_tools::testing::declared_events(&items.response.root);
    assert!(declared.len() > 20, "declared events: {}", declared.len());
    let schedules = c4_area_tools::testing::scheduler_entries(&items.response.root);
    assert!(!schedules.is_empty(), "no scheduler entries decoded");

    let code = Response::parse(read("lab_code.xml")).expect("code parse");
    let events = decode::code_events(&code.root);
    let with_code = events.iter().filter(|e| e.count_steps() > 0).count();
    assert!(with_code > 10, "events with code: {with_code}");

    let vars = Response::parse(read("lab_vars.xml")).expect("vars parse");
    assert!(decode::variables(&vars.root).len() > 500);

    let project = Element::parse(&read("lab-project.xml")).expect("project parse");
    let counts = c4_area_tools::testing::project_counts(&project);
    assert!(counts["steps"] > 50 && counts["rooms"] > 1 && counts["devices"] > 10, "{counts:?}");
    let used = c4_area_tools::testing::drivers_used(&project, &Default::default());
    assert!(used.len() > 20, "drivers used: {}", used.len());
    println!("declared={} schedules={} with_code={} counts={counts:?} drivers={}", declared.len(), schedules.len(), with_code, used.len());
}
