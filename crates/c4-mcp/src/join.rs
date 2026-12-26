//! Joining the program that is already open.
//!
//! The running program listens on a private socket that only this user can open ([`serve`]). An MCP
//! client starts `c4-mcp`, and that carries the client's lines to the socket and the answers back
//! ([`Pipe`]). So the AI works in the session the person has open, with the same log and the same
//! undo. Only when no program is open does `c4-mcp` open a session of its own. The program may be
//! opened or closed at any time: every request goes to whichever is there.

use crate::{stdio, Server};
#[cfg(unix)]
use c4_ctx::log::{log, Entry, Level, Source};
use c4_ctx::{json, Value};
use std::collections::HashMap;
#[cfg(unix)]
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};
#[cfg(windows)]
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::sync::mpsc;
#[cfg(unix)]
use tokio::sync::watch;
use tokio::task::JoinHandle;

/// One joined connection: a private socket on Unix, a named pipe on Windows.
#[cfg(unix)]
type Stream = UnixStream;
#[cfg(windows)]
type Stream = NamedPipeClient;

/// Where the program listens: `$COMPOSER_SOCKET`, or `ai.sock` in `$COMPOSER_CONFIG` (a second copy
/// with its own settings), or in this user's runtime folder.
#[cfg(unix)]
pub fn path() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    env("COMPOSER_SOCKET")
        .or_else(|| env("COMPOSER_CONFIG").map(|d| d.join("ai.sock")))
        .unwrap_or_else(|| {
            env("XDG_RUNTIME_DIR").unwrap_or_else(c4_ctx::c4_core::place::state).join("c4composer").join("ai.sock")
        })
}

