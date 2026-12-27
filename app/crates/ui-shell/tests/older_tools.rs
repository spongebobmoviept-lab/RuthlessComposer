#![cfg(unix)]
//! #19: an older tool that an AI uses in the open window leaves its step in the undo list of the window, or the mark that it
//! stays. The real helper program and the real socket, on the stand-in house of `c4-ctx/tests/house`.
#[path = "../../../../crates/c4-ctx/tests/house/mod.rs"]
mod house;
use area::{Live, Ops, Value, json};
use house::{Bench, House, differs};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use ui_shell::desk::{Access, Shared};

#[test]
fn an_older_tool_leaves_its_step_in_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().join("ai.sock");
    // One test in this file, so nobody else reads the environment now.
    unsafe { std::env::set_var("COMPOSER_SOCKET", &at); std::env::set_var("COMPOSER_CONFIG", dir.path()); std::env::set_var("C4COMPOSER_CONFIG_DIR", dir.path()); std::env::set_var("C4D_DATA_DIR", dir.path().join("data")); }
    let mut h = House::new();
    h.variables = vec![(1, "Steps".into(), 2, "5".into(), String::new())];
    let b = Bench::new(h);
    let desk = Shared::default();
    desk.run_here();
    desk.get().keep.ai = Access::Change;
    let mut sets = ui_shell::module_with(desk.clone()).ops;
    sets.push(area::op_set!(c4_area_system));
    let ops = Ops::live(Live { ctx: b.ctx.clone(), sets }, false);
    let mut undo = area::Undo::default();
    desk.get().ai.undo = Some(undo.far());
    let (steps, frames) = (desk.clone(), ops.clone());
    std::thread::spawn(move || loop { for s in std::mem::take(&mut steps.get().ai.made) { undo.push(s) } undo.poll(&frames); std::thread::sleep(std::time::Duration::from_millis(3)) });
    let (_stop, rx) = tokio::sync::watch::channel(false);
    ops.spawn(ui_shell::door::serve(desk.clone(), ops.clone(), rx));
    for _ in 0..200 { if at.exists() && desk.get().ai.door.is_some() { break } std::thread::sleep(std::time::Duration::from_millis(10)) }

    let mut c = Command::new(env!("CARGO_BIN_EXE_composer-mcp")).env("COMPOSER_SOCKET", &at).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let (mut i, mut o, mut n) = (c.stdin.take().unwrap(), BufReader::new(c.stdout.take().unwrap()), 0);
    let mut ask = |method: &str, params: Value| -> Value {
        n += 1;
        writeln!(i, "{}", json!({ "jsonrpc": "2.0", "id": n, "method": method, "params": params })).unwrap();
        loop { let mut l = String::new(); o.read_line(&mut l).unwrap(); let v: Value = serde_json::from_str(&l).unwrap(); if v["id"] == n { return v } }
    };
    ask("initialize", json!({ "protocolVersion": "2025-06-18", "clientInfo": { "name": "Test AI" } }));
    let mut tool = |name: &str, args: Value| -> (Value, bool) { let v = ask("tools/call", json!({ "name": name, "arguments": args })); let t = v["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{v}")).to_string(); (serde_json::from_str(&t).unwrap_or(json!(t)), v["result"]["isError"] == true) };
    let pause = || std::thread::sleep(std::time::Duration::from_millis(80));

    let was = b.whole();
    let (v, bad) = tool("edit_item_name", json!({ "id_item": 10, "name": "Pantry", "confirm_write": true }));
    assert!(!bad && v["undo"] == "one step (c4_undo)", "{v}");
    let renamed = b.whole();
    assert_ne!(was, renamed);
    let (v, bad) = tool("modify_variable", json!({ "variable_id": 1, "param": "description", "value": "Counts", "confirm_write": true }));
    assert!(!bad && v["no_undo"].is_string(), "{v}");
    pause();
    let list = tool("c4_undo", json!({ "list": true })).0["undo"].clone();
    let of = |i: usize| list[i].as_str().unwrap_or_default();
    assert!(list.as_array().unwrap().len() == 2 && of(0).contains("cannot be undone") && of(1).contains("Pantry") && of(1).contains("(Test AI)"), "{list}");
    let (v, bad) = tool("c4_undo", json!({}));
    assert!(bad && v.as_str().unwrap().contains("older: true"), "{v}");
    let (v, bad) = tool("c4_undo", json!({ "older": true }));
    assert!(!bad, "{v}");
    assert!(differs(&was, &b.whole()).iter().all(|l| l.contains("variable Steps")), "{:?}", differs(&was, &b.whole()));
    let _ = c.kill();
    let _ = c.wait();
}
