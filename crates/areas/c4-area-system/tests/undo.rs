//! The undo list with the real ops of the project tree, against the stand-in house of `c4-ctx/tests/house`: what comes
//! back after a delete, and that a step never touches another project.
#[path = "../../../c4-ctx/tests/house/mod.rs"]
mod house;
use c4_ctx::{json, op_set, AreaError, Program, Run, Value};
use c4_ctx::c4_core::Element;
use house::{differs, Bench, House, Line, ANNOUNCE, BUTTONS, DIGITAL, LIGHTING, MACROS, MEDIA};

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

/// Two lights change places on a button that follows its light and had colors of its own all the same. The connection that
/// comes back locks them, and the controller takes no color then: that is no reason to stop, and it is named.
#[tokio::test(flavor = "multi_thread")]
async fn a_color_that_a_button_does_not_take_back_stops_nothing_and_is_named() {
    for (on, off, left) in [("00ff00", "101010", 2), ("0000ff", "101010", 1), ("0000ff", "000000", 0)] {
        let mut h = House::new();
        h.links.push((31, 303, 41, 1, "BUTTON_LINK".into()));
        h.leds = vec![(31, 1, 0, on.into(), off.into())];
        h.unlocked = vec![(31, 1)];
        h.script(31, 1, vec![Line::cmd(41, "TOGGLE", &[])]);
        let b = Bench::new(h);
        let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_system), op_set!(c4_area_find), op_set!(c4_area_connections), op_set!(c4_area_agents), op_set!(c4_area_programming)]);
        let l = Lab { b, p };
        l.b.house.lock().unwrap().items.iter_mut().find(|i| i.id == 43).unwrap().file = "light_v2.c4i".into();
        let was = l.b.whole();
        l.run("find", "swap", json!({ "from": 41, "to": 43, "confirm": true })).await.unwrap_or_else(|e| panic!("{}", e.message));
        assert!(l.b.house.lock().unwrap().links.iter().any(|x| (x.0, x.1, x.2) == (31, 303, 43)));
        let v = l.undo().await.unwrap_or_else(|e| panic!("undo: {}", e.message));
        assert!(l.b.house.lock().unwrap().links.iter().any(|x| (x.0, x.1, x.2) == (31, 303, 41)), "the connection is back");
        let (said, not) = (said(&v), differs(&was, &l.b.whole()));
        assert!(said.iter().any(|s| s.contains("its colors are locked now")), "{said:#?}");
        assert_eq!(said.len(), left + 1, "{said:#?}");
        assert!(not.iter().all(|d| d.contains("lamp 1")), "only the lamp: {not:#?}");
        for (word, color, n) in [("on", on, 2), ("off", off, 1)] { if left >= n { assert!(said.iter().any(|s| s.contains("Keypad") && s.contains("button \"Button\"") && s.contains(&format!("color when {word} was #{color}"))), "{word}: {said:#?}") } }
        // The house can be swapped again, and that is taken back as well.
        l.redo().await.unwrap_or_else(|e| panic!("redo: {}", e.message));
        l.undo().await.unwrap_or_else(|e| panic!("undo again: {}", e.message));
        assert!(l.b.house.lock().unwrap().links.iter().any(|x| (x.0, x.1, x.2) == (31, 303, 41)));
    }
}