/// On Windows the door is a named pipe, not a file. `$COMPOSER_SOCKET` is taken as the pipe name as
/// given; a second copy with its own `$COMPOSER_CONFIG` gets its own pipe; otherwise one fixed name.
/// Must match [`ui-shell`'s door] exactly, or the client and the window would not meet.
#[cfg(windows)]
pub fn path() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    if let Some(s) = env("COMPOSER_SOCKET") {
        return PathBuf::from(s);
    }
    match env("COMPOSER_CONFIG") {
        Some(cfg) => PathBuf::from(format!(r"\\.\pipe\c4composer-ai-{:016x}", pipe_hash(&cfg.to_string_lossy()))),
        None => PathBuf::from(r"\\.\pipe\c4composer-ai"),
    }
}
/// A stable 64-bit hash (FNV-1a), so the same config always yields the same pipe name.
#[cfg(windows)]
fn pipe_hash(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The other end belongs to the user this program runs as.
#[cfg(unix)]
fn same_user(s: &UnixStream) -> bool {
    let me = UnixStream::pair().and_then(|(a, _b)| a.peer_cred()).map(|c| c.uid());
    matches!((me, s.peer_cred()), (Ok(me), Ok(them)) if me == them.uid())
}

/// The program that is open, if there is one.
#[cfg(unix)]
pub async fn connect(path: &Path) -> Option<Stream> {
    let s = UnixStream::connect(path).await.ok()?;
    same_user(&s).then_some(s)
}

/// The program that is open, if there is one. The pipe's own permissions keep it to this user; a busy
/// pipe (a window is there but every instance is in use) is waited on briefly, not treated as absent.
#[cfg(windows)]
pub async fn connect(path: &Path) -> Option<Stream> {
    const ERROR_PIPE_BUSY: i32 = 231;
    for _ in 0..20 {
        match ClientOptions::new().open(path.as_os_str()) {
            Ok(c) => return Some(c),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => tokio::time::sleep(Duration::from_millis(50)).await,
            Err(_) => return None,
        }
    }
    None
}

/// Split one connection into its read and write halves.
#[cfg(unix)]
fn split(s: Stream) -> (tokio::net::unix::OwnedReadHalf, tokio::net::unix::OwnedWriteHalf) {
    s.into_split()
}
#[cfg(windows)]
fn split(s: Stream) -> (tokio::io::ReadHalf<Stream>, tokio::io::WriteHalf<Stream>) {
    tokio::io::split(s)
}

/// Listen for AIs until `stop` changes. For the running program. Every caller gets the server's
/// tools, with its own name in [`Ctx::ai_clients`](c4_ctx::Ctx::ai_clients). On Windows the running
/// program is the Composer window, whose named-pipe door lives in `ui-shell`; `c4-mcp` only joins it.
#[cfg(unix)]
pub async fn serve(server: Arc<Server>, path: &Path, mut stop: watch::Receiver<bool>) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    if let Some(dir) = path.parent().filter(|d| !d.exists()) {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    if path.exists() {
        if UnixStream::connect(path).await.is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                "another Composer is open and answers the AI",
            ));
        }
        // Left behind by a program that was killed.
        std::fs::remove_file(path)?;
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    let mine = std::fs::metadata(path)?.ino();
    loop {
        let s = tokio::select! {
            r = listener.accept() => match r {
                Ok((s, _)) => s,
                Err(_) => { tokio::time::sleep(Duration::from_millis(200)).await; continue }
            },
            _ = stop.changed() => break,
        };
        if !same_user(&s) {
            log().push(Entry::new(
                Level::Warn,
                Source::Mcp,
                "refused",
                "another user tried to join",
            ));
            continue;
        }
        let (server, mut stop) = (server.clone(), stop.clone());
        tokio::spawn(async move {
            let (r, w) = s.into_split();
            tokio::select! {
                _ = stdio::serve(server, BufReader::new(r), w) => {}
                _ = stop.changed() => {}
            }
        });
    }
    // Only our own: a newer program may have put its socket there.
    if std::fs::metadata(path).is_ok_and(|m| m.ino() == mine) {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

type Pending = Arc<Mutex<HashMap<String, Value>>>;

struct Link {
    to: Box<dyn AsyncWrite + Send + Unpin>,
    reading: JoinHandle<()>,
    pending: Pending,
    /// It is the open program, not our own server.
    program: bool,
}

const HELLO_AGAIN: &str = "c4-mcp:hello-again";

/// Carries the lines of one MCP client. See the module text.
pub struct Pipe {
    /// The socket of the program. `None`: never join.
    pub path: Option<PathBuf>,
    /// Makes the server for when no program is open.
    pub own: Box<dyn Fn() -> Arc<Server> + Send>,
}

impl Pipe {
    /// Run until the input ends and everything asked is answered.
    pub async fn run<R, W>(self, reader: R, mut writer: W)
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (out, mut rx) = mpsc::unbounded_channel::<String>();
        let writing = tokio::spawn(async move {
            while let Some(l) = rx.recv().await {
                if writer.write_all(format!("{l}\n").as_bytes()).await.is_err() || writer.flush().await.is_err() {
                    break;
                }
            }
        });
        let mut own: Option<Arc<Server>> = None;
        let mut hello: Option<Value> = None;
        let mut link: Option<Link> = None;
        let mut old: Vec<JoinHandle<()>> = Vec::new();
        let mut lines = reader.lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if line.trim().is_empty() {
                continue;
            }
            let msg: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
            let first = msg["method"] == "initialize";
            if first {
                hello = Some(msg.clone());
            }
            let mut sent = false;
            for _ in 0..3 {
                if link.as_ref().is_some_and(|l| l.reading.is_finished()) {
                    link = None;
                }
                // The program was opened after we started on our own: move over.
                if link.as_ref().is_none_or(|l| !l.program) {
                    if let Some(s) = self.program().await {
                        let moved = link.take();
                        if let Some(l) = &moved {
                            // Do not cut a call in half: wait for what is running here.
                            for _ in 0..1200 {
                                if l.pending.lock().unwrap().is_empty() {
                                    break;
                                }
                                tokio::time::sleep(Duration::from_millis(100)).await;
                            }
                        }
                        if let (Some(_), Some(o)) = (&moved, &own) {
                            // One session per controller.
                            o.ctx().disconnect().await;
                        }
                        let (r, w) = split(s);
                        link = Some(start(BufReader::new(r), w, true, &out));
                        if moved.is_some() {
                            let _ = out.send(TOOLS_CHANGED.to_string());
                        }
                        if let Some(l) = moved {
                            old.push(l.reading);
                        }
                        self.hello_again(&mut link, hello.as_ref().filter(|_| !first)).await;
                    }
                }
                if link.is_none() {
                    let server = own.get_or_insert_with(|| (self.own)()).clone();
                    let (a, b) = tokio::io::duplex(1 << 20);
                    let (r, w) = tokio::io::split(b);
                    tokio::spawn(stdio::serve_owned(server, BufReader::new(r), w));
                    let (r, w) = tokio::io::split(a);
                    link = Some(start(BufReader::new(r), w, false, &out));
                    self.hello_again(&mut link, hello.as_ref().filter(|_| !first)).await;
                }
                let Some(l) = link.as_mut() else { continue };
                let ids = requests(&msg);
                l.pending
                    .lock()
                    .unwrap()
                    .extend(ids.iter().map(|i| (i.to_string(), i.clone())));
                if l.to.write_all(format!("{}\n", line.trim()).as_bytes()).await.is_ok() && l.to.flush().await.is_ok() {
                    sent = true;
                    break;
                }
                // It went away before it got this line: not lost, ask the next one.
                let mut p = l.pending.lock().unwrap();
                ids.iter().for_each(|i| {
                    p.remove(&i.to_string());
                });
                drop(p);
                link = None;
            }
            if !sent {
                for id in requests(&msg) {
                    let _ = out.send(gone(&id));
                }
            }
        }
        // No more questions; the last answers are still on their way.
        if let Some(mut l) = link {
            let _ = l.to.shutdown().await;
            drop(l.to);
            // A Windows named pipe does not signal EOF to the other end when only our write half is
            // shut: the reader below would then block until its timeout. So wait here until every
            // outstanding answer has arrived (the pending map empties as they do), up to the same
            // generous ceiling, and let the reader be stopped promptly afterwards.
            if cfg!(windows) {
                for _ in 0..1800 {
                    if l.pending.lock().unwrap().is_empty() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
            old.push(l.reading);
        }
        for r in old {
            // On Unix the half-close ends the reader on its own, so wait for it. On Windows it will
            // not end until the pipe is fully closed, so give it a brief grace, then drop it (which
            // closes our read half and tears the pipe down) instead of blocking for three minutes.
            #[cfg(windows)]
            {
                let h = r.abort_handle();
                if tokio::time::timeout(Duration::from_secs(2), r).await.is_err() {
                    h.abort();
                }
            }
            #[cfg(not(windows))]
            {
                let _ = tokio::time::timeout(Duration::from_secs(180), r).await;
            }
        }
        if let Some(o) = own {
            o.ctx().disconnect().await;
        }
        drop(out);
        let _ = writing.await;
    }

    async fn program(&self) -> Option<Stream> {
        connect(self.path.as_deref()?).await
    }

    /// The client said hello to the one before; the new one has to know it too.
    async fn hello_again(&self, link: &mut Option<Link>, hello: Option<&Value>) {
        if let (Some(l), Some(h)) = (link.as_mut(), hello) {
            let mut h = h.clone();
            h["id"] = json!(HELLO_AGAIN);
            let _ = l.to.write_all(format!("{h}\n").as_bytes()).await;
        }
    }
}

const TOOLS_CHANGED: &str = r#"{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}"#;

fn gone(id: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message":
        "Composer was closed before it answered. If this was a change it may have been made: read it back before you try again." } })
    .to_string()
}

