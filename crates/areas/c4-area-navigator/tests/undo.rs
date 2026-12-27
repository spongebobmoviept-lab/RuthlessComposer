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