/// A step that breaks off halfway takes nothing with it: the ones before it stay, and its rest can be tried once more.
#[tokio::test(flavor = "multi_thread")]
async fn a_step_that_breaks_off_keeps_the_older_ones_and_its_rest() {
    for heals in [true, false] {
        let l = Lab::new(House::new());
        let was = l.b.whole();
        l.ok("rename", json!({ "id": 10, "name": "Galley" })).await;
        let project = l.b.ctx.undo().project();
        l.ok("rename", json!({ "id": 11, "name": "Study" })).await;
        l.ok("move", json!({ "id": 41, "parent": 11 })).await;
        // One step of two calls, as an op that does several things answers it.
        let two = c4_ctx::Step { title: "Two things".into(), back: vec![c4_ctx::Call::new("system", "rename", json!({ "id": 43, "name": "Cans" })), c4_ctx::Call::new("system", "move", json!({ "id": 43, "parent": 11 }))], again: vec![c4_ctx::Call::new("system", "move", json!({ "id": 43, "parent": 10 })), c4_ctx::Call::new("system", "rename", json!({ "id": 43, "name": "Spots" }))], by_ai: true, stays: vec![] };
        for c in &two.again { Box::pin(l.p.run(&c.area, &c.op, c.args.clone(), Run { keep_undo: false, ..Run::ai(0) })).await.unwrap(); }
        l.p.keep(two, project).await;
        let done = l.b.whole();
        l.b.house.lock().unwrap().refuse = vec!["MoveItem"];
        let e = l.undo().await.unwrap_err();
        assert!(e.message.contains("1 of 2 parts") && e.message.contains("tries the rest"), "{}", e.message);
        assert_eq!(l.left(), (4, 0), "nothing left the list");
        if heals {
            l.b.house.lock().unwrap().refuse.clear();
            l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
            l.redo().await.unwrap_or_else(|e| panic!("{}", e.message));
            assert_eq!(differs(&done, &l.b.whole()), [""; 0]);
            for n in 0..4 { l.undo().await.unwrap_or_else(|e| panic!("{n}: {}", e.message)); }
            assert_eq!(differs(&was, &l.b.whole()), [""; 0]);
        } else {
            // Not for good: after the second time it is out of the way of the older ones.
            assert!(l.undo().await.is_err());
            assert_eq!(l.left(), (3, 0));
            l.b.house.lock().unwrap().refuse.clear();
            for n in 0..3 { l.undo().await.unwrap_or_else(|e| panic!("{n}: {}", e.message)); }
            assert_eq!(l.id("Kitchen"), 10);
        }
    }
}

/// A preset that nothing is connected to comes back; one that a button had does not, and that is said.
#[tokio::test(flavor = "multi_thread")]
async fn a_removed_preset_comes_back_when_nothing_was_connected() {
    let l = Lab::new(House::new());
    let p = l.ok("add_preset", json!({ "id": 41, "name": "Movie", "level": 15 })).await["preset"].clone();
    let was = l.b.whole();
    l.ok("remove_preset", json!({ "id": 41, "preset": p })).await;
    let gone = l.b.whole();
    assert_ne!(was, gone);
    for _ in 0..2 {
        l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
        assert_eq!(differs(&was, &l.b.whole()), [""; 0]);
        l.redo().await.unwrap_or_else(|e| panic!("{}", e.message));
        assert_eq!(differs(&gone, &l.b.whole()), [""; 0]);
    }
    l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    let p = l.b.house.lock().unwrap().presets[0].1;
    l.b.house.lock().unwrap().links.push((31, 300, 41, p - 600, "BUTTON_LINK".into()));
    let v = l.ok("remove_preset", json!({ "id": 41, "preset": p })).await;
    assert!(v["no_undo"].as_str().is_some_and(|t| t.contains("connected")), "{v}");
}
/// An op that stops halfway: what it had done by then can be taken back.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_op_did_before_it_stopped_can_be_taken_back() {
    let b = Bench::new(House::new());
    const OPS: &[c4_ctx::OpInfo] = &[c4_ctx::OpInfo::write("two_names", "Name two rooms")];
    let set = c4_ctx::OpSet { key: "sample", ops: OPS, dispatch: |_, _, ctx| Box::pin(async move {
        c4_area_system::dispatch("rename", json!({ "id": 10, "name": "Galley" }), &ctx).await?;
        Err(AreaError::conflict("1 of 2 rooms are done, then it stopped.").with_detail(json!({ "undo": [{ "area": "system", "op": "rename", "args": { "id": 10, "name": "Kitchen" } }] })))
    }) };
    let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_system), set]);
    let was = b.whole();
    assert!(Box::pin(p.run("sample", "two_names", json!({}), Run::ai(0))).await.is_err());
    assert_ne!(was, b.whole());
    assert!(b.ctx.undo().titles(9).0[0].starts_with("unfinished: "), "{:?}", b.ctx.undo().titles(9));
    Box::pin(p.undo(true, Run::ai(0))).await.unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(differs(&was, &b.whole()), [""; 0]);
}

// ------------------------------------------------------------------ #45: deleted rooms, floors and televisions

