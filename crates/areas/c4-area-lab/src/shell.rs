//! The command shell for a virtual Director, without a window.
//!
//! The Director is a window program and unpacks every .c4z driver with `system("unzip ...")`. Windows gives each of those a
//! console window of its own, and Windows Terminal keeps the ones that end with an error: 300 were on a screen one morning.
//! A flag at the start of the Director does not reach what it starts. But `system` asks `COMSPEC` which shell to use, so the
//! Director is told to use this program, which runs the same line in the real shell with a console nobody sees.
use std::sync::atomic::{AtomicBool, Ordering};

/// Set for the Director we start, and so for what it starts: this program is its shell. The value is the real one.
pub const SHELL_FOR: &str = "COMPOSER_SHELL_FOR";
/// Whether this program can be the shell. A program that never asked [`as_shell`] would open its window for every driver.
#[cfg_attr(not(windows), allow(dead_code))]
static CAN: AtomicBool = AtomicBool::new(false);
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn can() -> bool { CAN.load(Ordering::Relaxed) }

/// What stands after the name of the program in a command line. `system` puts the name there without quotes, also one with
/// spaces in it, so the name it was called by (`own`) is taken off as it is.
#[cfg_attr(not(windows), allow(dead_code))]
fn rest<'a>(line: &'a [u16], own: &[u16]) -> &'a [u16] {
    let quote = u16::from(b'"');
    let space = |c: &u16| *c == 32 || *c == 9;
    let after = match line {
        [q, tail @ ..] if *q == quote => tail.iter().position(|c| *c == quote).map_or(&[][..], |at| &tail[at + 1..]),
        _ if !own.is_empty() && line.starts_with(own) && line.get(own.len()).is_none_or(space) => &line[own.len()..],
        _ => line.iter().position(space).map_or(&[][..], |at| &line[at..]),
    };
    &after[after.iter().position(|c| !space(c)).unwrap_or(after.len())..]
}
/// `/c` and something to do: the only thing `system` asks a shell for.
#[cfg_attr(not(windows), allow(dead_code))]
fn asks(rest: &[u16]) -> bool { matches!(rest, [a, b, c, _, ..] if *a == u16::from(b'/') && (*b | 32) == u16::from(b'c') && *c == 32) }

/// The first thing `main` asks. With an answer this start was one line for the shell, and the program ends with that code.
#[cfg(not(windows))]
pub fn as_shell() -> Option<i32> { None }
#[cfg(windows)]
pub fn as_shell() -> Option<i32> {
    use std::os::windows::{ffi::{OsStrExt, OsStringExt}, process::CommandExt};
    #[link(name = "kernel32")]
    unsafe extern "system" { fn GetCommandLineW() -> *const u16; }
    CAN.store(true, Ordering::Relaxed);
    let real = std::env::var_os(SHELL_FOR)?;
    // The line as it came: cut into arguments and put together again, the quotes would not be the same.
    let line: Vec<u16> = unsafe {
        let p = GetCommandLineW();
        (0..).map(|i| *p.add(i)).take_while(|c| *c != 0).collect()
    };
    let own: Vec<u16> = std::env::var_os("COMSPEC").unwrap_or_default().encode_wide().collect();
    let rest = rest(&line, &own);
    // Whatever else this was, it is not somebody who wants a window.
    if !asks(rest) { return Some(1) }
    let done = std::process::Command::new(&real).raw_arg(std::ffi::OsString::from_wide(rest)).env("COMSPEC", &real).env_remove(SHELL_FOR).creation_flags(super::NO_WINDOW).status();
    Some(done.ok().and_then(|s| s.code()).unwrap_or(1))
}

/// Tell a Director that is about to start which shell to use.
#[cfg(windows)]
pub(crate) fn give(cmd: &mut std::process::Command) {
    let (true, Ok(me)) = (can(), std::env::current_exe()) else { return };
    let real = std::env::var_os("COMSPEC").unwrap_or_else(|| {
        std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\cmd.exe").into_os_string()
    });
    cmd.env("COMSPEC", me).env(SHELL_FOR, real);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_line_for_the_shell_is_what_stands_after_its_name() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        let own = r"C:\Users\Jörg K\Composer\app\composer-app.exe";
        let ask = r#"/c unzip "a b.c4z" -d "x y" > unzip.out"#;
        for line in [format!("{own} {ask}"), format!("\"{own}\" {ask}"), format!("cmd.exe  {ask}")] {
            assert_eq!(String::from_utf16(rest(&w(&line), &w(own))).unwrap(), ask, "{line}");
            assert!(asks(rest(&w(&line), &w(own))));
        }
        // No name that only begins the same, and nothing that is no line for a shell.
        assert_eq!(rest(&w("C:\\a\\b.exe2 /c x"), &w("C:\\a\\b.exe")), w("/c x"));
        for no in ["C:\\a.exe", "C:\\a.exe --mcp", "C:\\a.exe /c", "\"C:\\a.exe", ""] { assert!(!asks(rest(&w(no), &w("C:\\a.exe"))), "{no}") }
        assert!(asks(rest(&w("C:\\a.exe /C dir"), &w("C:\\a.exe"))));
    }
    #[test]
    fn a_program_that_never_asked_is_no_shell() { assert!(!can() && as_shell().is_none() || cfg!(windows)); }
}
