//! The engine in another process, for testing only. A window beside a sealed test controller sits in a closed network
//! itself, so there is nothing to scan. It asks this one, which runs in the real network (`app/tools/live.sh`). A
//! program that was not started by `sealed.sh` never looks for it.
//!
//! One connection for each question: a line `{op, args}` there, a line `{ok}` or `{error}` back. The question
//! `{op: "events"}` stays open and brings what the engine tells by itself.
use c4_ctx::{AreaError, AreaResult, Ctx, CtxConfig, Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

/// `composer --net-outside <name of the closed network>`
pub const FLAG: &str = "--net-outside";

fn socket(name: &str) -> PathBuf { dirs::runtime_dir().unwrap_or_else(std::env::temp_dir).join("c4composer").join(format!("net-{name}.sock")) }

/// What the other engine says. `None`: there is none, so this one answers.
pub(crate) async fn ask(op: &str, args: &Value, ctx: &Ctx) -> Option<AreaResult> {
    let at = socket(&std::env::var("C4_SEALED").ok()?);
    let s = UnixStream::connect(&at).await.ok()?;
    hear(at, ctx);
    let gone = |e: String| Err(AreaError::new(502, "network", format!("The engine of the network tools has stopped. ({e})")));
    Some(match line(s, &json!({ "op": op, "args": args })).await {
        Ok(v) if v.get("ok").is_some() => Ok(v["ok"].clone()),
        Ok(v) => { let e = &v["error"]; let mut x = AreaError::new(e["status"].as_u64().unwrap_or(500) as u16, e["code"].as_str().unwrap_or("internal"), e["message"].as_str().unwrap_or("It gave no reason.")); x.detail = e.get("detail").cloned(); Err(x) }
        Err(e) => gone(e.to_string()),
    })
}
async fn line(mut s: UnixStream, ask: &Value) -> std::io::Result<Value> {
    s.write_all(format!("{ask}\n").as_bytes()).await?;
    let mut text = String::new();
    BufReader::new(s).read_line(&mut text).await?;
    serde_json::from_str(&text).map_err(std::io::Error::other)
}
/// Its events become ours.
fn hear(at: PathBuf, ctx: &Ctx) {
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(true, SeqCst) { return }
    let ctx = ctx.clone();
    tokio::spawn(async move {
        while let Ok(mut s) = UnixStream::connect(&at).await {
            if s.write_all(b"{\"op\":\"events\"}\n").await.is_ok() {
                let mut all = BufReader::new(s).lines();
                while let Ok(Some(l)) = all.next_line().await {
                    if let Ok(v) = serde_json::from_str::<Value>(&l) && let Some(n) = v["name"].as_str() { ctx.emit(crate::KEY, n, v["data"].clone()) }
                }
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        ON.store(false, SeqCst);
    });
}

/// The other side. Ends when a new program lies in the place of this one and nothing is under way, so that whoever
/// started it can start the new one.
pub fn serve(name: &str) -> std::io::Result<()> {
    let ctx = Ctx::new(CtxConfig { target: None, auto_connect: false, ..CtxConfig::from_env() });
    tokio::runtime::Builder::new_multi_thread().thread_stack_size(16 << 20).enable_all().build()?.block_on(listen(ctx, &socket(name)))
}
async fn listen(ctx: Ctx, at: &Path) -> std::io::Result<()> {
    if let Some(d) = at.parent() { std::fs::create_dir_all(d)? }
    let _ = std::fs::remove_file(at);
    let door = UnixListener::bind(at)?;
    #[cfg(unix)]
    std::fs::set_permissions(at, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    let me = std::env::current_exe()?;
    let age = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mine = age(&me);
    let mut tick = tokio::time::interval(Duration::from_secs(3));
    loop {
        tokio::select! {
            r = door.accept() => { let (s, _) = r?; tokio::spawn(one(s, ctx.clone())); }
            _ = tick.tick() => if age(&me) != mine && !busy(&ctx).await { return Ok(()) }
        }
    }
}
/// Questions that are being answered. Looking for more networks takes 15 seconds, a speed test 20.
static OPEN: AtomicUsize = AtomicUsize::new(0);
struct Answering;
impl Answering { fn new() -> Answering { OPEN.fetch_add(1, SeqCst); Answering } }
impl Drop for Answering { fn drop(&mut self) { OPEN.fetch_sub(1, SeqCst); } }
async fn busy(ctx: &Ctx) -> bool {
    if OPEN.load(SeqCst) > 0 { return true }
    let read = async |op: &str| crate::local(op, json!({}), ctx).await.unwrap_or_default();
    let some = |v: &Value| v.as_object().into_iter().flat_map(|o| o.values()).any(|v| v.as_array().is_some_and(|a| !a.is_empty()));
    let list = read("devices").await;
    list["status"]["running"] == true || list["check"]["running"] == true || read("way").await["running"] == true || some(&read("terms").await) || some(&read("watches").await)
}
async fn one(s: UnixStream, ctx: Ctx) {
    let (from, mut to) = s.into_split();
    let mut text = String::new();
    if BufReader::new(from).read_line(&mut text).await.is_err() { return }
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    let op = v["op"].as_str().unwrap_or("");
    if op == "events" {
        let mut hub = ctx.hub();
        loop {
            use tokio::sync::broadcast::error::RecvError;
            match hub.recv().await {
                Ok(m) => if let Some(n) = m.name.strip_prefix("net.") && to.write_all(format!("{}\n", json!({ "name": n, "data": m.data })).as_bytes()).await.is_err() { return },
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    }
    let _until_sent = Answering::new();
    let r = match crate::local(op, v["args"].clone(), &ctx).await { Ok(v) => json!({ "ok": v }), Err(e) => json!({ "error": e }) };
    let _ = to.write_all(format!("{r}\n").as_bytes()).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn questions_and_events_go_through() {
        let dir = std::env::temp_dir().join(format!("net-outside-{}", std::process::id()));
        let at = dir.join("x.sock");
        let there = Ctx::new(CtxConfig { target: None, auto_connect: false, data_dir: dir.join("data"), ..CtxConfig::from_env() });
        let (t, a) = (there.clone(), at.clone());
        tokio::spawn(async move { listen(t, &a).await });
        while !at.exists() { tokio::time::sleep(Duration::from_millis(5)).await }
        let v = line(UnixStream::connect(&at).await.unwrap(), &json!({ "op": "subnet", "args": { "text": "192.0.2.0/24" } })).await.unwrap();
        assert_eq!(v["ok"]["mask"], "255.255.255.0", "{v}");
        let v = line(UnixStream::connect(&at).await.unwrap(), &json!({ "op": "nonsense" })).await.unwrap();
        assert_eq!(v["error"]["status"], 404, "{v}");
        let here = Ctx::new(CtxConfig { target: None, auto_connect: false, ..CtxConfig::from_env() });
        let mut hub = here.hub();
        hear(at.clone(), &here);
        tokio::time::sleep(Duration::from_millis(100)).await;
        there.emit("net", "ping", json!({ "ms": 3 }));
        let m = tokio::time::timeout(Duration::from_secs(5), hub.recv()).await.unwrap().unwrap();
        assert_eq!((m.name.as_str(), &m.data["ms"]), ("net.ping", &json!(3)));
        assert!(!busy(&there).await);
        let one = Answering::new();
        assert!(busy(&there).await, "it does not make room for a new program in the middle of an answer");
        drop(one);
        assert!(!busy(&there).await);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
