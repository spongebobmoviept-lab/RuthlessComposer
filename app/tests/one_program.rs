//! There is one program: the window, and with --mcp what an AI starts.
use std::io::Write;
use std::process::{Command, Stdio};

fn start(dir: &std::path::Path, words: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_composer"));
    c.args(words).env("COMPOSER_CONFIG", dir).env("C4COMPOSER_CONFIG_DIR", dir).env("C4D_DATA_DIR", dir.join("data")).env_remove("COMPOSER_SOCKET").env_remove("C4_HOST").env_remove("C4_CERT").env_remove("C4_KEY");
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    c
}
#[test]
fn the_window_program_is_also_what_an_ai_starts() {
    let dir = std::env::temp_dir().join(format!("composer-one-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut c = start(&dir, &["--mcp"]).spawn().unwrap();
    let say = [r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#, r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"c4_areas","arguments":{}}}"#];
    writeln!(c.stdin.take().unwrap(), "{}", say.join("\n")).unwrap();
    let o = c.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(text.lines().count() == 3 && text.contains("c4_status"), "{text}\n{}", String::from_utf8_lossy(&o.stderr));
    // Without a window it brings every area itself.
    let areas = text.lines().last().unwrap();
    for a in ["system", "connections", "programming", "agents", "media", "tools", "drivers", "navigator", "docs", "net", "migrate"] { assert!(areas.contains(a), "no {a} in {areas}") }
    let o = start(&dir, &["--mcp", "--check"]).output().unwrap();
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stdout).contains("not open on this computer"));
    let _ = std::fs::remove_dir_all(&dir);
}
