//! #41: over a remote connection every call takes its time, and the whole project more than a second. So the calls of the
//! everyday changes are counted here, and none may take more than it does today. The stand-in house tells of its changes, as
//! a controller does: what was read before such a notice is old.
#[path = "../../../c4-ctx/tests/house/mod.rs"]
#[allow(dead_code)]
mod house;
use c4_ctx::{json, op_set, Program, Run, Value};
use house::{differs, Bench, House, Line};
use std::collections::BTreeMap;

struct Lab { b: Bench, p: Program }
impl Lab {
    fn new() -> Lab {
        let mut h = House { tells: true, ..House::new() };
        h.script(31, 1, vec![Line::cmd(41, "TOGGLE", &[]), Line::cmd(43, "ON", &[])]);
        h.script(41, 1, vec![Line::cmd(43, "ON", &[])]);
        // A room with one device in it.
        h.put(12, 4, 8, "Hall", "roomdevice.c4i");
        h.put(44, 12, 6, "lamp.c4i", "lamp.c4i");
        h.put(45, 44, 7, "Hall Lamp", "light_v2.c4i");
        h.links.push((31, 303, 45, 1, "BUTTON_LINK".into()));
        let b = Bench::new(h);
        let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_system), op_set!(c4_area_agents), op_set!(c4_area_programming), op_set!(c4_area_connections), op_set!(c4_area_find)]);
        Lab { b, p }
    }
    /// The calls since the last look, by name.
    fn calls(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for c in std::mem::take(&mut self.b.house.lock().unwrap().calls) { *out.entry(c).or_default() += 1 }
        out
    }
    async fn run(&self, op: &str, args: Value) -> Value { Box::pin(self.p.run("system", op, args, Run::ai(0))).await.unwrap_or_else(|e| panic!("{op}: {}", e.message)) }
    async fn undo(&self, undo: bool) { let v = Box::pin(self.p.undo(undo, Run::ai(0))).await.unwrap_or_else(|e| panic!("{undo}: {}", e.message)); if undo { assert_eq!(v["not_back"], json!([])) } }
}

