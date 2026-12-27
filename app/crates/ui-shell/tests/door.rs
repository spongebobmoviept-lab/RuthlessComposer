#![cfg(unix)]
//! An AI at the door: the real helper program, the real socket, no controller.
use area::{Live, Module, Ops, Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use ui_shell::desk::{Access, Shared};

struct Ai { c: Child, i: ChildStdin, o: BufReader<ChildStdout>, n: i64 }
impl Ai {
    fn new(at: &std::path::Path) -> Ai { let mut c = Command::new(env!("CARGO_BIN_EXE_composer-mcp")).env("COMPOSER_SOCKET", at).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap(); Ai { i: c.stdin.take().unwrap(), o: BufReader::new(c.stdout.take().unwrap()), c, n: 0 } }
    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.n += 1;
        writeln!(self.i, "{}", json!({ "jsonrpc": "2.0", "id": self.n, "method": method, "params": params })).unwrap();
        let mut l = String::new();
        self.o.read_line(&mut l).unwrap();
        let v: Value = serde_json::from_str(&l).unwrap();
        assert_eq!(v["id"], self.n);
        v
    }
    /// Text, and whether it was an error.
    fn tool(&mut self, name: &str, args: Value) -> (Value, bool) { let v = self.ask("tools/call", json!({ "name": name, "arguments": args })); let t = v["result"]["content"][0]["text"].as_str().unwrap().to_string(); (serde_json::from_str(&t).unwrap_or(json!(t)), v["result"]["isError"] == true) }
    fn call(&mut self, op: &str, args: Value) -> (Value, bool) { self.tool("c4_call", json!({ "area": "shell", "op": op, "args": args })) }
}
impl Drop for Ai { fn drop(&mut self) { let _ = self.c.kill(); let _ = self.c.wait(); } }

/// A project file with one script of one line, whose text is as long as asked for.
fn long_project(at: &std::path::Path, long: usize) {
    let x = format!("<currentstate><event_mgr><event><deviceid>40</deviceid><eventid>2</eventid><codeitem><id>0</id><device>0</device><type>1</type><subitems><codeitem><id>7</id><device>41</device><type>1</type><display>{}</display></codeitem></subitems></codeitem></event></event_mgr></currentstate>", "x".repeat(long)).into_bytes();
    let sum = !x.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }));
    let (name, size) = (b"project.xml", (x.len() as u32).to_le_bytes());
    // What both entries of a stored file have in common: version, flags, method, time, date, checksum, sizes, length of the name.
    let common = [&[20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0x5a][..], &sum.to_le_bytes(), &size, &size, &(name.len() as u16).to_le_bytes(), &[0, 0]].concat();
    let mut z = [b"PK\x03\x04", &common[..], name, &x].concat();
    let start = z.len() as u32;
    z.extend([b"PK\x01\x02\x14\x00", &common[..], &[0; 14], name].concat());
    let list = z.len() as u32 - start;
    z.extend([b"PK\x05\x06\0\0\0\0\x01\0\x01\0", &list.to_le_bytes()[..], &start.to_le_bytes(), &[0, 0]].concat());
    std::fs::write(at, z).unwrap();
}