/// A kitchen that hears and shows what the audio matrix in the den gives it, with a television, a keypad and lights that
/// scripts, macros and scenes all over the house are about. And upstairs a floor with a controller.
fn lived_in() -> House {
    let mut h = House::new();
    h.put(5, 3, 4, "Upstairs", "");
    h.put(12, 5, 8, "Office", "roomdevice.c4i");
    h.put(DIGITAL, 1, 7, "Digital Media", "digital_media.c4i");
    for (d, p, room, name, driver, proxy) in [(50, 51, 10, "TV", "tv.c4i", "tv_proxy.c4i"), (52, 53, 10, "Pad", "keys.c4i", "keypad_proxy.c4i"), (62, 63, 12, "Desk Lamp", "lamp.c4i", "light_v2.c4i"), (66, 67, 11, "Spare Lamp", "lamp.c4i", "light_v2.c4i"), (64, 65, 12, "Office TV", "tv.c4i", "tv_proxy.c4i")] {
        h.put(d, room, 6, driver, driver);
        h.put(p, d, 7, name, proxy);
    }
    h.put(61, 12, 6, "CORE 5", "core5.c4i");
    for (room, end) in [(10, 2), (10, 3), (10, 4), (10, 5), (12, 2), (12, 3)] {
        let class = match end { 2 => "AUDIO_SELECTION", 3 => "AUDIO_VOLUME", 4 => "VIDEO_SELECTION", _ => "VIDEO_VOLUME" };
        h.links.push((21, 7000, room, end, class.into()));
    }
    h.links.push((65, 7000, 12, 4, "VIDEO_SELECTION".into()));
    h.links.push((61, 4100, DIGITAL, 4000, "DIGITAL_MEDIA_SERVER".into()));
    h.macros = vec![(1, "House Asleep".into()), (2, "Good Morning".into())];
    for what in ["Check for Updates", "Install Updates"] { h.add_entry(what, 61) }
    h.script(MACROS, 1, vec![Line::cmd(10, "ROOM_OFF", &[]), Line::cmd(11, "ROOM_OFF", &[]), Line::cmd(12, "ROOM_OFF", &[]), Line::cmd(51, "OFF", &[])]);
    h.script(MACROS, 2, vec![Line::cmd(43, "ON", &[])]);
    h.script(31, 1, vec![Line::cmd(41, "TOGGLE", &[]), Line::cmd(21, "SELECT", &[("deviceid", "10")]), Line::cmd(63, "ON", &[])]);
    h.script(53, 1, vec![Line::cmd(41, "ON", &[]), Line::cmd(51, "ON", &[]), Line { kind: 2, steps: vec![Line::cmd(43, "OFF", &[])], ..Line::cmd(10, "ROOM_ON", &[]) }]);
    h.script(63, 2, vec![Line::cmd(65, "ON", &[]), Line::cmd(10, "ROOM_OFF", &[])]);
    let mut scene = House::new_scene("Movie", 0);
    for light in [41, 43, 63] { scene.lights.push((light, House::new_member(), vec![House::new_element()])) }
    h.scenes.push(scene);
    h.links.push((53, 301, LIGHTING, 1, "BUTTON_LINK".into()));
    h.menus = vec![(10, vec![0], vec![]), (11, vec![], vec![0]), (12, vec![], vec![0])];
    h
}
impl Lab {
    /// The house by names, once everything has happened that happens a moment later.
    fn settled(&self) -> Vec<String> { self.b.house.lock().unwrap().settle(); self.b.whole() }
    fn lived_in() -> Lab { Lab::with(lived_in()) }
    fn with(h: House) -> Lab {
        let b = Bench::new(h);
        let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_system), op_set!(c4_area_agents), op_set!(c4_area_programming), op_set!(c4_area_connections), op_set!(c4_area_find)]);
        Lab { b, p }
    }
}
fn said(v: &Value) -> Vec<String> { v["not_back"].as_array().unwrap_or_else(|| panic!("{v}")).iter().map(|s| s.as_str().unwrap().to_string()).collect() }

