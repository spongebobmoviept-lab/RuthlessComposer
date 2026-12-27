//! A driver that eats the memory of the controller is seen in the tree, and a controller can be restarted from here.
use area::record::Recording;
use area::testing::Bench;
use area::{Msg, json};
use egui_kittest::kittest::Queryable;

const SAYS: &str = "91 MB is far too much: a normal driver uses under 2 MB. It probably never gives memory back.";

#[test]
fn a_driver_that_takes_too_much_memory_has_a_mark_and_the_way_to_it() {
    let tape = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap()
        .on("tools", "memory", |_| Ok(json!({ "devices": [{ "id": 224, "usage": 9.1e7, "level": "bad", "says": SAYS }, { "id": 32, "usage": 2.0e5, "level": null }] })));
    let mut t = Bench::sized(ui_system::module(), tape, 1280.0, 1400.0);
    t.settle();
    assert_eq!(t.h.query_all_by_label_contains("91 MB").count(), 0, "nothing about it before the device is selected");
    t.click("Ceiling Lights");
    assert!(t.sees(SAYS));
    t.click("What to do");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Other { to: "tools", what: "open", data } if data == "tools.memory")));
}
/// Every change marks everything to be read again. The memory of the drivers does not change with it, and is two calls more.
#[test]
fn the_memory_is_not_read_again_after_every_change() {
    let tape = Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap()
        .on("tools", "memory", |_| Ok(json!({ "devices": [] })));
    let mut t = Bench::sized(ui_system::module(), tape, 1280.0, 1400.0);
    t.settle();
    let reads = |t: &mut Bench, op: &str| t.world().ops.asked().iter().filter(|a| a.1 == op).count();
    let (memory, tree) = (reads(&mut t, "memory"), reads(&mut t, "tree"));
    assert_eq!(memory, 1);
    t.world().ops.refresh("");
    t.settle();
    assert!(reads(&mut t, "tree") > tree, "the tree is");
    assert_eq!(reads(&mut t, "memory"), 1);
    t.world().ops.grow_old(std::time::Duration::from_secs(61));
    t.settle();
    assert_eq!(reads(&mut t, "memory"), 2, "a minute later it is");
}
/// On the page and with the right button: what asks, and knows which controller it is, is Tools.
#[test]
fn a_controller_is_restarted_from_its_page() {
    let mut t = Bench::sized(ui_system::module(), Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/session.json")).unwrap(), 1280.0, 1400.0);
    t.settle();
    t.click("Ceiling Lights");
    assert!(!t.sees("Restart..."), "a light has no such button");
    t.click("Controller");
    t.click("Restart...");
    assert!(t.world().sent.iter().any(|m| matches!(m, Msg::Other { to: "tools", what: "reboot", data } if data["id"] == 32 && data["name"] == "Controller")));
}
