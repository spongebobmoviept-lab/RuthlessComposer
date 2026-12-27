//! #19: what the older tools changed is taken back by `c4_undo`, or it says that it cannot be. Against the stand-in house
//! of `c4-ctx/tests/house`.
#![cfg(all(unix, feature = "area-system", feature = "area-agents", feature = "area-programming", feature = "area-connections"))]
#[path = "../../c4-ctx/tests/house/mod.rs"]
mod house;
use c4_ctx::{json, AiAccess, Value};
use c4_mcp::{Options, Server};
use house::{differs, Bench, House, Line, LIGHTING};
use std::sync::Arc;

struct Ai { b: Bench, s: Arc<Server> }
impl Ai {
    fn new() -> Ai {
        let mut h = House::new();
        h.script(41, 1, vec![Line::cmd(43, "ON", &[]), Line::cmd(43, "OFF", &[])]);
        h.links = vec![(21, 7000, 10, 2, "AUDIO_SELECTION".into())];
        h.variables = vec![(1, "Steps".into(), 2, "5".into(), "Counts".into()), (2, "Bare".into(), 2, "0".into(), String::new())];
        h.menus = vec![(10, vec![0], vec![]), (11, vec![], vec![0])];
        h.zipcode = "11111".into();
        h.scenes.push(House::new_scene("Hall", 0));
        h.add_entry("Dusk", 0);
        let b = Bench::new(h);
        let s = Server::new(b.ctx.clone(), Options { access: Some(AiAccess::Change), confirm_writes: false, ..Options::default() });
        Ai { b, s }
    }
    async fn call(&self, tool: &str, args: Value) -> Value {
        let t = Box::pin(self.s.call_tool(tool, args)).await;
        let t = t.unwrap_or_else(|e| panic!("{tool}: {e:?}"));
        serde_json::from_str(&t).unwrap_or(Value::String(t))
    }
    fn now(&self) -> Vec<String> { let mut h = self.b.house.lock().unwrap(); h.settle(); h.whole() }
    fn steps(&self) -> Vec<String> { self.b.ctx.undo().titles(50).0 }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_an_older_tool_did_is_taken_back() {
    let a = Ai::new();
    let line = |i: usize| a.b.house.lock().unwrap().events[0].steps[i].id;
    let (one, two) = (line(0), line(1));
    let entry = a.b.house.lock().unwrap().entries[0].to_xml().replace("Dusk", "Dawn");
    let at = json!({ "id_device": 41, "id_event": 1 });
    let step = |more: Value| { let mut v = at.clone(); for (k, x) in more.as_object().unwrap() { v[k] = x.clone() } v };
    for (tool, args) in [
        ("add_room", json!({ "id_floor": 4, "name": "Study" })),
        ("add_device", json!({ "id_parent": 11, "name": "Reading", "c4i_name": "lamp.c4i" })),
        ("edit_item_name", json!({ "id_item": 10, "name": "Pantry" })),
        ("move_item", json!({ "id_item": 40, "new_parent": 11 })),
        ("add_variable", json!({ "name": "Guests" })),
        ("modify_variable", json!({ "variable_id": 1, "param": "value", "value": "9" })),
        ("modify_variable", json!({ "variable_id": 1, "param": "description", "value": "Counts more" })),
        ("rename_variable", json!({ "variable_id": 1, "name": "Paces" })),
        ("add_code_item_command", step(json!({ "target_device": 43, "command": "TOGGLE" }))),
        ("add_code_item_scene", step(json!({ "agent_item_id": LIGHTING, "scene_id": 0 }))),
        ("move_code_item", step(json!({ "id_codeitem": two, "id_before": one }))),
        ("enable_code_item", step(json!({ "id_codeitem": one, "enable": false }))),
        ("remove_code_item", step(json!({ "id_codeitem": one }))),
        ("add_binding", json!({ "prov_dev": 31, "prov_bind": 300, "cons_dev": 43, "cons_bind": 1, "bindclass": "BUTTON_LINK" })),
        ("remove_binding", json!({ "id_device": 10, "id_binding": 2, "binding_class": "AUDIO_SELECTION" })),
        ("add_schedule", json!({ "description": "Noon" })),
        ("modify_schedule", json!({ "entry_xml": entry })),
        ("set_project_setting", json!({ "setting": "zipcode", "value": "22222" })),
    ] {
        let (was, steps) = (a.now(), a.steps().len());
        let v = a.call(tool, args.clone()).await;
        assert_ne!(was, a.now(), "{tool} did nothing: {v}");
        assert_eq!((v["undo"].as_str(), a.steps().len()), (Some("one step (c4_undo)"), steps + 1), "{tool}: {v}");
        let v = a.call("c4_undo", json!({})).await;
        assert_eq!((differs(&was, &a.now()), a.steps().len()), (vec![], steps), "{tool}: {v}");
    }
    // The same once more changes nothing, and is no step.
    for (tool, args) in [
        ("edit_item_name", json!({ "id_item": 10, "name": "Kitchen" })),
        ("modify_variable", json!({ "variable_id": 1, "param": "value", "value": "5" })),
        ("rename_variable", json!({ "variable_id": 1, "name": "Steps" })),
        ("set_project_setting", json!({ "setting": "zipcode", "value": "11111" })),
    ] {
        let v = a.call(tool, args).await;
        assert!(a.steps().is_empty() && v["no_undo"].is_null(), "{tool}: {:?} {v}", a.steps());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_an_older_tool_removed_comes_back_with_a_new_number() {
    let a = Ai::new();
    for (tool, args) in [("remove_item", json!({ "id_item": 40 })), ("delete_schedule", json!({ "event_id": 1 }))] {
        let was = a.now();
        let v = a.call(tool, args).await;
        assert_ne!(was, a.now(), "{tool}: {v}");
        assert_eq!(a.steps().len(), 1, "{tool}: {v}");
        let v = a.call("c4_undo", json!({})).await;
        assert_eq!(differs(&was, &a.now()), [""; 0], "{tool}: {v}");
        assert!(a.steps().is_empty());
    }
}

/// A change without a way back is in the list as such. Undo stops there and changes nothing, until it is told to go behind it.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_older_tool_cannot_take_back_is_said() {
    let a = Ai::new();
    let first = a.now();
    a.call("edit_item_name", json!({ "id_item": 10, "name": "Pantry" })).await;
    for (tool, args) in [("remove_variable", json!({ "variable_id": 1 })), ("modify_variable", json!({ "variable_id": 2, "param": "description", "value": "Now it has one" }))] {
        let steps = a.steps().len();
        let v = a.call(tool, args).await;
        assert!(v["no_undo"].is_string() || v["result"]["no_undo"].is_string(), "{tool}: {v}");
        assert_eq!(a.steps().len(), steps + 1);
        assert!(a.steps()[0].contains("cannot be undone"), "{:?}", a.steps());
    }
    let was = a.now();
    let e = Box::pin(a.s.call_tool("c4_undo", json!({}))).await.unwrap_err();
    assert!(e.code == "cannot_undo" && e.message.contains("Pantry") && e.message.contains("older: true"), "{e:?}");
    assert_eq!((differs(&was, &a.now()), a.steps().len()), (vec![], 3));
    let v = a.call("c4_undo", json!({ "older": true })).await;
    let left = differs(&first, &a.now());
    assert!(left.iter().all(|l| l.contains("variable ")) && !left.is_empty(), "{left:?} {v}");
    // What only runs something is no change.
    let steps = a.steps().len();
    a.call("save_project", json!({})).await;
    assert_eq!(a.steps().len(), steps);
}