#[test]
fn an_ai_joins_looks_and_is_held_back() {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().join("ai.sock");
    // One test in this file, so nobody else reads the environment now.
    unsafe { std::env::set_var("COMPOSER_SOCKET", &at); std::env::set_var("COMPOSER_CONFIG", dir.path()); std::env::set_var("C4COMPOSER_CONFIG_DIR", dir.path()); std::env::set_var("C4D_DATA_DIR", dir.path().join("data")); }
    let mut ai = Ai::new(&at);
    let hello = json!({ "protocolVersion": "2025-06-18", "clientInfo": { "name": "Test AI" } });
    assert!(ai.ask("initialize", hello.clone())["result"]["instructions"].as_str().unwrap().contains("not open"));
    assert!(ai.ask("tools/call", json!({ "name": "c4_status" }))["error"]["message"].as_str().unwrap().contains("not open"));

    let desk = Shared::default();
    desk.run_here();
    let mut m: Module = ui_shell::module_with(desk.clone());
    // An action that says how it is taken back, as those of the areas do.
    const OPS: &[area::OpInfo] = &[area::OpInfo::write("thing_add", "Add a thing").args("{ name: string }").local(), area::OpInfo::write("thing_remove", "Remove a thing").local(), area::OpInfo::read("things", "The things"), area::OpInfo::write("thing_burn", "Burn a thing")];
    m.ops.push(area::OpSet { key: "sample", ops: OPS, dispatch: |op, a, _| Box::pin(async move { if op == "thing_burn" { return Ok(json!({ "undo": [], "no_undo": "ashes stay ashes" })) } Ok(json!({ "name": a["name"], "undo": [{ "op": "thing_remove", "args": { "id": 7 } }] })) }) });
    let ops = Ops::live(Live { ctx: area::Ctx::new(Default::default()), sets: m.ops }, false);
    // The undo list of the window, worked the way its frames do.
    let mut undo = area::Undo::default();
    desk.get().ai.undo = Some(undo.far());
    let (steps, frames) = (std::sync::Arc::new(std::sync::Mutex::new(Vec::<area::Step>::new())), ops.clone());
    let pushed = steps.clone();
    std::thread::spawn(move || loop { for s in std::mem::take(&mut *pushed.lock().unwrap()) { undo.push(s) } undo.poll(&frames); std::thread::sleep(std::time::Duration::from_millis(3)) });
    let (stop, rx) = tokio::sync::watch::channel(false);
    ops.spawn(ui_shell::door::serve(desk.clone(), ops.clone(), rx));
    for _ in 0..200 { if at.exists() && desk.get().ai.door.is_some() { break } std::thread::sleep(std::time::Duration::from_millis(10)) }
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&at).unwrap().permissions().mode() & 0o777, 0o600);

    // Composer was opened after the AI: it joins by itself.
    let (v, bad) = ai.tool("c4_status", json!({}));
    assert!(!bad && v["you_may"] == "look only", "{v}");
    assert_eq!(desk.get().ai.clients[0].name, "Test AI");
    // The same tools as without a window, by name: the ones that only look, as long as it may only look.
    let names = |v: &Value| v.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let alone = |a| names(&c4_mcp::everyday_tools(a));
    let listed = names(&ai.ask("tools/list", json!({}))["result"]["tools"]);
    assert_eq!(listed, alone(area::c4_ctx::AiAccess::Look));
    assert!(listed.len() == 18 && listed.contains(&"c4_undo".to_string()) && listed.contains(&"list_items".to_string()) && !listed.contains(&"save_project".to_string()), "{listed:?}");
    let (v, _) = ai.tool("c4_areas", json!({ "find": "change theme" }));
    assert!(v["actions"].as_array().unwrap().iter().any(|a| a["op"] == "theme_set"), "{v}");
    // Undo is found by its word, and the ops of the session are here as they are without a window.
    let (v, _) = ai.tool("c4_areas", json!({ "find": "undo" }));
    let hits = v["actions"].as_array().unwrap();
    assert!(hits.iter().any(|a| a["tool"] == "c4_undo") && hits.iter().any(|a| a["area"] == "session" && a["op"] == "undo_list"), "{v}");
    // Every tool of the list answers. Without a controller that is "not connected", never "there is no tool".
    for t in &listed {
        let (v, _) = ai.tool(t, match t.as_str() { "get_item" | "device_state" | "driver_info" => json!({ "id": 1 }), "c4_call" => json!({ "area": "shell", "op": "themes" }), "c4_batch" => json!({ "steps": [{ "area": "shell", "op": "themes" }] }), "log_mark" => json!({ "text": "here" }), "log_follow" => json!({ "since": 0, "seconds": 0 }), "c4_undo" => json!({ "list": true }), "connect" => json!({ "host": "192.0.2.1" }), _ => json!({}) });
        assert!(!v.to_string().contains("There is no tool"), "{t}: {v}");
    }
    // #23: a long answer of a tool the window does not answer itself is cut once, and says how long it was as a whole.
    let long = dir.path().join("long.c4p");
    long_project(&long, 150_000);
    let (v, bad) = ai.tool("decode_c4p", json!({ "path": long.display().to_string() }));
    let t = v.as_str().unwrap_or_else(|| panic!("it was not cut: {} characters", v.to_string().len()));
    let end = &t[t.len().saturating_sub(300)..];
    assert!(!bad && t.to_lowercase().matches("[cut").count() == 1, "{end}");
    let all: usize = t.split("[cut: the first 80000 of ").nth(1).and_then(|r| r.split(' ').next()).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{end}"));
    assert!((150_000..160_000).contains(&all) && t.len() < 80_200, "{end}");
    let (v, bad) = ai.tool("c4_undo", json!({ "list": true }));
    assert!(!bad && v == json!({ "undo": [], "redo": [], "busy": false }), "{v}");
    assert!(!ai.tool("c4_changes", json!({})).1);
    // A tool that changes something is refused by its own name too, as long as it may only look.
    let (v, bad) = ai.tool("save_project", json!({ "confirm_write": true }));
    assert!(bad && v.as_str().unwrap().contains("look only"), "{v}");
    // The session of the person is not switched by an AI that may only look, and it cannot give itself more.
    assert!(ai.tool("connect", json!({ "host": "192.0.2.1" })).1);
    for op in ["allow_changes", "ai_access"] { let (v, bad) = ai.tool("c4_call", json!({ "area": "session", "op": op, "args": { "access": "change" } })); assert!(bad && v.as_str().unwrap().contains("Only a person"), "{op}: {v}"); }

    // Looking is free, changing is not: the person's themes are the person's too.
    let (v, bad) = ai.call("theme_set", json!({ "one": "#1f5a34", "light": 15, "name": "Dark green" }));
    assert!(bad && v.as_str().unwrap().contains("only look") && desk.get().keep.look.theme != "Dark green", "{v}");
    assert!(!ai.call("themes", json!({})).1);
    let (v, bad) = ai.call("disconnect", json!({}));
    assert!(bad && v.as_str().unwrap().contains("only look"), "{v}");
    assert!(ai.call("settings_set", json!({ "ask_backup": false })).1 && desk.get().keep.ask_backup);
    assert!(ai.tool("c4_batch", json!({ "steps": [{ "area": "shell", "op": "themes" }, { "area": "shell", "op": "connect", "args": { "host": "192.0.2.1" } }] })).1);
    let (v, bad) = ai.tool("c4_call", json!({ "area": "shell", "op": "disconnect", "dry_run": true }));
    assert!(!bad && v["allowed"] == false && v["needs_confirm"] == true, "{v}");

    // Nothing an AI can call raises its own rights, and it cannot sign in.
    let _ = ai.call("settings_set", json!({ "ai": "change" }));
    assert_eq!(desk.get().keep.ai, Access::Look);
    assert!(ai.call("account_sign_in", json!({ "user": "a@example.com" })).1);

    desk.get().keep.ai = Access::Change;
    // The first answer after the switch moved tells the AI that its list of tools is another one now.
    let (v, _) = ai.call("themes", json!({}));
    assert!(v["themes"].is_array());
    let mut note = String::new();
    ai.o.read_line(&mut note).unwrap();
    assert!(note.contains("notifications/tools/list_changed"), "{note}");
    assert_eq!(names(&ai.ask("tools/list", json!({}))["result"]["tools"]), alone(area::c4_ctx::AiAccess::Change));
    assert!(!ai.call("theme_set", json!({ "one": "#1f5a34", "light": 15, "name": "Dark green" })).1);
    assert_eq!(desk.get().keep.look.theme, "Dark green");
    let (v, bad) = ai.call("theme_remove", json!({ "name": "Dark green" }));
    assert!(bad && v.as_str().unwrap().contains("confirm") && desk.get().keep.themes.len() == 1, "{v}");
    // Still only a person: lifting look only, and what an AI may do.
    assert!(ai.tool("c4_call", json!({ "area": "session", "op": "allow_changes" })).1 && ai.tool("c4_call", json!({ "area": "session", "op": "ai_access", "args": { "access": "change" } })).1);
    assert!(!ai.call("settings_set", json!({ "ask_backup": false })).1 && !desk.get().keep.ask_backup);
    let (v, bad) = ai.call("disconnect", json!({}));
    assert!(bad && v.as_str().unwrap().contains("confirm"), "{v}");
    assert!(!ai.tool("c4_call", json!({ "area": "shell", "op": "disconnect", "confirm": true })).1);
    let (v, _) = ai.tool("c4_batch", json!({ "steps": [{ "area": "shell", "op": "log_mark", "args": { "text": "one" } }, { "area": "shell", "op": "log_read", "args": { "since": "$1.seq", "limit": 5 } }] }));
    assert_eq!(v["done"], 2, "{v}");
    let (v, _) = ai.tool("log_read", json!({ "source": "mcp" }));
    assert!(v["entries"].as_array().unwrap().iter().any(|e| e["text"].as_str().unwrap().contains("theme_set")), "{v}");

    // What it changes can be taken back in the window; what it only reads cannot.
    assert!(desk.get().ai.made.is_empty());
    assert!(!ai.tool("c4_call", json!({ "area": "sample", "op": "things" })).1 && desk.get().ai.made.is_empty());
    assert!(!ai.tool("c4_call", json!({ "area": "sample", "op": "thing_add", "args": { "name": "One" } })).1);
    let made = desk.get().ai.made.clone();
    assert_eq!((made.len(), made[0].title.as_str()), (1, "thing add One (Test AI)"));
    assert_eq!(made[0].back, [area::Call::new("sample", "thing_remove", json!({ "id": 7 }))]);
    assert_eq!(made[0].again, [area::Call::new("sample", "thing_add", json!({ "name": "One" }))]);
    // The window takes it into its undo list (here: by hand), and the AI reads it there and takes it back itself.
    steps.lock().unwrap().extend(std::mem::take(&mut desk.get().ai.made));
    std::thread::sleep(std::time::Duration::from_millis(60));
    let (v, bad) = ai.tool("c4_undo", json!({ "list": true }));
    assert!(!bad && v["undo"] == json!(["thing add One (Test AI)"]), "{v}");
    assert_eq!(ai.tool("c4_call", json!({ "area": "session", "op": "undo_list" })).0["undo"], json!(["thing add One (Test AI)"]));
    let (v, bad) = ai.tool("c4_undo", json!({}));
    assert!(!bad && v["undone"] == "thing add One (Test AI)" && v["said"] == "Undone: thing add One (Test AI)", "the AI is told what the person would read: {v}");
    let (v, _) = ai.tool("c4_undo", json!({ "list": true }));
    assert!(v["undo"] == json!([]) && v["redo"] == json!(["thing add One (Test AI)"]), "{v}");
    let (v, bad) = ai.tool("c4_undo", json!({ "redo": true }));
    assert!(!bad && v["done_again"] == "thing add One (Test AI)", "{v}");
    // A change the person made is not taken back without asking them.
    steps.lock().unwrap().push(area::Step { title: "Rename Den".into(), back: vec![area::Call::new("shell", "themes", json!({}))], again: vec![] });
    std::thread::sleep(std::time::Duration::from_millis(60));
    let (v, bad) = ai.tool("c4_undo", json!({}));
    assert!(bad && v.as_str().unwrap().contains("The person made the last change"), "{v}");
    let (v, bad) = ai.tool("c4_undo", json!({ "confirm": true }));
    assert!(!bad && v["undone"] == "Rename Den", "{v}");
    // A change that stays is in the list too, and undo goes behind it only when it is told to.
    assert_eq!(ai.tool("c4_call", json!({ "area": "sample", "op": "thing_burn" })).0["no_undo"], "ashes stay ashes");
    steps.lock().unwrap().extend(std::mem::take(&mut desk.get().ai.made));
    std::thread::sleep(std::time::Duration::from_millis(60));
    let list = |ai: &mut Ai| ai.tool("c4_undo", json!({ "list": true })).0["undo"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_string()).collect::<Vec<_>>();
    let was = list(&mut ai);
    assert!(was.len() == 2 && was[0].contains("(Test AI)") && was[0].contains("cannot be undone") && was[0].contains("ashes stay ashes") && was[1] == "thing add One (Test AI)", "{was:?}");
    let (v, bad) = ai.tool("c4_undo", json!({}));
    assert!(bad && v.as_str().unwrap().contains("Nothing was changed") && v.as_str().unwrap().contains("older: true"), "{v}");
    assert_eq!(list(&mut ai), was);
    let (v, bad) = ai.tool("c4_undo", json!({ "older": true }));
    assert!(!bad && v["undone"] == "thing add One (Test AI)", "{v}");
    let (v, _) = ai.tool("c4_changes", json!({}));
    assert!(v["marker"].is_string(), "{v}");

    // Off means off, at once, for every tool; and the door stays where it is, so that the helper does not take the
    // window for closed and go to the controller on its own.
    desk.get().keep.ai = Access::Off;
    let (v, bad) = ai.call("themes", json!({}));
    assert!(bad && v.as_str().unwrap().contains("switched off"), "{v}");
    let mut note = String::new();
    ai.o.read_line(&mut note).unwrap();
    for t in ["c4_status", "list_items", "c4_undo", "log_read"] { let (v, bad) = ai.tool(t, json!({})); assert!(bad && v.as_str().unwrap().contains("switched off"), "{t}: {v}"); }
    assert!(ai.ask("tools/list", json!({}))["result"]["tools"].as_array().unwrap().is_empty() && at.exists());
    stop.send(true).unwrap();
    for _ in 0..200 { if !at.exists() { break } std::thread::sleep(std::time::Duration::from_millis(10)) }
    assert!(!at.exists());
}
