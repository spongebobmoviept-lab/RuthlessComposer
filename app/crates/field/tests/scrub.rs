//! Planted names, in every place a name could be, and none may survive.
use area::json;
use area::log::{Entry, Level, Source};
use field::report::{Kept, Kind, Report};
use field::scrub::{Clean, Names};

const BAD: &[&str] = &["zanzibar", "quagga", "zorilla", "zembla", "wombat", "okapi", "hoatzin", "axolotl", "numbat", "10.20.30.40", "8.8.4.4", "00:0f:ff", "000fff", "555-7788", "hunter2", "quokka", "narwhal", "02139", "fossa"];
fn names() -> Names {
    let mut n = Names::default();
    n.add_customer("Zanzibar Residence", "Project");
    n.add_customer("Zembla", "Place");
    for (a, b) in [("Quagga Den", "Room"), ("Quagga Den Lamp", "Light"), ("Zorilla", "Device"), ("Wombat Night", "Scene"), ("Report", "Room"), ("Errors", "Room"), ("System", "Device"), ("Room 1", "Room"), ("12", "Room")] { n.add(a, b) }
    n.set_hide(vec!["Okapi".into(), "Mr Hoatzin".into()]);
    n
}
fn e(level: Level, source: Source, op: &str, text: &str) -> Entry { Entry { seq: 1, ms: 1_790_000_000_000, cause: 7, ..Entry::new(level, source, op, text).area("system") } }
fn entries() -> Vec<Entry> {
    vec![
        e(Level::Info, Source::App, "session", "connected"),
        e(Level::Info, Source::Ui, "click", "TreeItem \"Quagga Den\" on"),
        e(Level::Info, Source::Ui, "click", "Row \"Numbat Closet\" on"),
        e(Level::Info, Source::Ui, "double click", "ListItem \"QuaggaDen\""),
        e(Level::Info, Source::Ui, "click", "Button \"Rename...\""),
        e(Level::Info, Source::Ui, "click", "Button \"Go to Quagga Den\""),
        e(Level::Info, Source::Ui, "command", "app.undo (Undo rename Numbat Closet)"),
        e(Level::Info, Source::Op, "rename", &json!({ "id": 31, "name": "Axolotl Nook" }).to_string()),
        e(Level::Info, Source::Op, "set_property", &json!({ "id": 31, "name": "Host", "value": "10.20.30.40", "note": "ask Narwhal at 617-555-7788", "kind": "light", "file": "light_v2.c4i" }).to_string()),
        e(Level::Info, Source::Op, "set_property", &json!({ "id": 9, "name": "password", "value": "hunter2" }).to_string()),
        e(Level::Error, Source::Op, "item", "There is no room \"Narwhal Hall\" under QUAGGA_DEN. [not_found] {\"id\":31}"),
        e(Level::Error, Source::Op, "rename", "The name Axolotl Nook is taken. [conflict] {\"id\":31,\"name\":\"Axolotl No ..."),
        e(Level::Error, Source::Ui, "shown", "zanzibar-residence.control4.example: quagga@zanzibar.example 8.8.4.4:5021 00:0f:ff:11:22:33 https://quokka.example/x?a=b"),
        e(Level::Warn, Source::App, "c4_core::session", "cannot reach 10.20.30.40 (control4_core3_000FFF112233.local), Wi-Fi: Quokka Guest, serial AB12CD3456, 12 Fossa Hill Road, Zembla, MA 02139"),
        e(Level::Info, Source::Mcp, "c4_call", &json!({ "area": "system", "op": "rename", "args": { "name": "Fossa Room" } }).to_string()),
    ]
}
fn check(text: &str) { let low = text.to_lowercase(); for b in BAD { assert!(!low.contains(b), "\"{b}\" survived in:\n{text}"); } }

