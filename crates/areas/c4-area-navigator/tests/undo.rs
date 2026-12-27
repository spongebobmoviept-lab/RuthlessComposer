//! #49: a menu that came from another room, taken back, against the stand-in house of `c4-ctx/tests/house`.
#[path = "../../../c4-ctx/tests/house/mod.rs"]
mod house;
use c4_ctx::{json, op_set, Program, Run};
use house::{differs, Bench, House};

#[tokio::test(flavor = "multi_thread")]
async fn a_menu_from_another_room_can_be_taken_back_with_what_was_hidden() {
    let mut h = House::new();
    for (id, name) in ["Hall", "Movie", "Dinner", "Party", "Night", "Away"].iter().enumerate() { h.scenes.push(House::new_scene(name, id as i64)) }
    h.menus = vec![(10, vec![3, 0], vec![5, 1, 4, 2]), (11, vec![1, 2, 5], vec![0, 3, 4])];
    let b = Bench::new(h);
    let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_navigator)]);
    let calls = [("menu_apply", json!({ "from": 11, "to": [10], "menus": ["scenes"] })), ("menu_set", json!({ "room": 10, "menu": "scenes", "devices": [{ "id": 4 }, { "id": 3, "hidden": true }] }))];
    for (op, args) in calls {
        let was = b.whole();
        Box::pin(p.run("navigator", op, args, Run::ai(0))).await.unwrap_or_else(|e| panic!("{op}: {}", e.message));
        let done = b.whole();
        assert_ne!(was, done);
        for _ in 0..2 {
            Box::pin(p.undo(true, Run::ai(0))).await.unwrap_or_else(|e| panic!("undo {op}: {}", e.message));
            assert_eq!(differs(&was, &b.whole()), [""; 0], "{op}");
            Box::pin(p.undo(false, Run::ai(0))).await.unwrap_or_else(|e| panic!("redo {op}: {}", e.message));
            assert_eq!(differs(&done, &b.whole()), [""; 0], "{op}");
        }
    }
}

/// To ask a room for a menu it has not made makes it, and nothing takes that back. So only the menus that are meant are
/// asked for, and when one of those was made, that is said.
#[tokio::test(flavor = "multi_thread")]
async fn a_menu_that_was_not_meant_is_not_made() {
    let mut h = House::new();
    for (id, name) in ["Hall", "Movie"].iter().enumerate() { h.scenes.push(House::new_scene(name, id as i64)) }
    h.menus = vec![(10, vec![1, 0], vec![]), (11, vec![0], vec![1])];
    let b = Bench::new(h);
    let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_navigator)]);
    let was = b.whole();
    Box::pin(p.run("navigator", "menu_apply", json!({ "from": 11, "to": [10], "menus": ["scenes"] }), Run::ai(0))).await.unwrap();
    assert_eq!(b.house.lock().unwrap().asked, []);
    Box::pin(p.undo(true, Run::ai(0))).await.unwrap();
    assert_eq!(differs(&was, &b.whole()), [""; 0]);
    let steps = || b.ctx.undo().titles(9).0;
    // The same once more is no change.
    Box::pin(p.run("navigator", "menu_apply", json!({ "from": 11, "to": [10], "menus": ["scenes"] }), Run::ai(0))).await.unwrap();
    let n = steps().len();
    Box::pin(p.run("navigator", "menu_apply", json!({ "from": 11, "to": [10], "menus": ["scenes"] }), Run::ai(0))).await.unwrap();
    assert_eq!(steps().len(), n);
    let v = Box::pin(p.run("navigator", "menu_apply", json!({ "from": 11, "to": [10], "menus": ["channels"] }), Run::ai(0))).await.unwrap();
    assert!(v["no_undo"].as_str().is_some_and(|t| t.contains("Kitchen") && t.contains("Den")), "{v}");
    assert!(steps()[0].contains("cannot be undone"), "{:?}", steps());
    // To make one on purpose is a mark as well, and only the first time.
    for more in [1, 0] {
        let n = steps().len();
        Box::pin(p.run("navigator", "menu_make", json!({ "room": 10, "menu": "music" }), Run::ai(0))).await.unwrap();
        assert_eq!(steps().len(), n + more, "{:?}", steps());
    }
}
