//! The whole way with a stand-in for the AI program: a small script that answers like Claude Code and writes down what it got.
#![cfg(unix)]

use c4_ai::{Ai, Ask, Event, Tool, Tools};
use c4_ctx::{json, Ctx, CtxConfig, Value};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

const SCRIPT: &str = r#"#!/bin/sh
if [ "$1" = auth ]; then echo "{\"loggedIn\": $(cat @/signed), \"email\": \"somebody@example.com\"}"; exit 0; fi
cat > @/asked
echo "$*" > @/words
ls > @/files
if grep -q SLOW @/asked; then echo $$ > @/pid; sleep 61 & echo $! > @/own; echo '{"type":"assistant","message":{"content":[{"type":"text","text":"One moment."}]}}'; exec sleep 60; fi
if grep -q BROKEN @/asked; then echo 'Invalid API key · Please run /login' >&2; exit 1; fi
echo '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"1","name":"mcp__composer__rooms","input":{}}]}}'
echo '{"type":"result","is_error":false,"result":"There are two rooms."}'
"#;

fn put(p: &Path, text: &str) {
    std::fs::write(p, text).unwrap();
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
}
async fn over(place: &str) -> Value {
    for _ in 0..600 {
        let v = c4_ai::follow(place);
        if v["state"] != "running" { return v }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("it never ended: {}", c4_ai::follow(place));
}

// One test: the program is named in the environment, which all tests of a file share.
#[tokio::test(flavor = "multi_thread")]
async fn from_the_question_to_the_answer() {
    let d = tempfile::tempdir().unwrap();
    let at = |n: &str| d.path().join(n);
    let read = |n: &str| std::fs::read_to_string(at(n)).unwrap();
    let ctx = Ctx::new(CtxConfig { auto_connect: false, data_dir: at("data"), ..Default::default() });
    let op = |op: &'static str, a: Value| { let ctx = ctx.clone(); async move { c4_ai::dispatch(op, a, &ctx).await } };
    for k in ["CLAUDE", "CODEX", "GEMINI"] { std::env::set_var(format!("COMPOSER_{k}"), at(&k.to_lowercase())) }

    // Without any AI: said in plain words, and nothing else breaks.
    let v = op("list", json!({})).await.unwrap();
    assert_eq!((&v["using"], &v["ready"], &v["all"][0]["says"]), (&Value::Null, &json!(false), &json!("Not on this computer.")));
    assert!(v["says"].as_str().unwrap().contains("works without"));
    assert_eq!(op("ask", json!({ "text": "Hello" })).await.unwrap_err().code, "not_found");
    assert_eq!(op("follow", json!({})).await.unwrap()["state"], "idle");

    std::fs::write(at("signed"), "true").unwrap();
    put(&at("claude"), &SCRIPT.replace('@', &d.path().display().to_string()));
    put(&at("codex"), "#!/bin/sh\nexit 1\n");
    let v = op("list", json!({ "again": true })).await.unwrap();
    assert_eq!((&v["using"], &v["ready"], &v["all"][0]["signed_in"], &v["all"][1]["signed_in"], &v["all"][2]["installed"]), (&json!("claude"), &json!(true), &json!(true), &json!(false), &json!(false)));
    assert!(!v.to_string().contains("example.com"), "the mail address stays where it is");

    // A question of a page: its own tools, a file, and what it wants to show itself.
    std::fs::write(at("offer.txt"), "Four dimmers").unwrap();
    std::fs::write(at("plan.png"), "x").unwrap();
    let mut ask = Ask::new("workshop", "makes a driver", "How many rooms?");
    ask.system = "Be brief.".into();
    ask.files = vec![at("offer.txt"), at("plan.png")];
    ask.tools = Tools::Here(vec![Tool::new("rooms", "The rooms", json!({ "type": "object" }), |_| async { Ok(json!(2)) }).says("Counts the rooms")]);
    let (tx, rx) = std::sync::mpsc::channel();
    ask.on = Some(Box::new(move |e| { if let Event::Uses(t, _) = &e { tx.send(t.to_string()).unwrap() } None }));
    let v = c4_ai::start(&ctx, ask).await.unwrap();
    assert_eq!((&v["state"], &v["ai"]), (&json!("running"), &json!("Claude Code")));
    let v = over("workshop").await;
    assert_eq!((&v["state"], &v["said"], &v["steps"][0]["text"], &v["error"]), (&json!("done"), &json!("There are two rooms."), &json!("Counts the rooms"), &Value::Null), "{v}");
    assert_eq!(v["talk"], json!([{ "who": "person", "text": "How many rooms?" }, { "who": "ai", "text": "There are two rooms." }]));
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), ["rooms"]);
    assert!(read("asked").contains("Four dimmers") && read("asked").contains("plan.png"));
    assert_eq!(read("files"), "plan.png\n", "it sees the files of the person, not how to get in");
    assert!(read("words").contains("mcp__composer__rooms,Read"), "{}", read("words"));

    // Going on with the same talk.
    let mut ask = Ask::new("workshop", "makes a driver", "And upstairs?");
    ask.more = true;
    // What a page finds wrong at the end counts.
    ask.on = Some(Box::new(|e| matches!(e, Event::Ended).then(|| "It ended without a driver.".into())));
    c4_ai::start(&ctx, ask).await.unwrap();
    let v = over("workshop").await;
    assert_eq!((&v["state"], &v["error"]), (&json!("failed"), &json!("It ended without a driver.")));
    assert!(read("asked").contains("You: There are two rooms.") && read("asked").contains("And upstairs?"));

    // One at a time in a place, and it can be stopped.
    op("ask", json!({ "text": "SLOW" })).await.unwrap();
    assert_eq!(op("ask", json!({ "text": "Again" })).await.unwrap_err().code, "conflict");
    while c4_ai::follow("ask")["said"] == "" { tokio::time::sleep(Duration::from_millis(5)).await }
    assert_eq!(op("stop", json!({})).await.unwrap()["stopping"], true);
    assert_eq!(over("ask").await["state"], "stopped");
    op("ask", json!({ "text": "BROKEN" })).await.unwrap();
    assert!(over("ask").await["error"].as_str().unwrap().contains("not signed in"));
    assert_eq!(op("forget", json!({})).await.unwrap()["talk"], json!([]));

    // Picked by the person: never replaced by another one.
    assert_eq!(op("choose", json!({ "ai": "gemini" })).await.unwrap_err().code, "not_found");
    assert_eq!(op("choose", json!({ "ai": "codex" })).await.unwrap()["using"], "codex");
    assert_eq!(c4_ai::current(&ctx).unwrap().0, Ai::Codex);
    std::fs::remove_file(at("codex")).unwrap();
    assert!(op("ask", json!({ "text": "Hello" })).await.unwrap_err().message.contains("Pick another one"));
    assert_eq!(op("choose", json!({ "ai": "" })).await.unwrap()["using"], "claude");

    // The program closes while one works: it is gone, not left behind.
    op("choose", json!({ "ai": "claude" })).await.unwrap();
    let ask = json!({ "text": "SLOW once more" });
    op("ask", ask).await.unwrap();
    while c4_ai::follow("ask")["said"] == "" { tokio::time::sleep(Duration::from_millis(5)).await }
    let runs = |pid: &str| std::process::Command::new("kill").args(["-0", pid.trim()]).stderr(std::process::Stdio::null()).status().unwrap().success();
    let pid = read("pid");
    let own = read("own");
    assert!(runs(&pid) && runs(&own));
    let t = std::time::Instant::now();
    tokio::task::spawn_blocking(c4_ai::end_all).await.unwrap();
    // What the AI started itself is nobody's child now: the system needs a moment to clear it away.
    for _ in 0..100 { if !runs(&own) { break } tokio::time::sleep(Duration::from_millis(10)).await }
    assert!(!runs(&own), "what the AI started still runs");
    assert!(!runs(&pid) && t.elapsed() < Duration::from_secs(2), "it still runs");
    c4_ai::end_all();
}
