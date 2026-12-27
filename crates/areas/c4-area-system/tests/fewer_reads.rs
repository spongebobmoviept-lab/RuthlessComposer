//! #41: a copy and a put-back were slow on a small controller, because it was asked for the whole project twice for every device.
#[path = "../../../c4-ctx/tests/house/mod.rs"]
#[allow(dead_code)]
mod house;
use c4_ctx::{json, op_set, Program, Run};
use house::{Bench, House};

#[tokio::test(flavor = "multi_thread")]
async fn the_project_is_read_once_for_every_device() {
    let b = Bench::new(House::new());
    let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_system)]);
    let read = || { let mut h = b.house.lock().unwrap(); let n = h.calls.iter().filter(|c| *c == "GetItems").count(); h.calls.clear(); n };
    let devices = |room: i64| b.house.lock().unwrap().items.iter().filter(|i| i.parent == room && i.ty == 6).count();
    // A room with three devices: once before, once for the room, once for each device, and the proof at the end.
    let v = Box::pin(p.run("system", "copy", json!({ "ids": [11], "parent": 4, "name": "Copy" }), Run::ai(0))).await.unwrap_or_else(|e| panic!("{}", e.message));
    let n = read();
    assert!(devices(v["id"].as_i64().unwrap()) == 3 && n <= 7, "{n} times");
    Box::pin(p.run("system", "remove", json!({ "id": 11, "keep_copy": false }), Run::ai(0))).await.unwrap_or_else(|e| panic!("{}", e.message));
    read();
    Box::pin(p.undo(true, Run::ai(0))).await.unwrap_or_else(|e| panic!("{}", e.message));
    let n = read();
    let back = b.house.lock().unwrap().items.iter().find(|i| i.name == "Den").unwrap().id;
    assert!(devices(back) == 3 && n <= 15, "{n} times");
}