/// The television takes the inputs of the room as it is made again and brings two sources along. The old connections win,
/// what came by itself goes, and no script anywhere is left with a number that means nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_room_television_or_floor_comes_back_as_it_was() {
    for (what, id) in [("TV", 51), ("Kitchen", 10), ("Pad", 53)] {
        let l = Lab::lived_in();
        let was = l.b.whole();
        l.ok("remove", json!({ "id": id, "keep_copy": false })).await;
        let gone = l.settled();
        for round in 0..2 {
            let v = l.undo().await.unwrap_or_else(|e| panic!("{what}, round {round}: {}", e.message));
            assert_eq!((differs(&was, &l.settled()), said(&v)), (vec![], vec![]), "{what}, round {round}");
            if round == 0 {
                l.redo().await.unwrap_or_else(|e| panic!("{what} again: {}", e.message));
                let names = |l: Vec<String>| -> Vec<String> { l.into_iter().filter(|x| !x.contains("GONE")).collect() };
                assert_eq!(differs(&names(gone.clone()), &names(l.settled())), [""; 0], "{what} removed again");
            }
        }
    }
}
/// Several are put back at the same moment, in houses of their own: each gets what was removed from it, never the removal of
/// another one that stood next to it in the list.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn removals_put_back_at_the_same_moment_are_not_mixed_up() {
    let mut labs = vec![];
    for n in 0..12 {
        let l = Lab::lived_in();
        let was = l.b.whole();
        let id = [51, 10, 53][n % 3];
        let way = l.ok("remove", json!({ "id": id, "keep_copy": false })).await["undo"][0].clone();
        assert_eq!(way["op"], "put_back", "{way}");
        // The project has to be read again first: that is the wait in which the others come and go.
        l.b.ctx.invalidate("");
        labs.push((l, was, way["args"].clone()));
    }
    let all = labs.into_iter().enumerate().map(|(n, (l, was, way))| tokio::spawn(async move {
        let v = Box::pin(c4_area_system::dispatch("put_back", way, &l.b.ctx)).await.map_err(|e| format!("house {n}: {}", e.message))?;
        let wrong = differs(&was, &l.settled());
        if wrong.is_empty() && said(&v).is_empty() { Ok(()) } else { Err(format!("house {n}: {wrong:?} {:?}", said(&v))) }
    })).collect::<Vec<_>>();
    let mut bad = vec![];
    for one in all { match one.await { Ok(Ok(())) => {} Ok(Err(e)) => bad.push(e), Err(e) => bad.push(e.to_string()) } }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A floor with a controller: its connection to Digital Media is not one a person is offered. The two events its updates
