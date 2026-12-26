//! The document outside of this program: the name of a copy, and another program that opens it.
use std::path::Path;
use std::process::{Command, Stdio};

/// "Example 5: Installation/Guide" as the name of a file.
pub fn file_name(title: &str, path: &Path) -> String {
    let name: String = title.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c }).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_matches(['.', ' ']).chars().take(120).collect::<String>();
    let end = path.extension().and_then(|e| e.to_str()).unwrap_or("pdf");
    format!("{}.{end}", if name.is_empty() { "Guide" } else { name.trim_end() })
}

/// Let the computer open a file or an address with the program it has for it.
pub fn open(what: &str) -> Result<(), String> {
    let mut c = if cfg!(target_os = "macos") { let mut c = Command::new("open"); c.arg(what); c }
        else if cfg!(windows) { let mut c = Command::new("rundll32"); c.args(["url.dll,FileProtocolHandler", what]); c }
        else { let mut c = Command::new("xdg-open"); c.arg(what); c };
    let mut kid = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|_| "This computer has no program that opens it".to_string())?;
    // It ends on its own; somebody has to take note of that.
    std::thread::spawn(move || kid.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let file = Path::new("/tmp/a-1234.pdf");
        assert_eq!(file_name("Example 5: In/Out  \"Guide\"", file), "Example 5 In Out Guide.pdf");
        assert_eq!(file_name("..", file), "Guide.pdf");
    }
}
