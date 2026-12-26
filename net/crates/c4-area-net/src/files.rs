//! The files of a device, over an open SSH terminal. A file on its way says how far it is and can
//! be stopped. One that takes longer than an op may run goes on, and its end comes as an event.
use crate::engine::Engine;
use crate::export::free;
use c4_ctx::{AreaError, AreaResult, Value, json};
use russh_sftp::client::SftpSession;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::Notify;

/// The program gives an op two minutes. Who asks gets an answer before that.
const PATIENCE: Duration = Duration::from_secs(90);

/// One file on its way.
struct Way {
    id: i64,
    terminal: i64,
    name: String,
    /** To the device. */
    put: bool,
    size: AtomicU64,
    done: AtomicU64,
    stop: Notify,
}
impl Way {
    fn about(&self) -> Value {
        json!({ "id": self.id, "terminal": self.terminal, "name": self.name, "put": self.put, "size": self.size.load(Relaxed), "done": self.done.load(Relaxed) })
    }
}
/// The last number, the files on their way, and what came of those whose end nobody waited for.
#[derive(Default)]
pub struct Ways(Mutex<(i64, BTreeMap<i64, Arc<Way>>, VecDeque<Value>)>);
impl Ways {
    /// For a screen that did not hear the events for a while.
    pub fn list(&self) -> (Vec<Value>, Vec<Value>) {
        let all = self.0.lock().unwrap();
        (all.1.values().map(|w| w.about()).collect(), all.2.iter().cloned().collect())
    }
    pub fn stop(&self, id: i64) -> bool {
        self.0.lock().unwrap().1.get(&id).is_some_and(|w| {
            w.stop.notify_one();
            true
        })
    }
}

fn failed(what: &str, x: impl std::fmt::Display) -> AreaError {
    AreaError::new(502, "files", format!("{what}: {x}"))
}
async fn session(e: &Engine, terminal: i64) -> AreaResult<SftpSession> {
    let h = e.terminals.ssh(terminal)?;
    let none = || AreaError::unsupported("This device does not share files over SSH.");
    let no = |x: russh::Error| AreaError::unsupported(format!("This device does not share files over SSH: {x}"));
    let c = h.channel_open_session().await.map_err(no)?;
    c.request_subsystem(true, "sftp").await.map_err(no)?;
    tokio::time::timeout(Duration::from_secs(8), SftpSession::new(c.into_stream())).await.map_err(|_| none())?.map_err(|_| none())
}

pub async fn list(e: &Engine, terminal: i64, path: &str) -> AreaResult<Value> {
    let s = session(e, terminal).await?;
    let path = s.canonicalize(if path.is_empty() { "." } else { path }).await.map_err(|x| failed(path, x))?;
    let mut all: Vec<Value> = vec![];
    for f in s.read_dir(path.clone()).await.map_err(|x| failed(&path.to_string(), x))? {
        let m = f.metadata();
        all.push(json!({ "name": f.file_name().to_string(), "folder": f.file_type().is_dir(), "size": m.size, "changed": m.mtime.map(|t| t as i64 * 1000) }));
    }
    all.sort_by_key(|f| (f["folder"] != true, f["name"].as_str().unwrap_or("").to_lowercase()));
    Ok(json!({ "path": path.to_string(), "files": all }))
}

/// Piece by piece, so that it can be counted and stopped. False: it was stopped.
async fn copy(w: &Way, from: &mut (impl AsyncRead + Unpin), to: &mut (impl AsyncWrite + Unpin)) -> std::io::Result<bool> {
    let mut piece = vec![0; 1 << 16];
    let mut stop = std::pin::pin!(w.stop.notified());
    loop {
        let one = async {
            let n = from.read(&mut piece).await?;
            to.write_all(&piece[..n]).await?;
            std::io::Result::Ok(n)
        };
        let n = tokio::select! { n = one => n?, _ = &mut stop => return Ok(false) };
        if n == 0 {
            to.flush().await?;
            return Ok(true);
        }
        w.done.fetch_add(n as u64, Relaxed);
    }
}

/// Lets `work` run beside this op, tells the screens how far it is, and waits for the end.
async fn on_its_way<F>(e: &Arc<Engine>, terminal: i64, name: String, path: String, put: bool, work: impl FnOnce(Arc<Way>) -> F) -> AreaResult<Value>
where
    F: Future<Output = AreaResult<Value>> + Send + 'static,
{
    let w = {
        let mut all = e.ways.0.lock().unwrap();
        all.0 += 1;
        let w = Arc::new(Way { id: all.0, terminal, name, put, size: AtomicU64::new(0), done: AtomicU64::new(0), stop: Notify::new() });
        all.1.insert(w.id, w.clone());
        w
    };
    let id = w.id;
    let (end, ended) = tokio::sync::oneshot::channel();
    let (me, work) = (e.clone(), work(w.clone()));
    tokio::spawn(async move {
        let mut work = std::pin::pin!(work);
        let mut tick = tokio::time::interval(Duration::from_millis(300));
        let r = loop {
            tokio::select! { r = &mut work => break r, _ = tick.tick() => me.ctx.emit("net", "file", w.about()) }
        };
        let mut v = w.about();
        v["ended"] = json!(true);
        (v["path"], v["error"]) = match &r { Ok(v) => (v["path"].clone(), Value::Null), Err(x) => (Value::Null, json!(x.message)) };
        // Nobody waits any more: then this event is the only answer.
        v["late"] = json!(end.send(r).is_err());
        {
            // Before the event, so that no list shows it as still on its way after that.
            let mut all = me.ways.0.lock().unwrap();
            all.1.remove(&w.id);
            if v["late"] == true {
                all.2.push_back(v.clone());
                if all.2.len() > 20 {
                    all.2.pop_front();
                }
            }
        }
        me.ctx.emit("net", "file", v);
    });
    match tokio::time::timeout(PATIENCE, ended).await {
        Ok(r) => r.map_err(|_| AreaError::internal("The file did not arrive."))?,
        Err(_) => Ok(json!({ "id": id, "path": path, "running": true })),
    }
}

