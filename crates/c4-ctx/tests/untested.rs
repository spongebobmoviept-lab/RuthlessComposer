//! #152: a controller with a version that nobody tried this program on yet can only be looked at, until a person allows changes.
#[allow(dead_code)]
mod house;
use c4_ctx::c4_core::Param;
use house::{Bench, House};
use serde_json::json;

async fn open(b: &Bench) -> serde_json::Value { let t = b.ctx.target().unwrap(); b.ctx.connect(&t.host, Some(t.port), None).await.unwrap(); b.ctx.status() }
async fn rename(b: &Bench, name: &str) -> Result<(), String> { b.ctx.call("EditItemName", &[Param::number("iditem", 10), Param::string("name", name)]).await.map(|_| ()).map_err(|e| e.code) }
fn runs(b: &Bench, version: &'static str) { b.house.lock().unwrap().version = version }

#[tokio::test(flavor = "multi_thread")]
async fn a_version_nobody_tried_is_look_only_until_a_person_says_otherwise() {
    let b = Bench::new(House { version: "4.9.0.800000-res", ..House::new() });
    let s = open(&b).await;
    assert_eq!((&s["read_only"], &s["untested"]), (&json!(true), &json!("4.9.0")));
    assert_eq!(rename(&b, "Galley").await, Err("read_only".into()));
    let why = b.ctx.before_change("EditItemName", "").unwrap_err().message;
    assert!(why.contains("not tested with Control4 4.9.0 yet"), "{why}");
    assert!(b.ctx.items().await.is_ok(), "looking is fine");
    // An open system is not marked for good by it: that is a person's own choice.
    assert!(!b.ctx.systems().list().unwrap()[0].read_only);

    b.ctx.set_read_only(false).unwrap();
    let s = b.ctx.status();
    assert_eq!((&s["read_only"], &s["untested"]), (&json!(false), &json!(null)));
    rename(&b, "Galley").await.unwrap();
    // It is remembered for this version, also for another build of it, and asked again for the next.
    for (version, untested) in [("4.9.0.800000-res", json!(null)), ("4.9.0.800777-res", json!(null)), ("4.9.1.1-res", json!("4.9.1")), ("4.3.0.766029-res", json!(null))] {
        runs(&b, version);
        b.ctx.disconnect().await;
        let s = open(&b).await;
        assert_eq!((&s["untested"], &s["read_only"]), (&untested, &json!(!untested.is_null())), "{version}");
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn a_mark_of_a_person_stays_beside_it() {
    let b = Bench::new(House { version: "4.3.0.766029-res", ..House::new() });
    assert_eq!(open(&b).await["read_only"], false);
    b.ctx.set_read_only(true).unwrap();
    runs(&b, "5.0.0");
    b.ctx.disconnect().await;
    let s = open(&b).await;
    assert_eq!((&s["read_only"], &s["untested"]), (&json!(true), &json!("5.0.0")));
    // Back to a version that is known: the person's own mark still holds.
    runs(&b, "4.3.0.766029-res");
    b.ctx.disconnect().await;
    let s = open(&b).await;
    assert_eq!((&s["read_only"], &s["untested"]), (&json!(true), &json!(null)));
}

/// The line ends while a change is on its way: the person is told that it may not have been done, and not only that the line is gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_that_was_cut_off_is_said_to_be_unsure() {
    use c4_ctx::{AreaError, OpInfo, OpSet, Program, Run};
    const OPS: &[OpInfo] = &[OpInfo::write("rename", "Rename a room"), OpInfo::read("look", "Look at it")];
    let set = OpSet { key: "system", ops: OPS, dispatch: |op, _, ctx| Box::pin(async move {
        if op == "look" { return ctx.call("GetItems", &[]).await.map(|_| json!(null)).map_err(AreaError::from) }
        ctx.call("EditItemName", &[Param::number("iditem", 10), Param::string("name", "Galley")]).await.map(|_| json!(null))
    }) };
    let b = Bench::new(House { cuts: Some("EditItemName"), ..House::new() });
    open(&b).await;
    let p = Program::new(b.ctx.clone(), vec![set]);
    let e = p.run("system", "rename", json!({}), Run::ai(0)).await.unwrap_err();
    assert_eq!((e.code.as_ref(), e.message.as_str()), ("director_unreachable", c4_ctx::CUT));
}
