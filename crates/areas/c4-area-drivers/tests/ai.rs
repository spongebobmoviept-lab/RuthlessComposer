//! "I want to make a driver": the whole way with a stand-in for the AI program. The script says when it was started; this
//! test then plays the AI, with the real tools, over the door it would use.
#![cfg(unix)]

use c4_ctx::{json, Ctx, CtxConfig, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

const SCRIPT: &str = r#"#!/bin/sh
if [ "$1" = auth ]; then echo '{"loggedIn": true}'; exit 0; fi
rm -f HERE/out
cat > HERE/asked
for a in "$@"; do if [ "$n" = 1 ]; then cp "$a" HERE/config; n=0; fi; if [ "$a" = --mcp-config ]; then n=1; fi; done
touch HERE/started
while [ ! -f HERE/out ]; do sleep 0.02; done
cat HERE/out
"#;

/// The AI: what it does, and what the program sees of it.
struct Hand<'a> { at: &'a Path, r: Lines<BufReader<OwnedReadHalf>>, w: OwnedWriteHalf, out: String, n: usize }
impl<'a> Hand<'a> {
    async fn come(at: &'a Path) -> Hand<'a> {
        for _ in 0..500 { if at.join("started").exists() { break } tokio::time::sleep(Duration::from_millis(10)).await }
        std::fs::remove_file(at.join("started")).expect("the AI was started");
        let v: Value = serde_json::from_slice(&std::fs::read(at.join("config")).unwrap()).unwrap();
        let door = v["mcpServers"].as_object().unwrap().values().next().unwrap()["args"].as_array().unwrap().iter().filter_map(|a| a.as_str()).skip_while(|a| *a != "--door").nth(1).unwrap().to_string();
        let v: Value = serde_json::from_slice(&std::fs::read(door).unwrap()).unwrap();
        let (r, mut w) = tokio::net::TcpStream::connect(("127.0.0.1", v["port"].as_u64().unwrap() as u16)).await.unwrap().into_split();
        w.write_all(format!("{}\n", v["key"].as_str().unwrap()).as_bytes()).await.unwrap();
        Hand { at, r: BufReader::new(r).lines(), w, out: String::new(), n: 0 }
    }
    async fn say(&mut self, method: &str, params: Value) -> Value {
        self.n += 1;
        self.w.write_all(format!("{}\n", json!({ "jsonrpc": "2.0", "id": self.n, "method": method, "params": params })).as_bytes()).await.unwrap();
        serde_json::from_str::<Value>(&self.r.next_line().await.unwrap().unwrap()).unwrap()["result"].clone()
    }
    /// `Err`: what the tool refused, in words.
    async fn does(&mut self, tool: &str, input: Value) -> Result<Value, String> {
        let v = self.say("tools/call", json!({ "name": tool, "arguments": input })).await;
        let t = v["content"][0]["text"].as_str().unwrap().to_string();
        for l in [json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": self.n.to_string(), "name": format!("mcp__composer__{tool}"), "input": input }] } }), json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": self.n.to_string(), "content": [{ "type": "text", "text": t }] }] } })] { self.out += &format!("{l}\n"); }
        if v["isError"] == true { Err(t) } else { Ok(serde_json::from_str(&t).unwrap_or(Value::String(t))) }
    }
    async fn ends(self, words: &str) -> Value {
        let tmp = self.at.join("out.tmp");
        std::fs::write(&tmp, format!("{}{}\n", self.out, json!({ "type": "result", "is_error": false, "result": words }))).unwrap();
        std::fs::rename(tmp, self.at.join("out")).unwrap();
        for _ in 0..500 { let v = c4_area_drivers::ai::follow(); if v["state"] != "running" { return v } tokio::time::sleep(Duration::from_millis(10)).await }
        panic!("it never ended");
    }
}

