//! The undo list against a stand-in controller on 127.0.0.1: numbers that change, and a project that is replaced.
mod house;
use c4_ctx::{OpSet, Program, Run};
use c4_ctx::{json, AreaError, OpInfo};
use house::{Bench, House};

/// A house of scenes that hands out the lowest free number, as the controller does.
fn scenes() -> OpSet {
    static HOUSE: std::sync::Mutex<Vec<(i64, String)>> = std::sync::Mutex::new(Vec::new());
    const OPS: &[OpInfo] = &[OpInfo::write("scene_add", "Add a scene"), OpInfo::write("scene_delete", "Delete a scene"), OpInfo::write("scene_rename", "Rename a scene"), OpInfo::write("entry_back", "Make it again"), OpInfo::read("scenes", "All")];
    OpSet {
        key: "agents",
        ops: OPS,
        dispatch: |op, a, _| {
            Box::pin(async move {
                let mut h = HOUSE.lock().unwrap();
                let name = || a["name"].as_str().unwrap().to_string();
                let id = a["scene_id"].as_i64().unwrap_or(-1);
                let at = h.iter().position(|s| s.0 == id);
                let gone = || AreaError::not_found(format!("There is no scene {id}."));
                let free = (0..).find(|n| h.iter().all(|s| s.0 != *n)).unwrap();
                match op.as_str() {
                    "scene_add" => { h.push((free, name())); Ok(json!({ "scene_id": free, "undo": [{ "op": "scene_delete", "args": { "scene_id": free } }] })) }
                    "entry_back" => { h.push((free, name())); Ok(json!({ "renumbered": [{ "family": "scene", "was": a["was"], "is": free }], "undo": [{ "op": "scene_delete", "args": { "scene_id": free } }] })) }
                    "scene_delete" => { let s = h.remove(at.ok_or_else(gone)?); Ok(json!({ "undo": [{ "op": "entry_back", "args": { "family": "scene", "was": s.0, "name": s.1 } }] })) }
                    "scene_rename" => { let s = &mut h[at.ok_or_else(gone)?]; let old = std::mem::replace(&mut s.1, name()); Ok(json!({ "undo": [{ "op": "scene_rename", "args": { "scene_id": id, "name": old } }] })) }
                    _ => { let mut l: Vec<&str> = h.iter().map(|s| s.1.as_str()).collect(); l.sort(); Ok(json!(l)) }
                }
            })
        },
    }
}

/// Two scenes are deleted and come back with each other's numbers. What was done to each before goes back on the
/// right one, and all of it can be done again and taken back again.
#[tokio::test(flavor = "multi_thread")]
async fn undo_and_redo_follow_what_came_back_under_another_number() {
    let b = Bench::new(House::new());
    let p = Program::new(b.ctx.clone(), vec![scenes()]);
    let ai = Run::ai(0);
    for (op, a) in [
        ("scene_add", json!({ "name": "Hall" })), ("scene_add", json!({ "name": "Movie" })), ("scene_add", json!({ "name": "Dinner" })),
        ("scene_rename", json!({ "scene_id": 1, "name": "Cinema" })), ("scene_rename", json!({ "scene_id": 2, "name": "Supper" })),
        ("scene_delete", json!({ "scene_id": 1 })), ("scene_delete", json!({ "scene_id": 2 })),
    ] { p.run("agents", op, a, ai).await.unwrap(); }
    let now = || async { p.run("agents", "scenes", json!({}), ai).await.unwrap() };
    for _ in 0..2 {
        let mut seen = vec![now().await];
        for _ in 0..7 { p.undo(true, ai).await.unwrap(); seen.push(now().await); }
        assert_eq!(seen, [json!(["Hall"]), json!(["Hall", "Supper"]), json!(["Cinema", "Hall", "Supper"]), json!(["Cinema", "Dinner", "Hall"]), json!(["Dinner", "Hall", "Movie"]), json!(["Hall", "Movie"]), json!(["Hall"]), json!([])]);
        let mut again = vec![now().await];
        for _ in 0..7 { p.undo(false, ai).await.unwrap(); again.push(now().await); }
        seen.reverse();
        assert_eq!(again, seen);
    }
}
