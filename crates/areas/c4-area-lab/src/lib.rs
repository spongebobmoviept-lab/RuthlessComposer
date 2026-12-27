//! Run Control4's virtual Director on this computer, to try a plan without a real controller.
//!
//! The "virtual Director" is Control4's OWN Director software in PC/emulate mode (`Director.exe /EMULATE`), which binds
//! TCP 5021 like a real controller — it is NOT a fake we wrote. On Windows it is installed per version under
//! `C:\Program Files (x86)\Control4\Shared\<version>\Director\Director.exe` (many versions side by side); on Linux it is
//! run through a configured launch command (Wine). This area:
//!
//! * `virtual_versions` — list the installed versions (Windows).
//! * `virtual_start` — start it, wait until 5021 answers, connect, and PROVE what came up is a virtual Director on THIS
//!   computer (`GetDirectorInfo` name == "windows", address local) before using it. If 5021 is already held, it says so
//!   instead of hanging. It leaves the session connected to the virtual Director.
//! * `virtual_status` — the installed versions, whether the one we started is still running (pid + exe path), and
//!   whether the open session is that virtual Director.
//! * `virtual_stop` — stop ONLY the process we started, checked by process id AND executable path (never by name), so it
//!   is safe even after this program was restarted in between; then wait until 5021 goes quiet.
//!
//! Back end only; there is no window here. It never manages a Director it did not start, and never one that is not a
//! local virtual Director — so a real house can never be touched through this area.

use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::time::{sleep, timeout};

pub mod shell;
pub const KEY: &str = "lab";
/// CREATE_NO_WINDOW: a console program started by a window program gets a window of its own without it.
#[cfg(windows)]
pub(crate) const NO_WINDOW: u32 = 0x0800_0000;
/// A console program for this one to ask something of, without a window.
#[cfg(windows)]
fn hidden(program: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(program);
    c.creation_flags(NO_WINDOW);
    c
}

/// The Director port; the virtual Director binds it like a real controller.
const PORT: u16 = c4_core::DIRECTOR_PORT;
const LOCAL: &str = "127.0.0.1";
const STATE_FILE: &str = "virtual-director.json";
/// How long to wait for the virtual Director to answer after a start.
const START_WAIT: Duration = Duration::from_secs(120);
/// How long to wait for it to stop answering after a stop.
const STOP_WAIT: Duration = Duration::from_secs(45);