// One test: the program is named in the environment, and the Workshop has one talk.
#[tokio::test(flavor = "multi_thread")]
async fn from_a_wish_to_a_driver_that_runs() {
    let d = tempfile::tempdir().unwrap();
    let at = |n: &str| d.path().join(n);
    for k in ["CLAUDE", "CODEX", "GEMINI"] { std::env::set_var(format!("COMPOSER_{k}"), at(&k.to_lowercase())) }
    // New drivers go into the documents: here into a folder of this test.
    std::env::set_var("HOME", d.path());
    alone(d.path());
    std::env::set_var("XDG_CONFIG_HOME", at("config-home"));
    let ctx = Ctx::new(CtxConfig { auto_connect: false, data_dir: at("data"), ..Default::default() });
    let op = |op: &'static str, a: Value| { let ctx = ctx.clone(); async move { Box::pin(c4_area_drivers::dispatch(op, a, &ctx)).await } };
    assert_eq!(op("workshop_ai_ask", json!({ "text": "I want to make a Spotify driver" })).await.unwrap_err().code, "not_found", "without an AI it is said");

    std::fs::write(at("claude"), SCRIPT.replace("HERE", &d.path().display().to_string())).unwrap();
    std::fs::set_permissions(at("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let v = op("workshop_ai_ask", json!({ "text": "I want to make a Spotify driver" })).await.unwrap();
    assert_eq!((&v["state"], &v["folder"]), (&json!("running"), &Value::Null));
    assert_eq!(op("workshop_ai_ask", json!({ "text": "Two" })).await.unwrap_err().code, "conflict");
    // First it asks. Nothing was made yet, and that is no fault.
    let mut ai = Hand::come(d.path()).await;
    let names: Vec<String> = ai.say("tools/list", json!({})).await["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert!(["create_driver", "check_driver", "try_driver", "find_in_drivers"].iter().all(|n| names.iter().any(|x| x == n)));
    assert!(!names.iter().any(|n| ["place", "install", "release", "save_to_controller"].iter().any(|w| n.contains(w))), "nothing that reaches a controller: {names:?}");
    assert!(ai.does("read_file", json!({ "name": "driver.lua" })).await.unwrap_err().contains("create_driver"));
    let v = ai.ends("1. Should it only steer players, or play itself?").await;
    assert_eq!((&v["state"], &v["said"]), (&json!("done"), &json!("1. Should it only steer players, or play itself?")), "{v}");
    let asked = std::fs::read_to_string(at("asked")).unwrap();
    assert!(asked.contains("What a Control4 driver needs") && asked.contains("No driver is open") && asked.contains("I want to make a Spotify driver"));

    // He answers, and it begins.
    op("workshop_ai_ask", json!({ "text": "Only steer them", "more": true })).await.unwrap();
    let mut ai = Hand::come(d.path()).await;
    assert!(ai.does("read_lesson", json!({ "topic": "media-players-and-services" })).await.unwrap().as_str().unwrap().contains("UPDATE_MEDIA_INFO"));
    assert!(ai.does("read_lesson", json!({ "topic": "none" })).await.is_err());
    let v = ai.does("create_driver", json!({ "name": "Tune Remote", "maker": "Example" })).await.unwrap();
    assert_eq!(v["file"], "tune_remote.c4z", "{v}");
    ai.does("add_part", json!({ "kind": "setting", "name": "Client Secret", "type": "PASSWORD" })).await.unwrap();
    assert!(ai.does("write_file", json!({ "name": "../../x.lua", "text": "x" })).await.unwrap_err().contains("inside the driver"));
    let lua = "function OnDriverInit()\n  C4:url():OnDone(function(t, r, e, m) C4:UpdateProperty(\"Driver Status\", C4:JsonDecode(r[#r].body).item.name) end):Get(\"https://api.example.com/v1/me\", {})\nend\n";
    ai.does("write_file", json!({ "name": "driver.lua", "text": lua })).await.unwrap();
    assert_eq!(ai.does("check_driver", json!({})).await.unwrap()["issues"].as_array().unwrap().iter().filter(|i| i["bad"] == true).count(), 0);
    // The service says something else than the code thinks: that is seen here and not in a house.
    let web = |body: &str| json!({ "web": [{ "url": "/v1/me", "body": body }] });
    assert_eq!(ai.does("try_driver", web("{\"item\":{\"name\":\"Song\"}}")).await.unwrap()["errors"], 0);
    assert_eq!(ai.does("try_driver", web("{}")).await.unwrap()["errors"], 1);
    let v = ai.ends("Ready.").await;
    assert_eq!((&v["state"], &v["faults"], &v["changed"]["made"]), (&json!("failed"), &json!(1), &json!(true)), "{v}");
    assert!(v["error"].as_str().unwrap().contains("still has errors"), "{v}");
    let steps: Vec<&str> = v["steps"].as_array().unwrap().iter().filter_map(|x| x["text"].as_str()).collect();
    assert!(["Begins a new driver", "Writes driver.lua", "Checked: no mistakes", "Tried on this computer: it runs without errors", "Tried on this computer: 1 error, which it mends now"].iter().all(|s| steps.contains(s)), "{steps:?}");
    let folder = v["folder"].as_str().unwrap().to_string();
    assert!(folder.starts_with(d.path().to_str().unwrap()), "{folder}");

    // Go on: the same driver, mended. What it was before can come back, and forth.
    op("workshop_ai_ask", json!({ "text": "Go on", "more": true, "folder": folder })).await.unwrap();
    let mut ai = Hand::come(d.path()).await;
    assert!(ai.does("create_driver", json!({ "name": "Another", "maker": "x" })).await.is_err(), "one at a time");
    ai.does("change_file", json!({ "name": "driver.lua", "old": "C4:JsonDecode(r[#r].body).item.name", "new": "((C4:JsonDecode(r[#r].body) or {}).item or {}).name or \"Nothing plays\"" })).await.unwrap();
    assert!(ai.does("change_file", json!({ "name": "driver.lua", "old": "end", "new": "x" })).await.unwrap_err().contains("times in driver.lua"));
    assert_eq!(ai.does("try_driver", web("{}")).await.unwrap()["errors"], 0);
    let v = ai.ends("Now it is ready.").await;
    assert_eq!((&v["state"], &v["faults"], &v["changed"]["files"], &v["changed"]["made"]), (&json!("done"), &json!(0), &json!(["driver.lua"]), &json!(false)), "{v}");
    let now = || std::fs::read_to_string(Path::new(&folder).join("driver.lua")).unwrap();
    let new = now();
    let back = json!({ "folder": folder, "when": v["changed"]["when"] });
    let undo = op("workshop_ai_back", back.clone()).await.unwrap()["undo"][0].clone();
    assert_eq!(now(), lua);
    assert_eq!((&undo["op"], &undo["args"]), (&json!("workshop_ai_back"), &back));
    op("workshop_ai_back", back).await.unwrap();
    assert_eq!(now(), new);
    assert!(op("workshop_ai_back", json!({ "folder": folder, "when": "../.." })).await.is_err());
    // What was before is no part of the driver.
    assert!(!op("workshop_open", json!({ "folder": folder })).await.unwrap().to_string().contains(".before-ai"));

    // Another maker's driver as an example: words are found, and only files of drivers are read.
    op("workshop_release", json!({ "folder": folder })).await.unwrap();
    op("workshop_ai_ask", json!({ "text": "How do others do it?", "folder": folder })).await.unwrap();
    let mut ai = Hand::come(d.path()).await;
    let v = ai.does("find_in_drivers", json!({ "text": "c4:url", "like": "tune" })).await.unwrap();
    assert_eq!((&v["hits"][0]["driver"], &v["hits"][0]["file"], &v["hits"][0]["line"]), (&json!("tune_remote.c4z"), &json!("driver.lua"), &json!(2)), "{v}");
    assert!(ai.does("read_other_driver", json!({ "file": "tune_remote.c4z", "name": "driver.lua" })).await.unwrap()["text"].as_str().unwrap().contains("Nothing plays"));
    assert!(ai.does("read_other_driver", json!({ "file": "/etc/passwd" })).await.is_err());
    assert_eq!(ai.ends("Like this.").await["state"], "done");
    assert_eq!(op("workshop_ai_new", json!({})).await.unwrap()["talk"], json!([]));
    assert_eq!(op("workshop_ai", json!({})).await.unwrap()["folder"], Value::Null);
    // Without a yes nothing goes to a controller.
    assert_eq!(op("workshop_place", json!({ "folder": folder })).await.unwrap_err().code, "needs_confirm");
}

/// A Composer that is installed on this computer (Windows) has drivers of its own, and the newest version wins: not in a test.
fn alone(d: &std::path::Path) { for k in ["ProgramFiles", "ProgramFiles(x86)"] { std::env::set_var(k, d) } }
