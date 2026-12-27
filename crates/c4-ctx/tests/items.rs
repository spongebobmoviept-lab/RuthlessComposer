//! #41: the item tree is over a megabyte on a real house, so it is only read again when something can have changed it. What
//! was read before a change, ours or somebody else's, is never taken for the project of now.
#[allow(dead_code)]
mod house;
use c4_ctx::c4_core::Param;
use house::{Bench, House};
use std::time::Duration;

/// How often the whole tree was asked for since the last look.
fn reads(b: &Bench) -> usize { std::mem::take(&mut b.house.lock().unwrap().calls).iter().filter(|c| *c == "GetItems").count() }
/// Something that somebody else did: the controller tells of it a moment after an answer.
async fn told(b: &Bench, name: &'static str, id: i64) {
    b.house.lock().unwrap().notices.push((name, id));
    b.ctx.call("GetVersionInfo", &[]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;
}
async fn bench() -> Bench {
    let b = Bench::new(House { tells: true, ..House::new() });
    b.ctx.items().await.unwrap();
    assert_eq!(reads(&b), 1);
    b
}
async fn name(b: &Bench, id: i64) -> String { b.ctx.items().await.unwrap().by_id(id).unwrap().name.clone() }
async fn rename(b: &Bench, id: i64, name: &str) { b.ctx.call("EditItemName", &[Param::number("iditem", id), Param::string("name", name)]).await.unwrap(); }

#[tokio::test(flavor = "multi_thread")]
async fn it_is_read_once_while_nothing_changes() {
    let b = bench().await;
    for _ in 0..3 {
        b.ctx.items().await.unwrap();
        b.ctx.items_current().await.unwrap();
        b.ctx.items_sure().await.unwrap();
        b.ctx.items_named().await.unwrap();
    }
    assert_eq!(reads(&b), 0);
    b.ctx.items_fresh().await.unwrap();
    assert_eq!(reads(&b), 1, "the check before an undo always asks");
}
#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_ours_makes_it_old_at_once() {
    let b = bench().await;
    // Nobody forgets the tree here: the connection itself knows.
    rename(&b, 11, "Study").await;
    assert_eq!((name(&b, 11).await.as_str(), reads(&b)), ("Study", 1));
    // The notice of it comes after the new tree, and says nothing new.
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!((name(&b, 11).await.as_str(), reads(&b)), ("Study", 0));
}
#[tokio::test(flavor = "multi_thread")]
async fn a_change_while_it_is_read_makes_it_old() {
    let b = bench().await;
    for n in 0..5 {
        let new = format!("Study {n}");
        b.ctx.invalidate_items();
        let (_, ()) = tokio::join!(b.ctx.items(), rename(&b, 11, &new));
        assert_eq!(name(&b, 11).await, new);
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn what_somebody_else_changes_makes_it_old() {
    let b = bench().await;
    b.house.lock().unwrap().items.iter_mut().find(|i| i.id == 11).unwrap().name = "Study".into();
    told(&b, "OnItemNameChanged", 11).await;
    assert_eq!((name(&b, 11).await.as_str(), reads(&b)), ("Study", 1));
    for what in ["OnItemMoved", "OnItemDataChanged", "OnDeviceDataChanged", "OnItemSomething", "OnProjectChanged", "OnProjectLoaded"] {
        told(&b, what, 11).await;
        b.ctx.items().await.unwrap();
        assert_eq!(reads(&b), 1, "{what}");
        b.ctx.items().await.unwrap();
        assert_eq!(reads(&b), 0, "{what}: once");
    }
}
/// The data of some item changes all the time in a house that is lived in. A page that only names things goes by the names.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_that_only_names_things_is_not_read_again_for_their_data() {
    let b = bench().await;
    for what in ["OnItemDataChanged", "OnDeviceDataChanged"] {
        told(&b, what, 11).await;
        b.ctx.items_named().await.unwrap();
        assert_eq!(reads(&b), 0, "{what}");
    }
    b.ctx.items().await.unwrap();
    assert_eq!(reads(&b), 1, "that it was good enough for the names makes it no newer");
    for what in ["OnItemMoved", "OnProjectChanged"] {
        told(&b, what, 11).await;
        b.ctx.items_named().await.unwrap();
        assert_eq!(reads(&b), 1, "{what}");
    }
    rename(&b, 11, "Study").await;
    assert_eq!(b.ctx.items_named().await.unwrap().by_id(11).unwrap().name, "Study");
}
#[tokio::test(flavor = "multi_thread")]
async fn what_is_written_down_after_a_change_goes_by_a_tree_from_after_it() {
    let b = bench().await;
    let on = [Param::number("iddevice", 41), Param::string("data", "<devicecommand><command>ON</command><params></params></devicecommand>")];
    b.ctx.call("SendToDevice", &on).await.unwrap();
    b.ctx.items_current().await.unwrap();
    assert_eq!(reads(&b), 0, "a lamp that goes on is no other project");
    b.ctx.items_sure().await.unwrap();
    assert_eq!(reads(&b), 1, "but this one asks after any change");
}
#[tokio::test(flavor = "multi_thread")]
async fn without_notices_a_change_that_runs_asks_every_time() {
    let b = bench().await;
    b.ctx.call("UnregisterEventListener", &[]).await.unwrap();
    for _ in 0..2 {
        b.ctx.items_current().await.unwrap();
        b.ctx.items_sure().await.unwrap();
        assert_eq!(reads(&b), 2);
    }
}
