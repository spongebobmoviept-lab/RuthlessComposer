//! A click that opens another item (in the tree, on the page of a room) always has a way back.
use area::record::Recording;
use area::testing::Bench;
use area::Msg;

fn open() -> Bench {
    let mut t = Bench::sized(ui_system::module(), Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap(), 1280.0, 1400.0);
    t.settle();
    t
}
#[test]
fn back_leads_to_the_item_before_and_to_its_tab() {
    let mut t = open();
    assert!(!t.names().iter().any(|n| n.starts_with("Back to")), "nothing was open before");
    t.click("Ceiling Lights");
    let first = t.names();
    t.click("Room Visibility");
    let only: Vec<String> = t.names().into_iter().filter(|n| !first.contains(n)).collect();
    assert!(!only.is_empty());
    t.click("Controller");
    t.click("Back to Ceiling Lights");
    assert!(only.iter().any(|n| t.names().contains(n)), "the light, on the tab that was open: {only:?}");
    assert!(!t.sees("Restart..."));
    t.world().outbox.push(Msg::Run("system.forward".into()));
    t.settle();
    assert!(t.sees("Restart...") && t.sees("Back to Ceiling Lights"));
}
#[test]
fn an_item_another_page_opened_has_a_way_back_too() {
    let mut t = open();
    t.click("Controller");
    t.world().outbox.push(Msg::OpenItem { area: "system", id: 224 });
    t.settle();
    t.click("Back to Controller");
    assert!(t.sees("Restart..."));
}
#[test]
fn refresh_navigators_stands_beside_refresh() {
    let mut t = open();
    t.click("Refresh Navigators (Shift+F5)");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Run(id) if id == "shell.refresh_navigators")));
}
