//! "Save all guides of this project", or every guide there is: for a job without internet. It runs on its own, tells how far
//! it is, and can be stopped; what is here by then stays.

use crate::desk::{now, Desk, Shelf};
use crate::list::Device;
use c4_ctx::{json, AreaError, AreaResult, Value};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Default, Serialize)]
pub struct Job {
    /// `project` or `all`.
    pub what: String,
    /// `idle`, `running`, `done`, `stopped`.
    pub state: String,
    /// What it is doing, in plain words.
    pub stage: String,
    pub done: usize,
    pub total: usize,
    /// Fetched in this run, and here before it.
    pub saved: usize,
    pub had: usize,
    pub bytes: u64,
    pub failed: Vec<Value>,
    pub finished: Option<i64>,
    #[serde(skip)]
    stop: bool,
}

fn jobs() -> &'static Mutex<HashMap<PathBuf, Job>> {
    static J: OnceLock<Mutex<HashMap<PathBuf, Job>>> = OnceLock::new();
    J.get_or_init(Default::default)
}
pub fn status(d: &Desk) -> Job {
    jobs().lock().unwrap().get(&d.store.dir).cloned().unwrap_or_else(|| Job { state: "idle".into(), ..Default::default() })
}
/// Change what is told, and tell it. False: somebody pressed Stop.
fn tell(d: &Desk, f: impl FnOnce(&mut Job)) -> bool {
    let j = {
        let mut all = jobs().lock().unwrap();
        let j = all.entry(d.store.dir.clone()).or_default();
        f(j);
        j.clone()
    };
    d.ctx.emit(crate::KEY, "save", serde_json::to_value(&j).unwrap_or(Value::Null));
    !j.stop
}

/// A kind of device in the open project, however many there are of it.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Model {
    pub device: Device,
    /// Every item with this driver, and where it is.
    pub items: Vec<Value>,
}

/// The kinds of devices of the open project, by name.
pub async fn models(d: &Desk) -> AreaResult<Vec<Model>> {
    let tree = Box::pin(c4_area_system::dispatch("tree", json!({}), &d.ctx)).await?;
    let mut out: BTreeMap<(String, String), Model> = BTreeMap::new();
    fn walk(n: &Value, room: &str, out: &mut BTreeMap<(String, String), Model>) {
        let text = |k: &str| n[k].as_str().unwrap_or_default().trim().to_string();
        let mut room = room.to_string();
        if n["kind"] == "room" {
            room = text("name");
        }
        if n["kind"] == "device" && !text("file").is_empty() {
            let file = file_of(n);
            let m = out.entry((text("driverName").to_lowercase(), file.to_lowercase())).or_insert_with(|| Model { device: Device { maker: text("manufacturer"), model: text("model"), name: text("driverName"), file }, items: Vec::new() });
            // The other faces of a device stand under it; it is still one.
            if !m.items.iter().any(|i| i["device"] == n["deviceId"]) {
                m.items.push(json!({ "id": n["id"], "device": n["deviceId"], "name": n["name"], "room": room, "icon": n["icon"] }));
            }
        }
        for c in n["children"].as_array().into_iter().flatten() {
            walk(c, &room, out);
        }
    }
    let top = if tree["tree"].is_null() { &tree } else { &tree["tree"] };
    match top.as_array() {
        Some(a) => a.iter().for_each(|n| walk(n, "", &mut out)),
        None => walk(top, "", &mut out),
    }
    Ok(out.into_values().collect())
}
pub fn file_of(n: &Value) -> String {
    n["file"].as_str().unwrap_or_default().trim().to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Project,
    /// The whole list of the maker, without declarations and brochures.
    All,
}

