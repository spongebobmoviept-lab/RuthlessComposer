//! How far a guide is that somebody waits for, and whose request goes first.
//!
//! What a person opens goes before what the program looks up by itself (guides of other devices, saving a whole project):
//! [`first`] marks the work of a person, and [`crate::net`] lets it pass. While a guide is on its way, [`Way`] says what is
//! done right now and how much of it came.

use c4_ctx::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// A guide on its way.
#[derive(Debug)]
pub struct Way {
    stage: Mutex<String>,
    /// What came of this answer, and how much it is when the site says so.
    came: AtomicU64,
    of: AtomicU64,
    since: Instant,
}
impl Way {
    fn new() -> Way {
        Way { stage: Mutex::new("Waiting for its turn".into()), came: AtomicU64::new(0), of: AtomicU64::new(0), since: Instant::now() }
    }
    /// Another step begins: nothing of it came yet.
    pub fn at(&self, stage: impl Into<String>) {
        *self.stage.lock().unwrap() = stage.into();
        self.came.store(0, Relaxed);
        self.of.store(0, Relaxed);
    }
    pub fn came(&self, n: u64) {
        self.came.fetch_add(n, Relaxed);
    }
    pub fn long(&self, n: u64) {
        self.of.store(n, Relaxed);
    }
    fn told(&self) -> Value {
        let of = self.of.load(Relaxed);
        json!({ "opening": true, "stage": *self.stage.lock().unwrap(), "bytes": self.came.load(Relaxed), "total": if of > 0 { Some(of) } else { None }, "secs": self.since.elapsed().as_secs() })
    }
}

#[derive(Clone, Default)]
struct Who {
    first: bool,
    way: Option<Arc<Way>>,
}
tokio::task_local! {
    static WHO: Who;
}
/// Somebody waits for this work.
pub async fn first<T>(way: Option<Arc<Way>>, work: impl Future<Output = T>) -> T {
    WHO.scope(Who { first: true, way }, work).await
}
pub fn is_first() -> bool {
    WHO.try_with(|w| w.first).unwrap_or(false)
}
/// The guide this work is for.
pub fn way() -> Option<Arc<Way>> {
    WHO.try_with(|w| w.way.clone()).ok().flatten()
}
/// Another step of the guide this work is for, if it is for one.
pub fn at(stage: impl Into<String>) {
    if let Some(w) = way() {
        w.at(stage);
    }
}

type Name = (PathBuf, String);
fn ways() -> &'static Mutex<HashMap<Name, Vec<Arc<Way>>>> {
    static W: OnceLock<Mutex<HashMap<Name, Vec<Arc<Way>>>>> = OnceLock::new();
    W.get_or_init(Default::default)
}
/// A guide that is being opened, until this is dropped.
pub struct Opening {
    name: Name,
    pub way: Arc<Way>,
}
impl Opening {
    pub fn new(dir: PathBuf, id: &str) -> Opening {
        let o = Opening { name: (dir, id.to_string()), way: Arc::new(Way::new()) };
        ways().lock().unwrap().entry(o.name.clone()).or_default().push(o.way.clone());
        o
    }
}
impl Drop for Opening {
    fn drop(&mut self) {
        let mut all = ways().lock().unwrap();
        if let Some(l) = all.get_mut(&self.name) {
            l.retain(|w| !Arc::ptr_eq(w, &self.way));
            if l.is_empty() {
                all.remove(&self.name);
            }
        }
    }
}
/// How far this guide is. When two wait for the same one, it is the one that was asked first.
pub fn told(dir: PathBuf, id: &str) -> Value {
    ways().lock().unwrap().get(&(dir, id.to_string())).and_then(|l| l.first()).map_or_else(|| json!({ "opening": false }), |w| w.told())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_guide_says_how_far_it_is_until_it_is_here() {
        let dir = PathBuf::from("/nowhere/progress-test");
        let o = Opening::new(dir.clone(), "guide/a/b");
        first(Some(o.way.clone()), async {
            assert!(is_first());
            at("Fetching");
            way().unwrap().long(4000);
            way().unwrap().came(1000);
        })
        .await;
        assert!(!is_first(), "only the work of that person");
        let v = told(dir.clone(), "guide/a/b");
        assert_eq!((v["stage"].as_str(), v["bytes"].as_u64(), v["total"].as_u64()), (Some("Fetching"), Some(1000), Some(4000)));
        assert_eq!(told(dir.clone(), "guide/a/c")["opening"], false);
        drop(o);
        assert_eq!(told(dir, "guide/a/b")["opening"], false);
    }
}