pub async fn get(e: &Arc<Engine>, terminal: i64, from: &str, to: &str) -> AreaResult<Value> {
    // A device chooses its file names itself; only the last part is used, in the folder the person chose.
    let name = from.rsplit(['/', '\\']).next().filter(|n| !n.is_empty() && *n != ".." && *n != ".").unwrap_or("file").to_string();
    let to = PathBuf::from(to);
    let to = if to.is_dir() { free(to.join(&name)) } else { to };
    if to.exists() {
        return Err(AreaError::conflict(format!("{} is there already.", to.display())));
    }
    let s = session(e, terminal).await?;
    let from = from.to_string();
    let mut f = s.open(from.clone()).await.map_err(|x| failed(&from, x))?;
    let size = f.metadata().await.ok().and_then(|m| m.size).unwrap_or(0);
    // Under its own name only when all of it is here.
    let part = free(PathBuf::from(format!("{}.part", to.display())));
    let path = to.display().to_string();
    on_its_way(e, terminal, name, path.clone(), false, move |w| async move {
        w.size.store(size, Relaxed);
        let r = async {
            let mut out = tokio::fs::File::create_new(&part).await?;
            let all = copy(&w, &mut f, &mut out).await?;
            if all {
                tokio::fs::rename(&part, &to).await?;
            }
            std::io::Result::Ok(all)
        }
        .await;
        if !matches!(r, Ok(true)) {
            let _ = tokio::fs::remove_file(&part).await;
        }
        drop(s);
        match r {
            Ok(true) => Ok(json!({ "id": w.id, "path": path, "bytes": w.done.load(Relaxed) })),
            Ok(false) => Err(AreaError::new(409, "stopped", "Stopped. Nothing of it was kept.")),
            Err(x) => Err(failed(&format!("{from} stopped in the middle"), x)),
        }
    })
    .await
}

pub async fn put(e: &Arc<Engine>, terminal: i64, from: &str, to: &str, replace: bool) -> AreaResult<Value> {
    let missing = |x: std::io::Error| AreaError::not_found(format!("{from} could not be read: {x}"));
    let mut f = tokio::fs::File::open(from).await.map_err(missing)?;
    let about = f.metadata().await.map_err(missing)?;
    if about.is_dir() {
        return Err(AreaError::bad_request("This is a folder. Send its files one by one, or pack them into one file."));
    }
    let name = Path::new(from).file_name().unwrap_or_default().to_string_lossy().into_owned();
    let to = if to.is_empty() || to.ends_with('/') { format!("{to}{name}") } else { to.to_string() };
    let s = session(e, terminal).await?;
    let there = s.try_exists(to.clone()).await.map_err(|x| failed(&to, x))?;
    if there && !replace {
        return Err(AreaError::new(409, "exists", format!("{to} is on the device already.")).with_detail(json!({ "confirm": "replace" })));
    }
    let mut out = s.create(to.clone()).await.map_err(|x| failed(&to, x))?;
    on_its_way(e, terminal, name, to.clone(), true, move |w| async move {
        w.size.store(about.len(), Relaxed);
        let r = copy(&w, &mut f, &mut out).await;
        let closed = out.shutdown().await;
        if matches!((&r, &closed), (Ok(true), Ok(()))) {
            return Ok(json!({ "id": w.id, "path": to, "bytes": w.done.load(Relaxed) }));
        }
        // Half a file helps nobody. The one it replaces is gone, and that must be said.
        let clean = !there && matches!(tokio::time::timeout(Duration::from_secs(5), s.remove_file(to.clone())).await, Ok(Ok(())));
        let left = if clean { "Nothing of it is on the device." } else { "Only a part of it may be on the device now: send it again." };
        match r.and_then(|all| closed.map(|()| all)) {
            Err(x) => Err(AreaError::new(502, "files", format!("{to} stopped in the middle: {x}. {left}"))),
            Ok(_) => Err(AreaError::new(409, "stopped", format!("Stopped. {left}"))),
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way() -> Way {
        Way { id: 1, terminal: 1, name: "firmware.bin".into(), put: true, size: AtomicU64::new(0), done: AtomicU64::new(0), stop: Notify::new() }
    }

    #[tokio::test]
    async fn counts_and_stops() {
        let w = way();
        let mut out = vec![];
        assert!(copy(&w, &mut &vec![7u8; 200_000][..], &mut out).await.unwrap());
        assert_eq!((out.len(), w.done.load(Relaxed)), (200_000, 200_000));
        // One that never ends.
        let w = Arc::new(way());
        let me = w.clone();
        let t = tokio::spawn(async move { copy(&me, &mut tokio::io::repeat(1), &mut tokio::io::sink()).await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        w.stop.notify_one();
        assert!(!tokio::time::timeout(Duration::from_secs(5), t).await.unwrap().unwrap().unwrap());
        assert!(w.done.load(Relaxed) > 0);
    }
}
