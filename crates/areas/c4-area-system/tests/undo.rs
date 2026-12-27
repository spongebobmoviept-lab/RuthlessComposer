//! The undo list with the real ops of the project tree, against the stand-in house of `c4-ctx/tests/house`: what comes
//! back after a delete, and that a step never touches another project.
#[path = "../../../c4-ctx/tests/house/mod.rs"]
mod house;
use c4_ctx::{json, op_set, AreaError, Program, Run, Value};
use house::{differs, Bench, House};

struct Lab { b: Bench, p: Program }
impl Lab {
    fn new(h: House) -> Lab { let b = Bench::new(h); let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_system)]); Lab { b, p } }
    async fn run(&self, area: &str, op: &str, args: Value) -> Result<Value, AreaError> { Box::pin(self.p.run(area, op, args, Run::ai(0))).await }
    async fn ok(&self, op: &str, args: Value) -> Value { self.run("system", op, args).await.unwrap_or_else(|e| panic!("{op}: {}", e.message)) }
    async fn undo(&self) -> Result<Value, AreaError> { Box::pin(self.p.undo(true, Run::ai(0))).await }
    async fn redo(&self) -> Result<Value, AreaError> { Box::pin(self.p.undo(false, Run::ai(0))).await }
    fn id(&self, name: &str) -> i64 { self.b.house.lock().unwrap().find(name) }
    fn behind(&self, other: House) { self.b.house.lock().unwrap().becomes(other) }
    fn left(&self) -> (usize, usize) { let t = self.b.ctx.undo().titles(99); (t.0.len(), t.1.len()) }
    /// Calls that changed something since the last look.
    fn wrote(&self) -> Vec<String> { std::mem::take(&mut self.b.house.lock().unwrap().calls).into_iter().filter(|c| ["Add", "Remove", "Edit", "Move", "SendTo"].iter().any(|w| c.starts_with(w))).collect() }
}
/// The rooms and devices of the house, but every number is something else.
fn other(project: &str) -> House {
    let mut h = House::bare(project);
    for (id, parent, ty, name, file) in [(10, 4, 8, "Bedroom", "roomdevice.c4i"), (11, 4, 8, "Bath", "roomdevice.c4i"), (40, 11, 6, "Fan Driver", "fan.c4i"), (41, 40, 7, "Fan", "fan_proxy.c4i"), (42, 10, 6, "Shade Driver", "shade.c4i"), (43, 42, 7, "Shade", "blind.c4i"), (100, 1, 9, "Advanced Lighting", "control4_agent_adv_lighting.c4i")] { h.put(id, parent, ty, name, file) }
    h
}
/// The same house: the devices are the same, their numbers went round.
fn shuffled() -> House {
    let mut h = House::new();
    let next = |id: i64| match id { 40 => 42, 42 => 30, 30 => 40, 41 => 43, 43 => 31, 31 => 41, i => i };
    for i in &mut h.items { (i.id, i.parent) = (next(i.id), next(i.parent)) }
    h
}