pub const OPS: &[OpInfo] = &[
    OpInfo::read(
        "virtual_versions",
        "The versions of Control4's virtual Director installed on this computer, newest first. Empty where none are installed (e.g. Linux, where a launch command is used instead).",
    )
    .local()
    .quiet(),
    OpInfo::write(
        "virtual_start",
        "Start Control4's virtual Director (Director.exe /EMULATE) on this computer and connect to it, so a plan can be tried without a real house. It checks 5021 is free first, waits until the Director answers, and proves what came up is a virtual Director on this computer before using it. Only for testing; a real controller is never touched.",
    )
    .args(r#"{ version?: string (an installed version, default the newest), command?: string (a launch command to use instead of an installed Director, for Wine on Linux) }"#)
    .local(),
    OpInfo::read(
        "virtual_status",
        "The installed virtual-Director versions, whether the one this program started is still running (by process id and path), and whether the open session is that virtual Director.",
    )
    .local()
    .quiet(),
    OpInfo::write(
        "virtual_stop",
        "Stop the virtual Director this program started, and only that one: checked by process id AND executable path, never by name, so it is safe after this program was restarted. Then wait until 5021 stops answering.",
    )
    .local(),
];

pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let a = Args::new(args);
    match op {
        "virtual_versions" => Ok(json!({ "versions": installed_versions() })),
        "virtual_start" => start(ctx, &a).await,
        "virtual_status" => status(ctx).await,
        "virtual_stop" => stop(ctx).await,
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

/// What we started, written to disk so `virtual_stop` works even after this program was restarted.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Started {
    pid: u32,
    /// The executable actually running, resolved from the process right after the start. `virtual_stop` kills the pid
    /// only when the process still at that id has this exact path.
    exe: String,
    port: u16,
    version: String,
    /// The launch command, when one was used instead of an installed Director.
    command: Option<String>,
    started_at: String,
}

fn state_path(ctx: &Ctx) -> AreaResult<PathBuf> {
    Ok(ctx.data_dir(KEY)?.join(STATE_FILE))
}

fn read_state(ctx: &Ctx) -> Option<Started> {
    let p = state_path(ctx).ok()?;
    let b = std::fs::read(&p).ok()?;
    serde_json::from_slice(&b).ok()
}

fn write_state(ctx: &Ctx, s: &Started) -> AreaResult<()> {
    let p = state_path(ctx)?;
    std::fs::write(&p, serde_json::to_vec_pretty(s)?)?;
    Ok(())
}

fn clear_state(ctx: &Ctx) {
    if let Ok(p) = state_path(ctx) {
        let _ = std::fs::remove_file(p);
    }
}

// ------------------------------------------------------------ ops

/// Be connected to the one that already runs, as after a first start. A session with another system is left alone: whoever
/// works there must not find themselves on the virtual one.
async fn join(ctx: &Ctx, port: u16) -> (bool, String) {
    const RUNS: &str = "A virtual Director this program started is already running.";
    let how = format!("To work with it, call connect with host {LOCAL} and port {port}.");
    if session_is_virtual(ctx).await { return (true, format!("{RUNS} Connected to it.")) }
    if ctx.is_connected() { return (false, format!("{RUNS} NOT connected to it: another system is open. {how}")) }
    match ctx.connect(LOCAL, Some(port), None).await {
        Err(e) => (false, format!("{RUNS} NOT connected to it: {} {how}", e.message)),
        Ok(_) if session_is_virtual(ctx).await => (true, format!("{RUNS} Connected to it.")),
        Ok(_) => { ctx.disconnect().await; (false, format!("What answers on port {port} is not the virtual Director. Not connected.")) }
    }
}

async fn start(ctx: &Ctx, a: &Args) -> AreaResult {
    // Already ours and still running? Do not start a second one.
    if let Some(s) = read_state(ctx) {
        if pid_exe(s.pid).is_some_and(|e| same_path(&e, &s.exe)) {
            let (connected, note) = join(ctx, s.port).await;
            return Ok(json!({
                "started": false, "already_running": true, "version": s.version, "port": s.port, "pid": s.pid,
                "virtual": true, "connected": connected, "note": note,
            }));
        }
        // Stale record: nothing (or something else) at that pid now. Forget it.
        clear_state(ctx);
    }

    let command = a.opt_str("command")?.map(str::to_string);
    let want_version = a.opt_str("version")?.map(str::to_string);

    // Work out what to launch: a configured command, or an installed Director.
    let (program, args_v, cwd, version) = match &command {
        Some(cmd) => {
            let parts = split_command(cmd);
            let program = parts
                .first()
                .cloned()
                .ok_or_else(|| AreaError::bad_request("The launch command is empty."))?;
            (program, parts[1..].to_vec(), None, want_version.unwrap_or_default())
        }
        None => {
            let installed = installed_versions();
            if installed.is_empty() {
                return Err(AreaError::bad_request(
                    "Control4 Director is not installed on this computer. On Windows it installs under \
                     C:\\Program Files (x86)\\Control4\\Shared\\<version>\\Director. On Linux, give a launch \
                     command (for Wine) instead.",
                ));
            }
            let version = match &want_version {
                Some(v) if installed.iter().any(|x| x == v) => v.clone(),
                Some(v) => {
                    return Err(AreaError::bad_request(format!(
                        "Version {v} is not installed. Installed: {}.",
                        installed.join(", ")
                    )))
                }
                None => installed[0].clone(),
            };
            let exe = director_exe(&version);
            let dir = exe.parent().map(|p| p.to_path_buf());
            (exe.to_string_lossy().into_owned(), vec!["/EMULATE".to_string()], dir, version)
        }
    };

    // 5021 must be free, or we would be talking to whatever already holds it.
    if port_answers(LOCAL, PORT).await {
        return Err(AreaError::bad_request(
            "Port 5021 is already in use. A Director may already be running, or a stale remote-access session or \
             wineserver is holding it. Free it (stop the other Director / kill the leftover) and try again.",
        ));
    }

    // Launch. We do not keep the child handle: the disk record (pid + exe path) is the source of truth, so stop works
    // even across a restart of this program.
    let mut cmd = std::process::Command::new(&program);
    cmd.args(&args_v)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // Our own launcher sets NoDefaultCurrentDirectoryInExePath; the Director inherits it and then cannot
    // find its own unzip.exe, so every .c4z driver fails to load. Clear it for the Director we start.
    cmd.env_remove("NoDefaultCurrentDirectoryInExePath");
    // It unpacks each driver through a shell, and every one of those would be a window on the screen.
    #[cfg(windows)]
    shell::give(&mut cmd);
    // A launch command can be a console program itself.
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(NO_WINDOW); }
    if let Some(dir) = &cwd {
        cmd.current_dir(dir);
    }
    let child = cmd
        .spawn()
        .map_err(|e| AreaError::internal(format!("Could not start the virtual Director ({program}): {e}")))?;
    let pid = child.id();
    // Drop the handle without waiting: the process keeps running on its own.
    drop(child);

    // Record what is actually running at that pid (resolved), falling back to the program we launched.
    let exe = pid_exe(pid).unwrap_or_else(|| program.clone());
    let state = Started {
        pid,
        exe,
        port: PORT,
        version: version.clone(),
        command: command.clone(),
        started_at: chrono::Utc::now().to_rfc3339(),
    };
    write_state(ctx, &state)?;

    // Wait until 5021 answers.
    if !wait_for(LOCAL, PORT, true, START_WAIT).await {
        let _ = kill_pid(pid);
        clear_state(ctx);
        return Err(AreaError::internal(format!(
            "The virtual Director was started (version {version}) but did not answer on 5021 within {}s.",
            START_WAIT.as_secs()
        )));
    }

    // Connect and PROVE it is a local virtual Director before we treat it as ours.
    ctx.connect(LOCAL, Some(PORT), None).await?;
    let info = match ctx.call("GetDirectorInfo", &[]).await {
        Ok(r) => c4_core::decode::director_info(&r.root),
        Err(e) => {
            ctx.disconnect().await;
            let _ = kill_pid(pid);
            clear_state(ctx);
            return Err(AreaError::internal(format!(
                "The virtual Director answered but GetDirectorInfo failed: {}. It was stopped.",
                e.message
            )));
        }
    };
    let host_local = ctx.target().map(|t| is_local(&t.host)).unwrap_or(true);
    if !c4_area_tools::update::is_virtual(&info.name, "") || !host_local {
        ctx.disconnect().await;
        let _ = kill_pid(pid);
        clear_state(ctx);
        return Err(AreaError::internal(format!(
            "What came up on 5021 is not a local virtual Director (name \"{}\"). It was stopped; nothing else was touched.",
            info.name
        )));
    }

    Ok(json!({
        "started": true,
        "version": version,
        "port": PORT,
        "pid": pid,
        "director": { "name": info.name, "uuid": info.uuid },
        "virtual": true,
        "connected": true,
        "note": "Connected to the virtual Director. On a version's first start, Windows may raise a firewall prompt for \
                 Director.exe; warn the person before allowing it.",
    }))
}

