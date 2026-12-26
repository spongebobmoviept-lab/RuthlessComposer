//! Runs the ops against a controller where anything may be done. Without `C4_SCRIPT_LIVE=sealed`
//! and `C4_HOST`, `C4_CERT`, `C4_KEY` it passes without doing anything. It makes its own
//! variables, scripts only their events, prints no name of the project, and cleans up.

use std::time::{Duration, Instant};

use c4_area_programming::dispatch;
use c4_ctx::c4_core::cmd_param;
use c4_ctx::{Ctx, Value, json};

const V: i64 = 100_001;
struct T { ctx: Ctx, vars: Vec<i64> }
impl T {
    async fn op(&self, op: &str, a: Value) -> Value { Box::pin(dispatch(op, a, &self.ctx)).await.unwrap_or_else(|e| panic!("{op}: {} {:?}", e.message, e.detail)) }
    async fn no(&self, op: &str, a: Value) -> String { Box::pin(dispatch(op, a, &self.ctx)).await.err().unwrap_or_else(|| panic!("{op} should be refused")).message }
    async fn var(&mut self, name: &str, ty: i64) -> i64 {
        let r = self.ctx.call("AddVariable", &[c4_ctx::c4_core::Param::string("name", name), c4_ctx::c4_core::Param::string("value", if ty == 1 { "" } else { "0" }), c4_ctx::c4_core::Param::number("type", ty), c4_ctx::c4_core::Param::bool("readonly", false), c4_ctx::c4_core::Param::string("description", "")]).await.unwrap();
        let id = r.ret_id().expect("a variable id");
        self.vars.push(id);
        id
    }
    async fn set(&self, v: i64, x: &str) { self.ctx.director().await.unwrap().modify_variable(v, Some(x), None).await.unwrap().check().unwrap(); }
    async fn get(&self, v: i64) -> String {
        let r = self.ctx.director().await.unwrap().get_variables(false).await.unwrap();
        c4_ctx::c4_core::decode::variables(&r.root).into_iter().find(|x| x.device_id == V && x.variable_id == v).unwrap().value
    }
    async fn nap(&self, ms: u64) { tokio::time::sleep(Duration::from_millis(ms)).await }
}
fn var(v: i64, key: &str, values: Value) -> Value { json!({ "device": V, "variable": v, "key": key, "values": values }) }
fn at(t: i64, more: Value) -> Value { let mut a = json!({ "device": V, "event": t }); for (k, v) in more.as_object().unwrap() { a[k] = v.clone() } a }