/// The ids that want an answer.
fn requests(m: &Value) -> Vec<Value> {
    let one = |m: &Value| m.get("method").and(m.get("id")).filter(|i| !i.is_null()).cloned();
    match m {
        Value::Array(a) => a.iter().filter_map(one).collect(),
        m => one(m).into_iter().collect(),
    }
}

fn start<R, W>(r: R, w: W, program: bool, out: &mpsc::UnboundedSender<String>) -> Link
where
    R: AsyncBufRead + Unpin + Send + 'static,
    W: AsyncWrite + Send + Unpin + 'static,
{
    let pending: Pending = Arc::default();
    let (p, out) = (pending.clone(), out.clone());
    let reading = tokio::spawn(async move {
        let mut lines = r.lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let m: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
            if m["id"] == HELLO_AGAIN {
                continue;
            }
            for a in m.as_array().map(Vec::as_slice).unwrap_or(std::slice::from_ref(&m)) {
                p.lock().unwrap().remove(&a["id"].to_string());
            }
            if out.send(line).is_err() {
                return;
            }
        }
        let left: Vec<Value> = p.lock().unwrap().drain().map(|(_, id)| id).collect();
        for id in &left {
            let _ = out.send(gone(id));
        }
        if program {
            // The next request may be answered by our own server, which has more tools.
            let _ = out.send(TOOLS_CHANGED.to_string());
        }
    });
    Link {
        to: Box::new(w),
        reading,
        pending,
        program,
    }
}