/// make are not the ones that were there, and that is told.
#[tokio::test(flavor = "multi_thread")]
async fn a_floor_comes_back_and_what_came_by_itself_is_named() {
    let l = Lab::lived_in();
    let was = l.b.whole();
    l.ok("remove", json!({ "id": 5, "keep_copy": false })).await;
    let v = l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    let wrong = differs(&was, &l.settled());
    assert!(wrong.len() == 2 && wrong.iter().all(|w| w.starts_with("NEW event ")), "{wrong:#?}\n{v}");
    let told = said(&v);
    assert!(told.len() == 2 && told.iter().all(|t| t.contains("by itself") && t.contains("Updates")), "{told:?}");
}
/// The controller makes its events so late that nobody saw them: that they can come is said all the same.
#[tokio::test(flavor = "multi_thread")]
async fn events_for_updates_that_come_very_late_are_named_too() {
    let l = Lab::lived_in();
    l.ok("remove", json!({ "id": 61, "keep_copy": false })).await;
    // Whatever the house does in the meantime, they come after the last call.
    l.b.house.lock().unwrap().late = true;
    let v = l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    let told = said(&v);
    assert!(told.iter().any(|t| t.contains("can still add") && t.contains("Check for Updates, Install Updates") && t.contains("Scheduler")), "{told:?}");
}
/// What is known when something is removed is said then, not only once it is put back: what the undo cannot bring, and what
/// comes twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_says_what_an_undo_will_not_bring_back() {
    let l = Lab::lived_in();
    let v = l.ok("remove", json!({ "id": 5, "keep_copy": false })).await;
    assert!(said(&v).iter().any(|t| t.contains("CORE 5") && t.contains("Check for Updates, Install Updates")), "{v}");
    // Without a controller nothing comes twice.
    let l = Lab::lived_in();
    assert_eq!(said(&l.ok("remove", json!({ "id": 10, "keep_copy": false })).await), [""; 0]);
    let mut h = lived_in();
    h.put(house::WAKEUP, 1, 9, "Wakeup", "control4_agent_wakeup.c4i");
    h.records.push((BUTTONS, 1, Element::parse("<screen roomid=\"10\"><id>1</id><name>Film</name><buttons><button><id>10101</id><name>Film Time</name><title>button1</title></button></buttons></screen>").unwrap()));
    let l = Lab::with(h);
    let v = l.ok("remove", json!({ "id": 10, "keep_copy": false })).await;
    assert!(said(&v).iter().any(|t| t.contains("custom buttons") && t.contains("Film")), "{v}");
}
/// The script of a keypad that went stands under its old number afterwards. It goes, also with an If of several conditions in
/// it, and with an Else.
#[tokio::test(flavor = "multi_thread")]
async fn a_dead_script_with_several_conditions_goes() {
    let mut h = lived_in();
    let test = |device: i64, name: &str| Line { kind: 2, ..Line::cmd(device, name, &[]) };
    let both = Line { expr: vec![Line { kind: 6, display: "AND".into(), xml: String::new(), device: 0, ..Line::default() }, test(21, "IS_ON")], steps: vec![Line::cmd(10, "ROOM_OFF", &[]), Line { expr: vec![Line { kind: 6, display: "OR".into(), ..Line::default() }, test(43, "IS_ON")], steps: vec![Line::cmd(43, "OFF", &[])], ..test(43, "IS_OFF") }], ..test(43, "IS_ON") };
    h.script(53, 2, vec![both, Line { kind: 4, display: "Else".into(), device: 1, steps: vec![Line::cmd(43, "ON", &[])], ..Line::default() }, Line::cmd(10, "ROOM_OFF", &[])]);
    let l = Lab::with(h);
    let was = l.b.whole();
    l.ok("remove", json!({ "id": 10, "keep_copy": false })).await;
    let v = l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!((differs(&was, &l.settled()), said(&v)), (vec![], vec![]));
}
/// Only what was there before goes. A dead script that somebody wrote in stays and is named, and so is one that the
/// controller does not let go of: each in its own words.
#[tokio::test(flavor = "multi_thread")]
async fn a_dead_script_that_is_not_the_old_one_is_left_and_named() {
    let dead = |l: &Lab| l.b.house.lock().unwrap().events.iter().filter(|e| e.device == 53).map(|e| e.steps.len()).sum::<usize>();
    let l = Lab::lived_in();
    l.ok("remove", json!({ "id": 10, "keep_copy": false })).await;
    l.b.house.lock().unwrap().script(53, 1, vec![Line::cmd(43, "ON", &[]), Line::cmd(10, "ROOM_ON", &[])]);
    let v = l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(dead(&l), 2, "{v}");
    assert!(said(&v).iter().any(|t| t.contains("Pad") && t.contains("lines that were not in it before")), "{v}");
    let l = Lab::lived_in();
    // It was not emptied before the removal either.
    l.b.house.lock().unwrap().deaf = vec!["RemoveCodeItem"];
    l.ok("remove", json!({ "id": 53, "keep_copy": false })).await;
    let v = l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    assert!(dead(&l) > 0);
    assert!(said(&v).iter().any(|t| t.contains("Pad") && t.contains("did not let go of it")), "{v}");
}
/// #48 as it is on a controller: the lamp had a behavior and colors of its own, the connection locks the colors, and they stay
/// locked when the lamp does what it did and has the same colors again. That is named, and only when it is so.
#[tokio::test(flavor = "multi_thread")]
async fn colors_that_stay_locked_are_named() {
    for (led, locks) in [(2, true), (2, false), (0, true)] {
        let mut h = House::new();
        h.links.push((31, 303, 41, 1, "BUTTON_LINK".into()));
        h.leds = vec![(31, 1, led, "0000ff".into(), "000000".into())];
        h.locks = locks;
        if led == 0 { h.unlocked = vec![(31, 1)] }
        h.items.iter_mut().find(|i| i.id == 43).unwrap().file = "light_v2.c4i".into();
        let l = Lab::with(h);
        let was = l.b.whole();
        l.run("find", "swap", json!({ "from": 41, "to": 43, "confirm": true })).await.unwrap_or_else(|e| panic!("{}", e.message));
        let v = l.undo().await.unwrap_or_else(|e| panic!("undo: {}", e.message));
        let (said, not) = (said(&v), differs(&was, &l.b.whole()));
        assert_eq!(said.iter().filter(|s| s.contains("Keypad") && s.contains("colors are locked now")).count(), usize::from(locks), "{led} {locks}: {said:#?}");
        assert_eq!((said.len(), not.is_empty()), (usize::from(locks), !locks), "{led} {locks}: {said:#?} {not:#?}");
    }
}
/// Two buttons of a keypad stay behind when their lights go, one with a color of its own that a person gave it after it was
/// connected. The connections that come back change the lamps, and the undo puts that right.
#[tokio::test(flavor = "multi_thread")]
async fn a_light_that_comes_back_leaves_the_lamp_of_its_button_as_it_was() {
    let mut h = House::new();
    let (_, light) = h.device(10, "Reading Lamp", "lamp.c4i");
    h.links.push((31, 303, light, 1, "BUTTON_LINK".into()));
    h.leds = vec![(31, 1, 2, "00ff00".into(), "101010".into())];
    let b = Bench::new(h);
    let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_system), op_set!(c4_area_agents), op_set!(c4_area_programming), op_set!(c4_area_connections)]);
    let l = Lab { b, p };
    let lamp = || l.b.whole().into_iter().filter(|x| x.contains("lamp 1")).collect::<Vec<_>>();
    let was = lamp();
    let whole = l.b.whole();
    l.ok("remove", json!({ "id": light, "keep_copy": false })).await;
    l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!((lamp(), differs(&whole, &l.b.whole())), (was, vec![]));
}
/// The television first, then the room, taken back one after the other.
#[tokio::test(flavor = "multi_thread")]
async fn a_television_and_then_its_room_come_back_in_two_steps() {
    let l = Lab::lived_in();
    let was = l.b.whole();
    l.ok("remove", json!({ "id": 51, "keep_copy": false })).await;
    let between = l.settled();
    l.ok("remove", json!({ "id": 10, "keep_copy": false })).await;
    let v = l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    let dead = |l: Vec<String>| -> Vec<String> { l.into_iter().filter(|x| !x.contains("GONE")).collect() };
    assert_eq!((differs(&dead(between), &dead(l.settled())), said(&v)), (vec![], vec![]));
    let v = l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!((differs(&was, &l.settled()), said(&v)), (vec![], vec![]));
}
/// The first television brings "Cable TV" and "UHF/VHF" along a moment after it was added: they go with its undo, and the room
/// that was made for it can be undone too.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_television_brings_along_a_moment_later_goes_with_its_undo() {
    let mut h = House::new();
    h.tells = true;
    let l = Lab::new(h);
    let bands = |l: &Lab| l.b.whole().iter().filter(|x| x.ends_with("7 rf_cable.c4i") || x.ends_with("7 rf_uhf_vhf.c4i")).count();
    let come = async |l: &Lab, n: usize| for i in 0.. { if bands(l) == n { break } assert!(i < 100, "{:#?}", l.b.whole()); tokio::time::sleep(std::time::Duration::from_millis(50)).await };
    let was = l.b.whole();
    let room = l.ok("add_location", json!({ "kind": "room", "parent": 4, "name": "Attic" })).await["id"].as_i64().unwrap();
    let empty = l.b.whole();
    l.ok("add_device", json!({ "parent": room, "driver": "tv.c4i", "name": "TV" })).await;
    come(&l, 2).await;
    for _ in 0..2 {
        l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
        assert_eq!(differs(&empty, &l.b.whole()), [""; 0]);
        l.redo().await.unwrap_or_else(|e| panic!("{}", e.message));
        come(&l, 2).await;
    }
    // A second television in the room uses them: they stay with it.
    l.ok("add_device", json!({ "parent": room, "driver": "tv.c4i", "name": "Other TV" })).await;
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(bands(&l), 2, "the first one still has them");
    for _ in 0..2 { l.undo().await.unwrap_or_else(|e| panic!("{}", e.message)); }
    assert_eq!(differs(&was, &l.b.whole()), [""; 0]);
}
/// The same when the television was added on the Drivers page.
#[tokio::test(flavor = "multi_thread")]
async fn a_television_from_the_drivers_page_goes_with_all_it_brought_along() {
    let mut h = House::new();
    h.tells = true;
    let l = Lab::new(h);
    let bands = |l: &Lab| l.b.whole().iter().filter(|x| x.ends_with("7 rf_cable.c4i") || x.ends_with("7 rf_uhf_vhf.c4i")).count();
    let room = l.ok("add_location", json!({ "kind": "room", "parent": 4, "name": "Attic" })).await["id"].as_i64().unwrap();
    let was = l.b.whole();
    let v = c4_area_drivers::project::add_device(&l.b.ctx, room, "TV", "tv.c4i", false, false, None, None).await.unwrap_or_else(|e| panic!("{}", e.message));
    for i in 0.. { if bands(&l) == 2 { break } assert!(i < 100, "{:#?}", l.b.whole()); tokio::time::sleep(std::time::Duration::from_millis(50)).await }
    let u = &v["undo"][0];
    assert_eq!((u["area"].as_str(), u["op"].as_str()), (Some("system"), Some("remove")), "{v}");
    l.ok("remove", u["args"].clone()).await;
    assert_eq!(differs(&was, &l.b.whole()), [""; 0]);
}
/// Cable TV stood in the house before: it stays, whoever feeds it now.
#[tokio::test(flavor = "multi_thread")]
async fn a_source_that_was_there_before_is_never_taken_out() {
    for place in [10, 11] {
        let mut h = lived_in();
        h.put(70, place, 7, "Cable TV", "rf_cable.c4i");
        h.links.push((70, 1000, 51, 3001, "RF_CABLE".into()));
        let mut l = Lab::lived_in();
        l.b = Bench::new(h);
        l.p = Program::new(l.b.ctx.clone(), vec![op_set!(c4_area_system), op_set!(c4_area_agents), op_set!(c4_area_programming), op_set!(c4_area_connections)]);
        let was = l.b.whole();
        for id in [51, 10] {
            l.ok("remove", json!({ "id": id, "keep_copy": false })).await;
            let v = l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
            assert_eq!((differs(&was, &l.settled()), said(&v)), (vec![], vec![]), "in {place}, {id}");
            if id == 51 { continue }
        }
    }
}
/// `not_back` is never empty when something is not as it was: each kind of call is accepted and not done, or refused.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_controller_does_not_take_is_named() {
    for (way, call) in [("deaf", "RemoveBinding"), ("refuse", "RemoveBinding"), ("deaf", "AddBinding"), ("refuse", "AddBinding"), ("deaf", "AddCodeItem"), ("refuse", "AddCodeItem"), ("deaf", "RemoveCodeItem"), ("deaf", "RemoveItem"), ("refuse", "RemoveItem"), ("deaf", "ADD_MEMBERS"), ("deaf", "SET_LIGHT_SCENE_ORDER")] {
        let l = Lab::lived_in();
        let was = l.b.whole();
        // The order of a scene menu only shows with two in it.
        if call == "SET_LIGHT_SCENE_ORDER" { l.b.house.lock().unwrap().menus = vec![(10, vec![], vec![0])]; }
        let was = if call == "SET_LIGHT_SCENE_ORDER" { l.b.house.lock().unwrap().menus = vec![(10, vec![0], vec![])]; l.b.whole() } else { was };
        let set = || { let mut h = l.b.house.lock().unwrap(); if way == "deaf" { h.deaf = vec![call] } else { h.refuse = vec![call] } };
        // Scripts are emptied before the removal, so this one has to be so by then.
        if call == "RemoveCodeItem" { set() }
        l.ok("remove", json!({ "id": 10, "keep_copy": false })).await;
        set();
        let r = l.undo().await;
        let wrong = differs(&was, &l.b.whole());
        assert!(!wrong.is_empty(), "{way} {call}: the test proves nothing");
        if let Ok(v) = r { assert!(!said(&v).is_empty(), "{way} {call}: {wrong:#?}") }
    }
}
/// #75: the scripts of what goes are emptied first, so none stays under a number that is nothing. A removal that does not
/// happen leaves the house as it was, scripts and all.
#[tokio::test(flavor = "multi_thread")]
async fn no_dead_script_stays_and_a_failed_delete_changes_nothing() {
    let on = |l: &Lab| l.b.house.lock().unwrap().events.iter().filter(|e| e.device == 53).map(|e| e.steps.len()).sum::<usize>();
    let l = Lab::lived_in();
    let was = l.b.whole();
    assert!(on(&l) > 0, "the test proves nothing");
    l.ok("remove", json!({ "id": 10, "keep_copy": false })).await;
    l.settled();
    assert_eq!(on(&l), 0);
    let v = l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!((differs(&was, &l.settled()), said(&v)), (vec![], vec![]));
    for way in ["deaf", "refuse"] {
        let l = Lab::lived_in();
        let was = l.b.whole();
        { let mut h = l.b.house.lock().unwrap(); if way == "deaf" { h.deaf = vec!["RemoveItem"] } else { h.refuse = vec!["RemoveItem"] } }
        let e = l.run("system", "remove", json!({ "id": 10, "keep_copy": false })).await.unwrap_err();
        assert!(l.b.house.lock().unwrap().calls.iter().any(|c| c == "RemoveCodeItem"), "{way}: the test proves nothing");
        assert_eq!(differs(&was, &l.settled()), [""; 0], "{way}: {}", e.message);
        // And when they cannot be given back, that is said.
        let l = Lab::lived_in();
        { let mut h = l.b.house.lock().unwrap(); h.refuse = vec!["RemoveItem", "AddCodeItem"] }
        let e = l.run("system", "remove", json!({ "id": 10, "keep_copy": false })).await.unwrap_err();
        assert!(e.message.contains("could not be given back") && e.message.contains("Pad"), "{}", e.message);
    }
}
/// The answer of a delete says which scripts are about nothing from then on, and changes none of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_names_the_scripts_that_point_at_nothing() {
    let l = Lab::lived_in();
    let v = l.ok("remove", json!({ "id": 10, "keep_copy": false })).await;
    let left = v["points_at_nothing"].as_array().unwrap();
    let text = v["points_at_nothing"].to_string();
    assert!(left.iter().any(|x| x["script"].as_str().unwrap().contains("House Asleep") && x["steps"].to_string().contains("ROOM_OFF of item 10") && !x["steps"].to_string().contains("item 11") && x["of_what_went"] == false), "{text}");
    assert!(left.iter().all(|x| x["of_what_went"] == false), "the script of the keypad went with it: {text}");
    assert!(left.iter().any(|x| x["on"] == "Keypad (Den)" && x["steps"].to_string().contains("SELECT")), "the steps are named: {text}");
    assert!(!l.b.house.lock().unwrap().calls.iter().any(|c| c == "UpdateCodeItemCommand"));
    // Nothing is about this one.
    let l = Lab::lived_in();
    assert_eq!(l.ok("remove", json!({ "id": 67, "keep_copy": false })).await["points_at_nothing"].as_array().unwrap().len(), 0);
}
/// Somebody wrote in the script of a macro while the room was gone: it stays as they made it, and that is told.
#[tokio::test(flavor = "multi_thread")]
async fn a_script_that_somebody_changed_since_is_left_and_named() {
    let l = Lab::lived_in();
    l.ok("remove", json!({ "id": 10, "keep_copy": false })).await;
    let mine = { let mut h = l.b.house.lock().unwrap(); h.script(MACROS, 1, vec![Line::cmd(43, "OFF", &[])]); h.scripts().into_iter().find(|s| s.contains("House Asleep")).unwrap() };
    let v = l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    assert!(l.b.whole().contains(&mine));
    assert!(said(&v).iter().any(|t| t.contains("House Asleep") && t.contains("changed since")), "{v}");
}
/// What plays in a room plays there again: an announcement and a media scene name the room by its number.
#[tokio::test(flavor = "multi_thread")]
async fn announcements_and_media_scenes_play_in_the_room_again() {
    let l = Lab::lived_in();
    for (op, args) in [("announcement_save", json!({ "name": "Dinner Time", "sound": "chime.mp3", "rooms": [{ "id": 10, "volume": 30 }, { "id": 11, "volume": 20 }], "priority": 1 })), ("media_scene_save", json!({ "name": "Party", "one_volume": true, "volume": 25, "rooms": [{ "id": 10, "source": true, "volume": true }, { "id": 11, "source": true }] }))] {
        l.run("agents", op, args).await.unwrap_or_else(|e| panic!("{op}: {}", e.message));
    }
    l.ok("remove", json!({ "id": 10, "keep_copy": false })).await;
    let v = l.undo().await.unwrap_or_else(|e| panic!("{}", e.message));
    let now = l.id("Kitchen").to_string();
    let h = l.b.house.lock().unwrap();
    for agent in [ANNOUNCE, MEDIA] { assert!(h.records.iter().find(|r| r.0 == agent).unwrap().2.to_xml().contains(&now), "{agent}: {v}") }
    assert_eq!(said(&v), [""; 0]);
}
/// The controller stands still while a delete writes down what Undo needs: nothing is removed, as nothing could bring it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_controller_that_stands_still_before_a_delete_loses_nothing() {
    let one = async |call: &'static str| {
        let l = Lab::lived_in();
        let was = l.b.whole();
        l.b.house.lock().unwrap().mute = Some(call);
        let e = l.run("system", "remove", json!({ "id": 10, "keep_copy": false })).await.unwrap_err();
        let mut h = l.b.house.lock().unwrap();
        h.mute = None;
        assert!(!h.calls.iter().any(|c| c.starts_with("Remove")), "{call}: {:?}", h.calls);
        drop(h);
        assert_eq!(differs(&was, &l.settled()), [""; 0], "{call}: {}", e.message);
        // What did not answer is left alone for up to half a minute.
        tokio::time::sleep(std::time::Duration::from_secs(31)).await;
        l.ok("remove", json!({ "id": 10, "keep_copy": false })).await;
        l.undo().await.unwrap_or_else(|e| panic!("{call}: {}", e.message));
        assert_eq!(differs(&was, &l.settled()), [""; 0], "{call}");
        e.message
    };
    let (code, links, scenes) = tokio::join!(one("name=\"GetAllCodeItems\""), one("name=\"GetBindingsByDevice\""), one("GET_SCENE_LIST"));
    assert!(code.contains("Nothing was removed") && code.contains("the scripts") && !code.contains("may have happened"), "{code}");
    assert!([&links, &scenes].iter().all(|t| t.contains("Nothing was removed")), "{links}\n{scenes}");
}