/// Start it. A second start while it runs only tells how far it is.
pub fn start(d: &Desk, what: What) -> AreaResult {
    {
        let mut all = jobs().lock().unwrap();
        let j = all.entry(d.store.dir.clone()).or_default();
        if j.state == "running" {
            return Ok(serde_json::to_value(&*j)?);
        }
        *j = Job { what: if what == What::All { "all" } else { "project" }.into(), state: "running".into(), stage: if what == What::All { "Reading the maker's list" } else { "Looking which devices the project has" }.into(), ..Default::default() };
    }
    d.try_again();
    let me = d.clone();
    tokio::spawn(async move {
        let r = run(&me, what).await;
        tell(&me, |j| {
            j.finished = Some(now());
            match r {
                Ok(()) if j.stop => (j.state, j.stage) = ("stopped".into(), "Stopped. What was saved stays.".into()),
                Ok(()) => (j.state, j.stage) = ("done".into(), if j.failed.is_empty() { if what == What::All { "Every guide of the maker's list is on this computer" } else { "Every guide of this project is on this computer" }.into() } else { "Done, but some guides could not be saved".into() }),
                Err(e) => (j.state, j.stage) = ("failed".into(), e.message),
            }
        });
        me.ctx.emit(crate::KEY, "changed", json!({}));
    });
    Ok(serde_json::to_value(status(d))?)
}
pub fn stop(d: &Desk) -> AreaResult {
    let running = {
        let mut all = jobs().lock().unwrap();
        let j = all.entry(d.store.dir.clone()).or_default();
        j.stop = j.state == "running";
        j.stop
    };
    if !running {
        return Err(AreaError::conflict("Nothing is being saved right now."));
    }
    tell(d, |j| j.stage = "Stopping after this one".into());
    Ok(serde_json::to_value(status(d))?)
}

/// Guides to fetch: their id, title, and "newer" for one that is here in an older state.
type Todo = Vec<(String, String, String)>;

async fn run(d: &Desk, what: What) -> AreaResult<()> {
    let todo = match what {
        What::Project => of_project(d).await?,
        What::All => Some(of_list(d).await?),
    };
    match todo {
        Some(t) => fetch(d, t).await,
        None => Ok(()),
    }
}

async fn of_list(d: &Desk) -> AreaResult<Todo> {
    let x = d.index().await?;
    let kept = d.store.kept();
    let newer = |e: &crate::list::Entry| kept.saved.get(&e.id).is_some_and(|s| !s.revision.is_empty() && !e.revision.is_empty() && s.revision != e.revision);
    let mut seen = std::collections::HashSet::new();
    Ok(x.all().into_iter().map(|a| a.1).filter(|e| e.readable() && e.order() < crate::list::MORE && seen.insert(e.id.clone())).map(|e| (e.id.clone(), e.title.clone(), if newer(e) { "newer".into() } else { String::new() })).collect())
}

/// `None`: somebody pressed Stop.
async fn of_project(d: &Desk) -> AreaResult<Option<Todo>> {
    let models = models(d).await?;
    let mut todo: Todo = Vec::new();
    for (n, m) in models.iter().enumerate() {
        if !tell(d, |j| (j.stage, j.done, j.total) = (format!("Looking for guides: {}", m.device.name), n, models.len())) {
            return Ok(None);
        }
        let s: Shelf = Box::pin(d.shelf(m.device.clone(), crate::desk::Look::All)).await;
        for g in s.guides.into_iter().filter(|g| g.here && !g.sign_in) {
            if !todo.iter().any(|(id, ..)| *id == g.id) {
                // A short address says nothing about its guide; its own name is known afterwards.
                todo.push((g.id, g.title, if g.newer { "newer".into() } else { String::new() }));
            }
        }
    }
    Ok(Some(todo))
}

async fn fetch(d: &Desk, todo: Todo) -> AreaResult<()> {
    let total = todo.len();
    for (n, (id, title, newer)) in todo.into_iter().enumerate() {
        if !tell(d, |j| (j.stage, j.done, j.total) = (title.clone(), n, total)) {
            return Ok(());
        }
        let had = d.store.kept();
        let had = had.saved.get(had.real(&id)).filter(|s| d.store.there(s)).cloned();
        let r = async {
            let (real, s) = d.open(&id, !newer.is_empty()).await?;
            let mut left = usize::MAX;
            // Pictures in small portions, so that Stop is heard.
            while s.format == "html" && left > 0 && !status(d).stop {
                let now_left = d.pictures(&real, 4).await?;
                if now_left >= left {
                    break;
                }
                left = now_left;
            }
            Ok::<_, AreaError>(s)
        }
        .await;
        tell(d, |j| match r {
            Ok(s) => {
                j.done = n + 1;
                if had.is_some() && newer.is_empty() {
                    j.had += 1;
                } else {
                    j.saved += 1;
                    j.bytes += s.bytes;
                }
            }
            Err(e) => {
                j.done = n + 1;
                j.failed.push(json!({ "id": id, "title": title, "why": e.message, "code": e.code }));
            }
        });
        // Without internet every next one would fail the same way.
        if status(d).failed.iter().rev().take(3).filter(|f| f["code"] == "offline").count() == 3 {
            return Err(AreaError::new(502, "offline", "The internet is gone. What was saved so far stays; start again later for the rest."));
        }
    }
    Ok(())
}
