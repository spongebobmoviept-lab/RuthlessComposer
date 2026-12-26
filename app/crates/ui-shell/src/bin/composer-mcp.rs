//! What an AI starts: carries its lines to the Composer that is open on this computer, and the
//! answers back. It has no controller session, no login and no settings of its own.
#[cfg(unix)]
fn main() -> std::process::ExitCode {
    use std::io::{BufRead, Write};
    use std::os::unix::net::UnixStream;
    let at = ui_shell::door::path();
    if std::env::args().nth(1).as_deref() == Some("--check") {
        return match UnixStream::connect(&at) { Ok(_) => { println!("Composer is open and can be reached."); 0.into() } Err(_) => { println!("Composer is not open on this computer."); 1.into() } };
    }
    // Composer may be opened after the AI, and closed and opened again: join when there is something to say.
    let mut hello: Option<String> = None;
    let mut line_out: Option<UnixStream> = None;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() { continue }
        let m: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
        let first = m["method"] == "initialize";
        if first { hello = Some(line.clone()) }
        for again in [false, true] {
            if line_out.is_none() { line_out = join(&at, hello.as_deref().filter(|_| !first)) }
            let sent = line_out.as_mut().is_some_and(|s| s.write_all(format!("{line}\n").as_bytes()).is_ok());
            if sent { break }
            line_out = None;
            if again && let Some(id) = m.get("id") {
                let r = if first { serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": { "protocolVersion": m["params"]["protocolVersion"], "capabilities": { "tools": {} }, "serverInfo": { "name": "composer", "version": env!("CARGO_PKG_VERSION") }, "instructions": "Composer is not open. Ask the person to open it, then call c4_status." } }) }
                    else if m["method"] == "tools/list" { serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": ui_shell::door::tools() } }) }
                    else { serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": "Composer is not open on this computer. Ask the person to open it, then try again." } }) };
                println!("{r}");
            }
        }
    }
    // The last answers are still on their way.
    if let Some(s) = line_out { let _ = s.shutdown(std::net::Shutdown::Write); for _ in 0..1200 { if DONE.load(std::sync::atomic::Ordering::Relaxed) { break } std::thread::sleep(std::time::Duration::from_millis(50)) } }
    0.into()
}
#[cfg(unix)]
static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Connect, say hello again after a restart of Composer, and carry its answers to the AI.
#[cfg(unix)]
fn join(at: &std::path::Path, hello: Option<&str>) -> Option<std::os::unix::net::UnixStream> {
    use std::io::{BufRead, BufReader, Write};
    let mut s = std::os::unix::net::UnixStream::connect(at).ok()?;
    let mut r = BufReader::new(s.try_clone().ok()?);
    if let Some(h) = hello { s.write_all(format!("{h}\n").as_bytes()).ok()?; let mut skip = String::new(); r.read_line(&mut skip).ok()?; }
    DONE.store(false, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(move || { for l in r.lines() { let Ok(l) = l else { break }; let mut o = std::io::stdout().lock(); if writeln!(o, "{l}").and_then(|()| o.flush()).is_err() { break } } DONE.store(true, std::sync::atomic::Ordering::Relaxed) });
    Some(s)
}
#[cfg(not(unix))]
fn main() { eprintln!("Joining an AI is not built for this kind of computer yet."); std::process::exit(1) }