#[tokio::test(flavor = "multi_thread")]
async fn a_step_is_gone_when_this_program_puts_another_project_there() {
    for (way, broken) in [("restore", false), ("restore", true), ("clear", false), ("clear", true)] {
        let l = Lab::new(House::new());
        l.ok("rename", json!({ "id": 10, "name": "Galley" })).await;
        l.ok("rename", json!({ "id": 11, "name": "Study" })).await;
        l.undo().await.unwrap();
        assert_eq!(l.left(), (1, 1));
        if broken { l.b.house.lock().unwrap().refuse = vec!["Download", "New"]; }
        if way == "restore" {
            let file = l.b.dir.path().join("other.c4p");
            std::fs::write(&file, other("Example").file()).unwrap();
            let r = l.run("session", "project_restore", json!({ "file": file, "confirm": true })).await;
            assert_eq!(r.is_err(), broken || !r.as_ref().is_ok_and(|r| r["restored"] == true), "{r:?}");
        } else {
            let _ = l.b.ctx.director().await.unwrap().new_project(true).await;
        }
        // Also when it ended in an error: nobody knows then what is there.
        assert_eq!(l.left(), (0, 0), "{way} {broken}");
        if !broken && way == "restore" { assert_eq!(l.id("Bedroom"), 10); }
        l.wrote();
        let was = l.b.whole();
        for r in [l.undo().await, l.redo().await] { assert!(r.unwrap_err().message.contains("There is nothing to")); }
        assert_eq!((l.b.whole(), l.wrote()), (was, vec![]));
    }
}
/// Another program put a project there: the number of the kitchen is the bedroom of another house. Three undos and two
/// redos change nothing, whatever the project is called.
#[tokio::test(flavor = "multi_thread")]
async fn a_step_does_nothing_in_a_project_that_came_behind_our_back() {
    for name in ["Example", "Lake House"] { for redo in [false, true] {
        let l = Lab::new(House::new());
        l.ok("rename", json!({ "id": 10, "name": "Galley" })).await;
        l.ok("move", json!({ "id": 41, "parent": 11 })).await;
        l.ok("remove", json!({ "id": 43, "keep_copy": false })).await;
        if redo { for _ in 0..3 { l.undo().await.unwrap(); } }
        l.behind(other(name));
        let was = l.b.whole();
        l.wrote();
        let e = if redo { l.redo().await } else { l.undo().await }.unwrap_err();
        assert!(e.message.contains("nothing was changed") && e.message.contains("Another project is on the controller now"), "{}", e.message);
        assert_eq!(l.left(), (0, 0));
        for _ in 0..2 { assert!(l.undo().await.is_err() && l.redo().await.is_err()); }
        assert_eq!((l.b.whole(), l.wrote()), (was, vec![]), "{name} {redo}");
    } }
}
/// The same devices under other numbers: a removal that is done again would take a stranger.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_devices_under_other_numbers_are_not_touched() {
    for undone in 0..=3 {
        let l = Lab::new(House::new());
        l.ok("rename", json!({ "id": 41, "name": "Night Lamp" })).await;
        l.ok("move", json!({ "id": 43, "parent": 10 })).await;
        l.ok("remove", json!({ "id": 31, "keep_copy": false })).await;
        for _ in 0..undone { l.undo().await.unwrap(); }
        l.behind(shuffled());
        let was = l.b.whole();
        l.wrote();
        for undo in [true, true, true, false, false] {
            let r = if undo { l.undo().await } else { l.redo().await };
            assert!(r.is_err(), "{undone} {undo}: {r:?}");
        }
        assert_eq!((l.b.whole(), l.wrote()), (was, vec![]), "{undone}");
    }
}
/// One thing was changed by somebody else. That step says so and does not run; the ones below still do.
#[tokio::test(flavor = "multi_thread")]
async fn a_step_about_something_that_changed_since_is_refused_and_named() {
    let l = Lab::new(House::new());
    l.ok("rename", json!({ "id": 10, "name": "Galley" })).await;
    l.ok("rename", json!({ "id": 43, "name": "Spots" })).await;
    l.b.house.lock().unwrap().items.iter_mut().find(|i| i.id == 43).unwrap().name = "Porch".into();
    let e = l.undo().await.unwrap_err();
    assert!(e.message.contains("What was \"Spots\" in") && e.message.contains("is \"Porch\" in") && e.message.contains("nothing was changed"), "{}", e.message);
    assert_eq!(l.b.house.lock().unwrap().at(43).unwrap().name, "Porch");
    l.undo().await.unwrap();
    assert_eq!(l.id("Kitchen"), 10);
}
#[tokio::test(flavor = "multi_thread")]
async fn a_project_that_cannot_be_read_keeps_its_steps() {
    let l = Lab::new(House::new());
    l.ok("rename", json!({ "id": 10, "name": "Galley" })).await;
    l.b.house.lock().unwrap().refuse = vec!["GetItems"];
    let e = l.undo().await.unwrap_err();
    assert!(e.message.contains("nothing was changed: the project could not be read"), "{}", e.message);
    l.b.house.lock().unwrap().refuse.clear();
    l.undo().await.unwrap();
    assert_eq!(l.id("Kitchen"), 10);
}
/// Renames, moves, adds and removals of the same things, all taken back, done again and taken back: nothing differs.
#[tokio::test(flavor = "multi_thread")]
async fn a_chain_of_our_own_changes_still_goes_all_the_way_back() {
    let l = Lab::new(House::new());
    let was = l.b.whole();
    l.ok("rename", json!({ "id": 10, "name": "Galley" })).await;
    l.ok("rename", json!({ "id": 41, "name": "Night Lamp" })).await;
    l.ok("move", json!({ "id": 41, "parent": 11 })).await;
    let attic = l.ok("add_location", json!({ "kind": "room", "parent": 4, "name": "Attic" })).await["id"].clone();
    l.ok("rename", json!({ "id": attic, "name": "Loft" })).await;
    l.ok("remove", json!({ "id": 41, "keep_copy": false })).await;
    l.ok("rename", json!({ "id": 11, "name": "Study" })).await;
    l.ok("remove", json!({ "id": attic, "keep_copy": false })).await;
    let done = l.b.whole();
    for round in 0..2 {
        for n in 0..8 { l.undo().await.unwrap_or_else(|e| panic!("round {round}, undo {n}: {}", e.message)); }
        assert_eq!(differs(&was, &l.b.whole()), [""; 0], "round {round}");
        for n in 0..8 { l.redo().await.unwrap_or_else(|e| panic!("round {round}, redo {n}: {}", e.message)); }
        assert_eq!(differs(&done, &l.b.whole()), [""; 0], "round {round}");
    }
}

/// #48: a keypad takes the place of another one. The lamp of its button follows the scene then, and nothing but an undo that
/// says so gives it its own color back.
#[tokio::test(flavor = "multi_thread")]
async fn a_swap_gives_the_lamp_of_a_button_its_color_back() {
    let mut h = House::new();
    h.scenes.push(House::new_scene("Movie", 0));
    let (_, new) = h.device(11, "Pad", "keys.c4i");
    h.links.push((31, 303, house::LIGHTING, 1, "BUTTON_LINK".into()));
    h.leds = vec![(31, 1, 0, "0000ff".into(), "000000".into()), (new, 0, 2, "00ff00".into(), "101010".into()), (new, 1, 2, "ff0000".into(), "202020".into())];
    let b = Bench::new(h);
    let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_system), op_set!(c4_area_find), op_set!(c4_area_connections), op_set!(c4_area_agents), op_set!(c4_area_programming)]);
    let was = b.whole();
    Box::pin(p.run("find", "swap", json!({ "from": 31, "to": new, "confirm": true }), Run::ai(0))).await.unwrap_or_else(|e| panic!("{}", e.message));
    let done = b.whole();
    assert!(done.iter().any(|l| l.contains("Pad lamp 1: 0 0000ff")), "{done:#?}");
    for _ in 0..2 {
        Box::pin(p.undo(true, Run::ai(0))).await.unwrap_or_else(|e| panic!("undo: {}", e.message));
        assert_eq!(differs(&was, &b.whole()), [""; 0]);
        Box::pin(p.undo(false, Run::ai(0))).await.unwrap_or_else(|e| panic!("redo: {}", e.message));
        assert_eq!(differs(&done, &b.whole()), [""; 0]);
    }
}
