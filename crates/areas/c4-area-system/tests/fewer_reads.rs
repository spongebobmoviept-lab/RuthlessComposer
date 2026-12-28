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

/// What every driver declares is the longest answer there is. After one device came or went only that one is asked, and
/// Programming offers the same as when all of them are.
#[tokio::test(flavor = "multi_thread")]
async fn programming_asks_only_a_new_device_what_it_can_do() {
    let start = || { let b = Bench::new(House { tells: true, ..House::new() }); let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_system), op_set!(c4_area_programming)]); (b, p) };
    async fn run(p: &Program, area: &str, op: &str, args: c4_ctx::Value) -> c4_ctx::Value { Box::pin(p.run(area, op, args, Run::ai(0))).await.unwrap_or_else(|e| panic!("{op}: {}", e.message)) }
    let (b, p) = start();
    let calls = |b: &Bench| { let mut h = b.house.lock().unwrap(); let c = std::mem::take(&mut h.calls); (c.iter().filter(|c| *c == "GetItems").count(), c.iter().filter(|c| *c == "GetMultipleItems").count()) };
    run(&p, "programming", "actions", json!({ "id": 41 })).await;
    calls(&b);
    let id = run(&p, "system", "add_device", json!({ "parent": 11, "driver": "lamp.c4i", "name": "New Lamp" })).await["id"].as_i64().unwrap();
    // The notices of the change arrive on their own.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    b.ctx.items().await.unwrap();
    calls(&b);
    let offered = run(&p, "programming", "actions", json!({ "id": id })).await;
    let (whole, some) = calls(&b);
    assert!(whole == 0 && some <= 2, "{whole} {some}");
    b.ctx.invalidate("programming:");
    assert_eq!(offered, run(&p, "programming", "actions", json!({ "id": id })).await);
    assert!(calls(&b).0 >= 1, "now all are asked");
    run(&p, "system", "remove", json!({ "id": id, "keep_copy": false })).await;
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    b.ctx.items().await.unwrap();
    calls(&b);
    let left = run(&p, "programming", "actions", json!({ "id": 41 })).await;
    assert_eq!(calls(&b).0, 0);
    b.ctx.invalidate("programming:");
    assert_eq!(left, run(&p, "programming", "actions", json!({ "id": 41 })).await);
}

/// A driver that is still starting declares nothing yet. Its events and commands come with the next change, and by themselves.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_starts_slowly_is_asked_again() {
    async fn run(p: &Program, area: &str, op: &str, args: c4_ctx::Value) -> c4_ctx::Value { Box::pin(p.run(area, op, args, Run::ai(0))).await.unwrap_or_else(|e| panic!("{op}: {}", e.message)) }
    let b = Bench::new(House { tells: true, ..House::new() });
    let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_system), op_set!(c4_area_programming)]);
    run(&p, "programming", "events", json!({ "id": 41 })).await;
    let add = |name: &'static str| { let p = &p; async move { run(p, "system", "add_device", json!({ "parent": 11, "driver": "lamp.c4i", "name": name })).await["id"].as_i64().unwrap() } };
    let glows = |id: i64| { let p = &p; async move { run(p, "programming", "events", json!({ "id": id })).await.to_string().contains("Glowed") } };
    let starts = |id: i64| b.house.lock().unwrap().declares.push((id, "<control>light_v2</control><events><event><id>7</id><name>Glowed</name><description>NAME glowed</description></event></events>".into()));
    let one = add("One").await;
    assert!(!glows(one).await);
    starts(one);
    let two = add("Two").await;
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(glows(one).await, "with the next change");
    assert!(!glows(two).await);
    starts(two);
    // Nobody does anything any more.
    tokio::time::sleep(std::time::Duration::from_millis(9000)).await;
    assert!(glows(two).await, "by itself");
}