#[tokio::test(flavor = "multi_thread")]
async fn everything_on_the_sealed_controller() {
    if std::env::var("C4_SCRIPT_LIVE").as_deref() != Ok("sealed") { return }
    let ctx = Ctx::from_env();
    let mut t = T { ctx: ctx.clone(), vars: vec![] };
    let (a, b, c, trig, n, s, trig2) = (t.var("SL A", 4).await, t.var("SL B", 4).await, t.var("SL C", 4).await, t.var("SL Start", 4).await, t.var("SL Number", 2).await, t.var("SL Text", 1).await, t.var("SL Start 2", 4).await);
    ctx.invalidate("programming");
    let on = |v: i64| var(v, "var.is", json!({ "value": 1 }));
    let set = |x: i64| var(n, "var.set", json!({ "value": x }));

    // IF (A and (B or C)) N = 1 ELSE N = 2, built the way a person does it.
    let r = t.op("add_step", at(trig, json!({ "action": on(a) }))).await;
    let iff = r["added"].as_i64().unwrap();
    t.op("add_step", at(trig, json!({ "parent": iff, "action": set(1) }))).await;
    let r = t.op("add_step", at(trig, json!({ "action": { "device": 0, "key": "flow.else" } }))).await;
    let els = r["added"].as_i64().unwrap();
    t.op("add_step", at(trig, json!({ "parent": els, "action": set(2) }))).await;
    let r = t.op("set_condition", at(trig, json!({ "step": iff, "condition": { "all": [{ "action": on(a) }, { "any": [{ "action": on(b) }, { "action": on(c) }] }] } }))).await;
    println!("{}", r["text"].as_str().unwrap());
    assert!(r["steps"][0]["text"].as_str().unwrap().contains(" and (Variables->SL B is True or Variables->SL C is True)"), "{}", r["steps"][0]["text"]);
    let table = |f: fn(bool, bool, bool) -> bool| { let t = &t; async move {
        for i in 0..8 {
            let v = [i & 1 != 0, i & 2 != 0, i & 4 != 0];
            for (x, on) in [a, b, c].into_iter().zip(v) { t.set(x, if on { "1" } else { "0" }).await }
            t.set(n, "0").await;
            // Changing the variable is the event: a real trigger, not Execute.
            let now = t.get(trig).await;
            t.set(trig, if now.trim() == "1" { "0" } else { "1" }).await;
            t.nap(250).await;
            assert_eq!(t.get(n).await.trim(), if f(v[0], v[1], v[2]) { "1" } else { "2" }, "{v:?}");
        }
    } };
    table(|a, b, c| a && (b || c)).await;
    println!("A and (B or C): 8 of 8 by trigger");

    // Fewer conditions keep the Else; then undo; then through a reconnect.
    let full = t.op("script", at(trig, json!({}))).await;
    let r = t.op("set_condition", at(trig, json!({ "step": iff, "condition": { "action": on(c) }, "expect": full["mark"] }))).await;
    assert_eq!(r["step_count"], 4);
    table(|_, _, c| c).await;
    let undo = r["undo"][0]["args"].clone();
    let back = t.op("restore", undo).await;
    assert_eq!(back["mark"], full["mark"]);
    ctx.reconnect().await.unwrap();
    assert_eq!(t.op("script", at(trig, json!({}))).await["mark"], full["mark"]);
    table(|a, b, c| a && (b || c)).await;
    println!("shrink, undo, reconnect: fine");

    // Somebody else changed it.
    let said = t.no("add_step", at(trig, json!({ "action": set(5), "expect": r["mark"] }))).await;
    assert!(said.contains("Somebody else"), "{said}");
    let said = t.no("add_step", at(trig, json!({ "action": set(5), "before": back["steps"][1]["id"] }))).await;
    assert!(said.contains("between an If and its Else"), "{said}");

    // Move the If with its Else into a new While, out again, disable, enable.
    let r = t.op("add_step", at(trig, json!({ "before": back["steps"][0]["id"], "action": { "device": V, "variable": n, "key": "var.is", "values": { "op": "<", "value": 3 }, "loop": true } }))).await;
    let wh = r["added"].as_i64().unwrap();
    let iff = r["steps"][1]["id"].as_i64().unwrap();
    let r = t.op("move_step", at(trig, json!({ "step": iff, "parent": wh }))).await;
    assert_eq!((r["steps"].as_array().unwrap().len(), r["steps"][0]["steps"].as_array().unwrap().len()), (1, 2));
    let r = t.op("enable_step", at(trig, json!({ "step": iff, "enabled": false }))).await;
    assert_eq!(r["steps"][0]["steps"][0]["enabled"], false);
    let r = t.op("restore", at(trig, json!({ "script": back["lines"] }))).await;
    assert_eq!(r["mark"], full["mark"]);

    // Into another event, as XML.
    let x = t.op("export", at(trig, json!({}))).await;
    let k = t.op("check_paste", json!({ "xml": x["xml"] })).await;
    assert_eq!(k["missing"], json!([]));
    let r = t.op("paste", at(trig2, json!({ "xml": x["xml"] }))).await;
    assert_eq!(r["mark"], full["mark"]);
    t.op("clear_event", at(trig2, json!({}))).await;

    // A loop with a counter and a way out, a comment, text, a random number, a delay; run by hand.
    for (parent, act) in [
        (false, var(n, "var.set", json!({ "value": 0 }))),
        (false, json!({ "device": 0, "key": "flow.comment", "values": { "text": "Count to 3 & stop" } })),
        (false, json!({ "device": V, "variable": n, "key": "var.is", "values": { "op": "<", "value": 10 }, "loop": true })),
        (true, var(n, "var.add", json!({ "value": 1 }))),
        (true, json!({ "device": 0, "key": "flow.delay", "values": { "amount": 100, "unit": "milliseconds" } })),
    ] {
        let now = t.op("script", at(trig2, json!({}))).await;
        let p = if parent { now["steps"].as_array().unwrap().last().unwrap()["id"].clone() } else { json!(0) };
        t.op("add_step", at(trig2, json!({ "parent": p, "action": act }))).await;
    }
    let now = t.op("script", at(trig2, json!({}))).await;
    let wh = now["steps"][2]["id"].as_i64().unwrap();
    let r = t.op("add_step", at(trig2, json!({ "parent": wh, "action": { "device": V, "variable": n, "key": "var.is", "values": { "op": "==", "value": 3 } } }))).await;
    t.op("add_step", at(trig2, json!({ "parent": r["added"], "action": { "device": 0, "key": "flow.break" } }))).await;
    t.op("add_step", at(trig2, json!({ "action": var(s, "var.set", json!({ "value": "done" })) }))).await;
    let r = t.op("add_step", at(trig2, json!({ "action": var(s, "var.append", json!({ "value": " now" })) }))).await;
    println!("{}\nwarnings {}", r["text"].as_str().unwrap(), r["warnings"]);
    t.op("execute", at(trig2, json!({}))).await;
    t.nap(1500).await;
    assert_eq!((t.get(n).await.trim(), t.get(s).await.trim()), ("3", "done now"));

    // One line, and from a line on.
    t.set(n, "50").await;
    let last = r["steps"].as_array().unwrap().last().unwrap()["id"].clone();
    t.op("run_steps", at(trig2, json!({ "steps": [last] }))).await;
    assert_eq!((t.get(n).await.trim(), t.get(s).await.trim()), ("50", "done now now"));
    let before_last = r["steps"][3]["id"].clone();
    t.op("run_steps", at(trig2, json!({ "from": before_last }))).await;
    assert_eq!(t.get(s).await.trim(), "done now");
    let left = t.ctx.director().await.unwrap().get_event_code_items(100_000, 900_001).await.unwrap();
    assert!(!left.raw.contains("SL Text") && !left.raw.contains("done"), "the scratch script is gone");
    println!("loop, break, comment, text, run one line, run from here: fine");

    // Timer: started by a line, tested by a line.
    let p = t.op("tree", json!({})).await;
    fn agent(v: &Value, file: &str) -> Option<i64> { v.as_array()?.iter().find_map(|n| if n["driver"] == file { n["id"].as_i64() } else { agent(&n["children"], file) }) }
    if let Some(ta) = agent(&p["nodes"], "control4_agent_timer.c4i") {
        let d = t.ctx.director().await.unwrap();
        let ps = |l: &[(&str, &str)]| l.iter().map(|(n, v)| cmd_param(n, v, "STRING")).collect::<String>();
        d.send_to_device(ta, "AddTimer", &ps(&[("name", "SL Timer"), ("timeval", "60000"), ("repeating", "0")])).await.unwrap();
        let r = d.send_to_device(ta, "GetTimers", "").await.unwrap();
        let id = r.root.iter("timer").find(|e| e.attr("name") == Some("SL Timer")).and_then(|e| e.attr("id")).unwrap().to_string();
        ctx.invalidate("programming");
        t.op("clear_event", at(trig2, json!({}))).await;
        t.op("add_step", at(trig2, json!({ "action": { "device": ta, "key": "timer.StartTimer", "values": { "timer": id } } }))).await;
        let r = t.op("add_step", at(trig2, json!({ "action": { "device": ta, "key": "timer.is", "values": { "timer": id, "state": "RUNNING" } } }))).await;
        t.op("add_step", at(trig2, json!({ "parent": r["added"], "action": set(77) }))).await;
        t.op("add_step", at(trig2, json!({ "action": { "device": ta, "key": "timer.StopTimer", "values": { "timer": id } } }))).await;
        t.op("execute", at(trig2, json!({}))).await;
        t.nap(500).await;
        assert_eq!(t.get(n).await.trim(), "77");
        d.send_to_device(ta, "DeleteTimer", &ps(&[("id", &id)])).await.unwrap();
        println!("timer start, test, stop: fine");
    }

    // 200 lines.
    let mut lines: Vec<Value> = vec![];
    for i in 0..100 { let v = t.op("preview", json!({ "action": set(i) })).await; lines.push(json!({ "type": 1, "device": V, "display": v["display"], "xml": v["xml"] })); lines.push(json!({ "type": 5, "display": format!("Line {i}") })) }
    let t0 = Instant::now();
    let r = t.op("restore", at(trig2, json!({ "script": lines }))).await;
    println!("200 lines written and read back in {:?}", t0.elapsed());
    assert_eq!(r["step_count"], 200);
    let t0 = Instant::now();
    let first = r["steps"][0]["id"].clone();
    let r = t.op("move_step", at(trig2, json!({ "step": first, "before": 0 }))).await;
    println!("one line moved in {:?}", t0.elapsed());
    let t0 = Instant::now();
    t.op("script", at(trig2, json!({}))).await;
    println!("read in {:?}", t0.elapsed());
    for typed in ["delay 5 s", "sl number = 4"] {
        let t0 = Instant::now();
        let g = t.op("suggest", json!({ "text": typed })).await;
        println!("suggest in {:?}: {}", t0.elapsed(), g["lines"].as_array().unwrap().len());
        assert!(!g["lines"].as_array().unwrap().is_empty());
    }
    let h = t.op("history", at(trig2, json!({}))).await;
    assert!(h["versions"].as_array().unwrap().len() > 5 && h["versions"][0]["now"] == true);
    t.op("remove_step", at(trig2, json!({ "steps": [r["steps"][0]["id"], r["steps"][5]["id"]] }))).await;

    t.op("clear_event", at(trig, json!({}))).await;
    t.op("clear_event", at(trig2, json!({}))).await;
    for v in &t.vars { ctx.director().await.unwrap().remove_variable(*v).await.unwrap().check().unwrap(); }
    println!("cleaned up");
}