async fn status(ctx: &Ctx) -> AreaResult {
    let versions = installed_versions();
    let state = read_state(ctx);
    let running = state
        .as_ref()
        .is_some_and(|s| pid_exe(s.pid).is_some_and(|e| same_path(&e, &s.exe)));
    // Is the OPEN session the virtual Director?
    let session_virtual = session_is_virtual(ctx).await;
    // One that another program or another copy of this one started: said, and never managed from here.
    let other = if session_virtual && !running { Some(c4_area_drivers::files::version(ctx).await) } else { None };
    Ok(json!({
        "versions": versions,
        "running": running,
        "started_elsewhere": other.map(|v| match v { Ok(v) => json!({ "version": v }), Err(why) => json!({ "version": null, "note": why }) }),
        "started": state.as_ref().map(|s| json!({ "version": s.version, "port": s.port, "pid": s.pid, "started_at": s.started_at })),
        "session_is_virtual": session_virtual,
    }))
}

async fn stop(ctx: &Ctx) -> AreaResult {
    let Some(s) = read_state(ctx) else {
        return Ok(json!({ "stopped": false, "reason": "This program did not start a virtual Director." }));
    };
    // Only kill if the process still at that pid is the very one we started (pid AND path).
    match pid_exe(s.pid) {
        Some(e) if same_path(&e, &s.exe) => {}
        _ => {
            clear_state(ctx);
            return Ok(json!({
                "stopped": false, "pid": s.pid,
                "reason": "The virtual Director we started is not running any more (or its process id now belongs to something else). Nothing was killed.",
            }));
        }
    }
    // If the open session is that virtual Director, close it first.
    if session_is_virtual(ctx).await {
        ctx.disconnect().await;
    }
    kill_pid(s.pid).map_err(|e| AreaError::internal(format!("Could not stop the virtual Director (pid {}): {e}", s.pid)))?;
    let gone = wait_for(LOCAL, PORT, false, STOP_WAIT).await;
    clear_state(ctx);
    Ok(json!({
        "stopped": true,
        "pid": s.pid,
        "version": s.version,
        "port_quiet": gone,
        "note": if gone { "The virtual Director was stopped and no longer answers on 5021." } else { "The process was killed but 5021 still answered within the wait; check for a leftover." },
    }))
}