#[test]
fn none_of_the_planted_names_survive_in_a_report() {
    let note = "Renaming Quagga Den for the Zanzibars (Mr. Hoatzin, okapi@quokka.example, 617-555-7788) at 12 Fossa Hill Road did nothing. My room Axolotl Nook is gone, 10.20.30.40.";
    let mut n = names();
    n.learned = u64::MAX;
    for kind in [Kind::Problem, Kind::Crash, Kind::Frozen, Kind::Gone] {
        let r = Report::new(kind, note, "no entry for \"Narwhal\" in Quagga Den Lamp", "crates/ui-system/src/lib.rs:20", "0: core::panicking::panic_fmt\n1: ui_system::draw  (/home/quokka/src/main.rs:3:1)").with_entries(entries().iter().map(Kept::from).collect());
        let c = r.clean(&n).unwrap();
        assert!(!c.strict);
        check(&c.title); check(&c.body); check(&c.log);
        // It is still of use.
        for good in ["system/rename", "\"id\":31", "light_v2.c4i", "Button \"Rename...\"", "[not_found]", "(Room 1", "\"kind\":\"light\""] { if good != "(Room 1" { assert!(c.log.contains(good), "{good} is missing in\n{}", c.log) } }
        assert!(c.log.contains("TreeItem \"Room 1\" on"), "{}", c.log);
        assert!(c.body.contains("Controller OS") && c.body.contains("Last steps") && c.body.contains("Errors"));
    }
}
#[test]
fn without_the_names_of_the_system_only_times_and_codes_go() {
    let r = Report::new(Kind::Crash, "", "no entry for Wolverine", "a.rs:1", "").with_entries(vec![Kept::from(&e(Level::Info, Source::App, "session", "connected")), Kept::from(&e(Level::Error, Source::Op, "item", "Wolverine is gone [not_found] {}")), Kept::from(&e(Level::Info, Source::Ui, "click", "Button \"Wolverine\""))]);
    let c = r.clean(&Names::default()).unwrap();
    assert!(c.strict);
    assert!(!format!("{}{}{}", c.title, c.body, c.log).contains("Wolverine"));
    assert!(c.log.contains("[not_found]") && c.log.contains("system/item"));
}
#[test]
fn the_same_thing_keeps_its_stand_in() {
    let mut c = Clean::new(&names());
    let t = c.text("Quagga Den Lamp in quagga-den, QUAGGADEN and Quagga Den");
    assert_eq!(c.finish(&t).unwrap(), "Light 1 in Room 1, Room 1 and Room 1");
}
#[test]
fn versions_ids_times_and_code_stay() {
    let mut c = Clean::new(&Names::default());
    for s in ["OS 3.4.2.643 at 10:15:30, item 4711", "c4::wire GetItems 1331204 bytes", "crates/kit/src/tree.rs:120:7 stopped", "lutron_kp6.c4z loaded in 12.5 s", "std::vec::Vec and area::Ops"] { let t = c.text(s); assert_eq!(c.finish(&t).unwrap(), s) }
}
#[test]
fn a_name_that_slips_through_stops_the_report() {
    let c = Clean::new(&names());
    for s in ["see Quagga Den", "Zanzibar", "xzemblax", "10.20.30.40", "a@b.example", "password=hunter2", "00:0f:ff:11:22:33"] { assert!(c.finish(s).is_err(), "{s}") }
    assert_eq!(c.finish("nothing here").unwrap(), "nothing here");
}
#[test]
fn many_names_are_fast() {
    let mut n = Names::default();
    for i in 0..3000 { n.add(&format!("Device Number{i} Of House"), "Device") }
    n.learned = u64::MAX;
    let all: Vec<Kept> = (0..3000).map(|i| Kept::from(&e(Level::Info, Source::Op, "item", &format!("{{\"id\":{i},\"name\":\"Device Number{i} Of House\"}}")))).collect();
    let r = Report::new(Kind::Problem, "slow", "", "", "").with_entries(all);
    let t = std::time::Instant::now();
    let c = r.clean(&n).unwrap();
    assert!(!c.log.contains("Of House"));
    assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
}
