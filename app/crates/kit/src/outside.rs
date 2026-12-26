//! Another program of this computer: it opens a file, a folder or an address.
use std::process::{Command, Stdio};

/// Let the computer open it with the program it has for that. A folder opens in the file manager.
pub fn open(what: &str) -> Result<(), String> {
    let mut c = if cfg!(target_os = "macos") { let mut c = Command::new("open"); c.arg(what); c }
        else if cfg!(windows) { let mut c = Command::new("rundll32"); c.args(["url.dll,FileProtocolHandler", what]); c }
        else { let mut c = Command::new("xdg-open"); c.arg(what); c };
    let mut kid = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|_| "This computer has no program that opens it".to_string())?;
    // It ends on its own; somebody has to take note of that.
    std::thread::spawn(move || kid.wait());
    Ok(())
}