/// True when the open session is a local virtual Director. Side-effect free beyond one read call on the live session.
async fn session_is_virtual(ctx: &Ctx) -> bool {
    if !ctx.is_connected() {
        return false;
    }
    if !ctx.target().map(|t| is_local(&t.host)).unwrap_or(false) {
        return false;
    }
    match ctx.call("GetDirectorInfo", &[]).await {
        Ok(r) => {
            let info = c4_core::decode::director_info(&r.root);
            c4_area_tools::update::is_virtual(&info.name, "")
        }
        Err(_) => false,
    }
}

// ------------------------------------------------------------ waiting on the port

/// True when something answers a TCP connect on the port (it is up).
async fn port_answers(host: &str, port: u16) -> bool {
    matches!(
        timeout(Duration::from_secs(4), tokio::net::TcpStream::connect((host, port))).await,
        Ok(Ok(_))
    )
}

/// Poll the port until it is up (`want=true`) or quiet (`want=false`), or the time runs out.
async fn wait_for(host: &str, port: u16, want: bool, most: Duration) -> bool {
    let began = Instant::now();
    loop {
        if port_answers(host, port).await == want {
            return true;
        }
        if began.elapsed() >= most {
            return false;
        }
        sleep(Duration::from_secs(2)).await;
    }
}

fn is_local(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    let h = h.strip_prefix('[').and_then(|x| x.strip_suffix(']')).unwrap_or(&h);
    h == "127.0.0.1" || h == "localhost" || h == "::1" || h.starts_with("127.")
}

// ------------------------------------------------------------ installed versions (Windows)

#[cfg(windows)]
fn shared_dir() -> PathBuf {
    PathBuf::from(r"C:\Program Files (x86)\Control4\Shared")
}

