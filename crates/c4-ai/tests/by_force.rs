//! This program is ended by force while an AI works: the AI ends too, and so does what it started. The part of the program is
//! played by this test itself, started once more.
#![cfg(unix)]

use c4_ai::{Ask, Tools};
use c4_ctx::{Ctx, CtxConfig};
use std::os::unix::{fs::PermissionsExt, process::{CommandExt, ExitStatusExt}};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

const DIR: &str = "C4_AI_TEST_BY_FORCE";
/// One child, and one that ignores a polite request and whose parent is gone.
const SCRIPT: &str = r#"#!/bin/sh
cat > /dev/null
sleep 61 & echo $! > @/child
sh -c 'trap "" TERM HUP INT; sleep 62 & echo $! > @/orphan'
echo $$ > @/ai
exec sleep 60
"#;

/// Does nothing unless the other test starts it.
#[tokio::test(flavor = "multi_thread")]
async fn the_program() {
    let Some(dir) = std::env::var_os(DIR).map(PathBuf::from) else { return };
    let ctx = Ctx::new(CtxConfig { auto_connect: false, data_dir: dir.join("data"), ..Default::default() });
    let mut ask = Ask::new("plan", "writes a plan", "Anything");
    ask.tools = Tools::None;
    c4_ai::start(&ctx, ask).await.unwrap();
    tokio::time::sleep(Duration::from_secs(60)).await;
}

#[test]
fn the_ai_ends_with_the_program() {
    let d = tempfile::tempdir().unwrap();
    let ai = d.path().join("claude");
    std::fs::write(&ai, SCRIPT.replace('@', &d.path().display().to_string())).unwrap();
    std::fs::set_permissions(&ai, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut program = Command::new(std::env::current_exe().unwrap()).args(["the_program", "--exact"]).env(DIR, d.path()).env("COMPOSER_CLAUDE", &ai).stdout(Stdio::null()).process_group(0).spawn().unwrap();
    // An AI that a person started: not ours.
    let mut other = Command::new("sleep").arg("60").process_group(0).spawn().unwrap();
    let runs = |pid: &str| Command::new("kill").args(["-0", pid]).stderr(Stdio::null()).status().unwrap().success();
    let read = |n: &str| std::fs::read_to_string(d.path().join(n)).unwrap_or_default().trim().to_string();
    for _ in 0..1000 { if !read("ai").is_empty() { break } std::thread::sleep(Duration::from_millis(10)); }
    let all = [read("ai"), read("child"), read("orphan")];
    assert!(all.iter().all(|p| !p.is_empty() && runs(p)), "{all:?}");
    // With its whole group, as a terminal or a task manager may do it.
    let _ = Command::new("kill").args(["-KILL", "--", &format!("-{}", program.id())]).status().unwrap();
    assert_eq!(program.wait().unwrap().signal(), Some(9));
    for _ in 0..200 { if !all.iter().any(|p| runs(p)) { break } std::thread::sleep(Duration::from_millis(10)); }
    let left: Vec<_> = all.iter().filter(|p| runs(p)).collect();
    let safe = other.try_wait().unwrap().is_none();
    let _ = (other.kill(), other.wait());
    assert!(left.is_empty(), "still there: {left:?} of {all:?}");
    assert!(safe, "somebody else's program was ended");
}
