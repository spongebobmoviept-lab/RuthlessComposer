//! #47: the volumes a room starts with, taken back, against the stand-in house of `c4-ctx/tests/house`.
#[path = "../../../c4-ctx/tests/house/mod.rs"]
mod house;
use c4_ctx::{json, op_set, Program, Run};
use house::{differs, Bench, House};

#[tokio::test(flavor = "multi_thread")]
async fn the_volumes_of_a_room_can_be_taken_back() {
    let mut h = House::new();
    h.volumes.insert(10, (false, 35, 40, true));
    let b = Bench::new(h);
    let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_media)]);
    for args in [json!({ "room": 10, "audio": 20 }), json!({ "room": 10, "use_defaults": true, "video": 55, "mute_when_paused": false, "audio": 0 })] {
        let was = b.whole();
        Box::pin(p.run("media", "room_volumes", args.clone(), Run::ai(0))).await.unwrap_or_else(|e| panic!("{}", e.message));
        let done = b.whole();
        assert_ne!(was, done);
        for _ in 0..2 {
            Box::pin(p.undo(true, Run::ai(0))).await.unwrap_or_else(|e| panic!("undo {args}: {}", e.message));
            assert_eq!(differs(&was, &b.whole()), [""; 0], "{args}");
            Box::pin(p.undo(false, Run::ai(0))).await.unwrap_or_else(|e| panic!("redo {args}: {}", e.message));
            assert_eq!(differs(&done, &b.whole()), [""; 0], "{args}");
        }
    }
}
/// A room that does not say what it had is not given something that was guessed.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_not_known_before_is_not_taken_back() {
    let b = Bench::new(House::new());
    let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_media)]);
    let v = Box::pin(p.run("media", "room_volumes", json!({ "room": 11, "audio": 20 }), Run::ai(0))).await.unwrap_or_else(|e| panic!("{}", e.message));
    assert!(v["undo"].is_null() && v["note"].as_str().unwrap().contains("cannot be taken back"), "{v}");
}