/// The versions installed under the Shared folder, newest first. Only Windows carries installed Directors; elsewhere a
/// launch command is given instead, so the list is empty.
fn installed_versions() -> Vec<String> {
    #[cfg(windows)]
    {
        let mut v: Vec<String> = std::fs::read_dir(shared_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join("Director").join("Director.exe").is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        v.sort_by(|a, b| version_key(b).cmp(&version_key(a)));
        v
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
fn director_exe(version: &str) -> PathBuf {
    shared_dir().join(version).join("Director").join("Director.exe")
}
#[cfg(not(windows))]
fn director_exe(version: &str) -> PathBuf {
    // No installed layout off Windows; a launch command is expected instead. This path only appears in messages.
    PathBuf::from(version)
}

/// Compare dotted numeric versions (e.g. "4.3.0" vs "3.4.3") component by component. Only the Windows version list and
/// the tests order versions; off Windows the list is empty.
#[cfg(any(windows, test))]
fn version_key(v: &str) -> Vec<u64> {
    v.split('.').map(|p| p.trim().parse().unwrap_or(0)).collect()
}

/// Split a launch command into program + arguments on whitespace.
// TODO: this does not honour quotes; a path with spaces must be given without them or via a wrapper script. A proper
// shell-style split (shlex) would be better once a dependency for it is agreed.
fn split_command(cmd: &str) -> Vec<String> {
    cmd.split_whitespace().map(str::to_string).collect()
}

// ------------------------------------------------------------ process by id + path (per OS, no extra crate)

/// The executable path of the live process at `pid`, or `None` if it is not alive / cannot be read.
#[cfg(target_os = "linux")]
fn pid_exe(pid: u32) -> Option<String> {
    std::fs::read_link(format!("/proc/{pid}/exe"))
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

#[cfg(windows)]
fn pid_exe(pid: u32) -> Option<String> {
    // No process crate in the tree; ask PowerShell for the path of the process at this id.
    let out = hidden("powershell")
        .args([
            "-NoProfile",
            "-Command",
            &format!("(Get-Process -Id {pid} -ErrorAction SilentlyContinue).Path"),
        ])
        .output()
        .ok()?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!path.is_empty()).then_some(path)
}

// macOS (and any other unix without /proc): a process crate is needed to read a pid's path reliably. Until then, stop
// cannot confirm a configured-command Director on macOS by path. Director is Windows-only anyway, so this is a gap only
// for a Wine/command setup on macOS.
#[cfg(all(unix, not(target_os = "linux")))]
fn pid_exe(_pid: u32) -> Option<String> {
    None
}

#[cfg(unix)]
fn kill_pid(pid: u32) -> std::io::Result<()> {
    // `.output()` captures stdout/stderr so a child's chatter never reaches our MCP stdio channel.
    let ok = std::process::Command::new("kill")
        .arg(pid.to_string())
        .output()?
        .status
        .success();
    if ok {
        Ok(())
    } else {
        Err(std::io::Error::new(std::io::ErrorKind::Other, "kill reported failure"))
    }
}

#[cfg(windows)]
fn kill_pid(pid: u32) -> std::io::Result<()> {
    // `.output()` captures taskkill's "SUCCESS:" line so it never leaks into our MCP stdio channel.
    let ok = hidden("taskkill")
        .args(["/PID", &pid.to_string(), "/F"])
        .output()?
        .status
        .success();
    if ok {
        Ok(())
    } else {
        Err(std::io::Error::new(std::io::ErrorKind::Other, "taskkill reported failure"))
    }
}

/// Compare two executable paths for the pid-and-path check. Exact on unix; case-insensitive on Windows (its paths are).
fn same_path(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.trim().eq_ignore_ascii_case(b.trim())
    } else {
        a.trim() == b.trim()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_sort_newest_first() {
        let mut v = vec!["3.4.3".to_string(), "4.3.0".to_string(), "3.1.1".to_string(), "3.4.2".to_string()];
        v.sort_by(|a, b| version_key(b).cmp(&version_key(a)));
        assert_eq!(v, vec!["4.3.0", "3.4.3", "3.4.2", "3.1.1"]);
    }

    #[test]
    fn local_addresses() {
        assert!(is_local("127.0.0.1"));
        assert!(is_local("localhost"));
        assert!(is_local("::1"));
        assert!(is_local("[::1]"));
        assert!(!is_local("203.0.113.5"));
        assert!(!is_local("198.51.100.7"));
    }

    #[test]
    fn command_split() {
        assert_eq!(split_command("wine Director.exe /EMULATE"), vec!["wine", "Director.exe", "/EMULATE"]);
        assert!(split_command("   ").is_empty());
    }

    #[test]
    fn state_round_trip() {
        let s = Started {
            pid: 4321,
            exe: "/usr/bin/wine".into(),
            port: PORT,
            version: "4.3.0".into(),
            command: Some("wine Director.exe /EMULATE".into()),
            started_at: "2026-12-26T12:00:00+00:00".into(),
        };
        let b = serde_json::to_vec(&s).unwrap();
        let back: Started = serde_json::from_slice(&b).unwrap();
        assert_eq!(back.pid, 4321);
        assert_eq!(back.version, "4.3.0");
    }
}
