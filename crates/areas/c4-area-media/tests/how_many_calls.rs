//! #41: the Media page of a big house. Over a remote connection the whole project takes about two seconds, and in a house that
//! is lived in the controller tells all the time that the data of some item changed.
#[path = "../../../c4-ctx/tests/house/mod.rs"]
#[allow(dead_code)]
mod house;
use c4_ctx::{json, op_set, Program, Run};
use house::{Bench, House};

#[tokio::test(flavor = "multi_thread")]
async fn the_page_reads_the_project_once() {
    let b = Bench::new(House { tells: true, media: "3.4.3", ..House::new() });
    let p = Program::new(b.ctx.clone(), vec![op_set!(c4_area_media)]);
    let whole = || std::mem::take(&mut b.house.lock().unwrap().calls).iter().filter(|c| *c == "GetItems").count();
    for op in ["overview", "playlists", "media_counts", "matrix"] {
        Box::pin(p.run("media", op, json!({}), Run::ai(0))).await.unwrap_or_else(|e| panic!("{op}: {}", e.message));
        // A lamp says something new about itself.
        b.house.lock().unwrap().notices.extend([("OnItemDataChanged", 41), ("OnDeviceDataChanged", 41)]);
        b.ctx.call("GetVersionInfo", &[]).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    }
    assert_eq!(whole(), 1);
    // Another name does count.
    b.house.lock().unwrap().items.iter_mut().find(|i| i.id == 11).unwrap().name = "Study".into();
    b.house.lock().unwrap().notices.push(("OnItemNameChanged", 11));
    b.ctx.call("GetVersionInfo", &[]).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    let v = Box::pin(p.run("media", "matrix", json!({ "fresh": true }), Run::ai(0))).await.unwrap();
    assert!(v["rooms"].as_array().unwrap().iter().any(|r| r["name"] == "Study"), "{v}");
}
