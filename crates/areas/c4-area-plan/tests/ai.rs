//! An AI writes a plan, with a stand-in for its program: a small script that answers like Claude Code.
#![cfg(unix)]

use c4_ctx::{json, Ctx, CtxConfig, Value};
use std::os::unix::fs::PermissionsExt;

const SCRIPT: &str = r#"#!/bin/sh
cat > @/asked
echo "$*" > @/words
for a; do case "$a" in *mcp.json) cat "$a" >> @/words;; esac; done
ls > @/files
if grep -q NOTHING @/asked; then echo '{"type":"result","is_error":false,"result":"I do not know that house."}'; exit 0; fi
echo '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"1","name":"mcp__plan__find_drivers","input":{"searches":[{"maker":"Sony","model":"XR-65A95L"},{"kind":"lock"}]}}]}}'
echo '{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"mcp__plan__save_plan"}}}'
echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":"{\"plan\":{\"house\":\"A\",\"floors\":[{\"name\":\"Main\",\"rooms\":[\"Entry\",\"Den\"]}],\"devices\":[{\"name\":\"TV\",\"ro"}}}'
while [ ! -f @/go ]; do sleep 0.02; done
echo '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"2","name":"mcp__plan__save_plan","input":{}}]}}'
echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"2","content":[{"type":"text","text":"{\"kept\":\"A\",\"wrong\":2}"}]}]}}'
echo '{"type":"result","is_error":false,"result":"It has two rooms."}'
"#;

#[tokio::test(flavor = "multi_thread")]
async fn a_house_grows_while_it_is_written() {
    let d = tempfile::tempdir().unwrap();
    let at = |n: &str| d.path().join(n);
    let read = |n: &str| std::fs::read_to_string(at(n)).unwrap();
    for k in ["CLAUDE", "CODEX", "GEMINI"] { std::env::set_var(format!("COMPOSER_{k}"), at(&k.to_lowercase())) }
    let ctx = Ctx::new(CtxConfig { target: None, auto_connect: false, data_dir: at("data"), ..CtxConfig::default() });
    let op = |op: &'static str, a: Value| { let ctx = ctx.clone(); async move { Box::pin(c4_area_plan::dispatch(op, a, &ctx)).await } };
    let until = |what: &'static str, f: fn(&Value) -> bool| { let op = &op; async move { for _ in 0..1500 { let v = op("ai", json!({})).await.unwrap(); if f(&v) { return v } tokio::time::sleep(std::time::Duration::from_millis(10)).await } panic!("never {what}: {}", op("ai", json!({})).await.unwrap()) } };

    // Without one it is said where to get it, and the page can ask for the text to copy instead.
    assert_eq!(op("ai", json!({})).await.unwrap()["program"], Value::Null);
    assert_eq!(op("ai_start", json!({ "text": "A den" })).await.unwrap_err().code, "not_found");
    std::fs::write(at("claude"), SCRIPT.replace('@', &d.path().display().to_string())).unwrap();
    std::fs::set_permissions(at("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(op("ai_start", json!({ "text": " " })).await.unwrap_err().message.contains("Say what"));

    std::fs::write(at("offer.txt"), "Four dimmers in the kitchen").unwrap();
    let v = op("ai_start", json!({ "text": "A small house", "files": [at("offer.txt")] })).await.unwrap();
    assert_eq!((&v["program"], &v["state"], &v["changes"]), (&json!("Claude Code"), &json!("running"), &json!(false)));
    let v = until("grew", |v| v["rooms"] == 2).await;
    assert_eq!((&v["devices"], &v["name"]), (&json!(0), &Value::Null), "a device that does not say its room yet is not shown: {v}");
    std::fs::write(at("go"), "").unwrap();
    let v = until("ended", |v| v["state"] != "running").await;
    let steps: Vec<&str> = v["steps"].as_array().unwrap().iter().filter_map(|x| x["text"].as_str()).collect();
    assert_eq!(steps, ["Looks for the drivers of Sony XR-65A95L, lock", "Writes the house down", "Fetches the drivers and checks the plan", "2 things to correct"]);
    assert_eq!((&v["state"], &v["name"], &v["said"], &v["error"]), (&json!("done"), &json!("A"), &json!("It has two rooms."), &Value::Null), "{v}");
    // It knows the format, reads the file, has its four tools and no others, and the proposal stays with the plan.
    assert!(read("asked").contains("# Writing a plan") && read("asked").contains("Four dimmers in the kitchen") && read("asked").contains("A small house"));
    assert!(read("words").contains("--plan-tools") && read("words").contains("mcp__plan__change_plan"), "{}", read("words"));
    let from = op("source", json!({ "name": "A" })).await.unwrap();
    assert!(from["text"].as_str().unwrap().contains("Four dimmers") && from["files"] == json!(["offer.txt"]), "{from}");

    // A change of a plan that is there goes to the same tools with its name, and is no proposal.
    op("keep", json!({ "name": "A", "plan": { "house": "A", "floors": [{ "name": "Main", "rooms": ["Den"] }] } })).await.unwrap();
    op("ai_start", json!({ "name": "A", "text": "The den becomes an office." })).await.unwrap();
    let v = until("ended", |v| v["state"] != "running").await;
    assert_eq!((&v["changes"], &v["state"]), (&json!(true), &json!("done")));
    assert!(read("asked").contains("The plan \"A\" as it is now") && read("words").contains(r#""A""#), "{}", read("words"));
    assert!(!op("source", json!({ "name": "A" })).await.unwrap()["text"].as_str().unwrap().contains("becomes an office"));

    // It ends well and there is no plan: that is a failure, with its own words.
    op("ai_start", json!({ "text": "NOTHING" })).await.unwrap();
    let v = until("ended", |v| v["state"] != "running").await;
    assert_eq!((&v["state"], &v["error"]), (&json!("failed"), &json!("It ended without a plan. I do not know that house.")));
}