/// The most that each may take: all calls, and of these the whole project, all scripts and all connections. `do`, `undo`, and
/// `redo`. A number that has to grow is a decision: on a real house over a remote connection the whole project takes about
/// 1.5 s and every other call about 0.14 s. After a device went, its lines in other scripts are looked for until the
/// controller took them out; that depends on the moment, so there are two looks to spare.
type Most = [[usize; 4]; 3];
#[tokio::test(flavor = "multi_thread")]
async fn no_change_takes_more_calls_than_it_did() {
    let all: [(&str, &str, Value, Most); 4] = [
        ("add a room", "add_location", json!({ "kind": "room", "parent": 4, "name": "Attic" }), [[3, 1, 0, 0], [5, 2, 1, 1], [4, 2, 0, 0]]),
        ("add a device", "add_device", json!({ "parent": 11, "driver": "lamp.c4i", "name": "New Lamp" }), [[5, 1, 0, 0], [5, 2, 1, 1], [6, 2, 0, 0]]),
        ("delete a device", "remove", json!({ "id": 41, "keep_copy": false }), [[64, 1, 7, 0], [42, 3, 5, 2], [65, 2, 7, 0]]),
        ("delete a room", "remove", json!({ "id": 12, "keep_copy": false }), [[53, 1, 1, 0], [69, 4, 4, 2], [54, 2, 1, 0]]),
    ];
    let mut over = Vec::new();
    for (what, op, args, most) in all {
        let l = Lab::new();
        let was = l.b.whole();
        // The page is open: the project is known.
        l.b.ctx.items().await.unwrap();
        l.calls();
        let mut look = |step: &str, most: [usize; 4]| {
            let c = l.calls();
            let of = |n: &str| c.get(n).copied().unwrap_or(0);
            // An agent's command is written down beside its SendToDevice.
            let methods = ["Get", "Add", "Remove", "Edit", "Move", "SendTo", "Update", "Enable", "New"];
            let all: usize = c.iter().filter(|(k, _)| methods.iter().any(|m| k.starts_with(m)) && !k.contains('_') && *k != "GetTimers").map(|x| x.1).sum();
            let now = [all, of("GetItems"), of("GetAllCodeItems"), of("GetBindings")];
            println!("{what:16} {step:6} {now:?}");
            if now.iter().zip(most).any(|(n, m)| *n > m) { over.push(format!("{what}, {step}: {now:?} instead of {most:?}: {c:?}")) }
        };
        l.run(op, args).await;
        look("do", most[0]);
        l.undo(true).await;
        look("undo", most[1]);
        l.b.house.lock().unwrap().settle();
        assert_eq!(differs(&was, &l.b.whole()), [""; 0], "{what}");
        l.calls();
        l.undo(false).await;
        look("redo", most[2]);
        l.undo(true).await;
        look("undo 2", most[1]);
    }
    assert!(over.is_empty(), "{}", over.join("\n"));
}
/// #156: before a delete every room of the house was asked for its menus, which took 13 to 18 seconds in a house of 45 rooms
/// over a remote connection. Only a room that shows the light or stores something about it has to be asked, and what the rooms
/// store is read once for all devices. The way back is the same as before: where it was shown it is shown again, in its place.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_in_a_large_house_does_not_ask_every_room() {
    let mut h = House { tells: true, ..House::new() };
    for n in 0..40 { h.put(200 + n, 4, 8, &format!("Room {n}"), "roomdevice.c4i"); }
    for n in 0..3 {
        h.put(300 + 2 * n, 200, 6, "lamp.c4i", "lamp.c4i");
        h.put(301 + 2 * n, 300 + 2 * n, 7, &format!("Lamp {n}"), "light_v2.c4i");
    }
    h.put(400, 201, 6, "lamp.c4i", "lamp.c4i");
    h.put(401, 400, 7, "Other Lamp", "light_v2.c4i");
    // A number is never given out twice.
    h.next = 1000;
    // One room shows a lamp of the other one, between two more; one shows the lamps in an order of its own; one hid its own.
    h.lights = Some(BTreeMap::from([(205, vec![(303, false), (301, false), (401, false)]), (200, vec![(305, false), (301, false), (303, true)])]));
    let b = Bench::new(h);
    let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_system), op_set!(c4_area_agents), op_set!(c4_area_programming), op_set!(c4_area_connections), op_set!(c4_area_find)]);
    b.ctx.items().await.unwrap();
    // What every room offers, by name: the shown ones in order, the hidden ones in any.
    let menus = || {
        let h = b.house.lock().unwrap();
        let mut all: Vec<(String, Vec<String>, std::collections::BTreeSet<String>)> = h.items.iter().filter(|i| i.ty == 8).map(|r| {
            let of = |hidden: bool| h.lights_of(r.id).into_iter().filter(move |l| l.1 == hidden).map(|l| h.at(l.0).unwrap().name.clone()).collect::<Vec<_>>();
            (r.name.clone(), of(false), of(true).into_iter().collect())
        }).collect();
        all.sort();
        all
    };
    let count = |what: &str| {
        let calls = std::mem::take(&mut b.house.lock().unwrap().calls);
        let of = |n: &str| calls.iter().filter(|c| *c == n).count();
        println!("{what}: {} calls, {} for lights, {} for several items", calls.len(), of("GET_LIGHT_DEVICES"), of("GetMultipleItems"));
        assert!(of("get_announcements") > 0 || what == "before", "{what}: the announcements of the room are looked at");
        assert_eq!(of("IS_DIGITAL_AUDIO_ENABLED"), 0, "{what}: every room was asked for its sound");
        (of("GET_LIGHT_DEVICES"), of("GetMultipleItems"))
    };
    let was = menus();
    count("before");
    Box::pin(p.run("system", "remove", json!({ "id": 200, "keep_copy": false }), Run::ai(0))).await.unwrap_or_else(|e| panic!("{}", e.message));
    let (lights, several) = count("delete");
    assert_ne!(was, menus());
    let v = Box::pin(p.undo(true, Run::ai(0))).await.unwrap_or_else(|e| panic!("{}", e.message));
    let back = count("undo");
    assert_eq!(v["not_back"], json!([]));
    b.house.lock().unwrap().settle();
    assert_eq!(was, menus());
    assert!(lights <= 12, "{lights} questions for lights in a house of {} rooms", was.len());
    assert!(several <= 3, "{several} times what the rooms store");
    assert!(back.0 <= 40, "undo: {} questions for lights", back.0);
}
/// What the controller makes by itself after a television came back is seen by its notice, not by asking all the time.
#[tokio::test(flavor = "multi_thread")]
async fn what_comes_by_itself_is_waited_for_without_asking() {
    let l = Lab::new();
    let id = l.run("add_location", json!({ "kind": "room", "parent": 4, "name": "Attic" })).await["id"].as_i64().unwrap();
    l.run("add_device", json!({ "parent": id, "driver": "tv.c4i", "name": "Attic TV" })).await;
    tokio::time::sleep(std::time::Duration::from_millis(900)).await;
    let was = l.b.whole();
    assert!(was.iter().any(|w| w.contains("Attic/Cable TV")), "{was:?}");
    l.run("remove", json!({ "id": id, "keep_copy": false })).await;
    l.calls();
    l.undo(true).await;
    let c = l.calls();
    tokio::time::sleep(std::time::Duration::from_millis(900)).await;
    assert_eq!(differs(&was, &l.b.whole()), [""; 0]);
    println!("a room with a television {c:?}");
    assert!(c["GetItems"] <= 8, "{c:?}");
}
/// The words of a script that is about to go are the same, whether only its few devices are asked what they declare or the
/// whole house.
#[tokio::test(flavor = "multi_thread")]
async fn a_script_reads_the_same_from_the_small_question_and_from_the_whole() {
    use c4_area_programming::again;
    let l = Lab::new();
    let all = again::all(&l.b.ctx).await.unwrap();
    assert!(all.len() >= 2);
    l.calls();
    let few = Box::pin(again::read_out(&l.b.ctx, &all)).await.unwrap();
    assert_eq!(l.calls().get("GetMultipleItems"), Some(&1));
    Box::pin(l.p.run("programming", "all", json!({}), Run::ai(0))).await.unwrap_or_else(|e| panic!("{}", e.message));
    l.calls();
    let whole = Box::pin(again::read_out(&l.b.ctx, &all)).await.unwrap();
    assert_eq!(l.calls().get("GetMultipleItems"), None, "everything was read already");
    assert_eq!(few, whole);
}
