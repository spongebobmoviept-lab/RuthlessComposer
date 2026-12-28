//! Files and folders as they were when a list was made of them, to see later whether that list is still right.
use std::path::{Path, PathBuf};
use std::time::SystemTime;

fn changed(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}
/// A folder changes its time when a file comes or goes, a file when somebody writes another version over it.
#[derive(Debug, Clone, Default)]
pub struct Seen(Vec<(PathBuf, Option<SystemTime>)>);

impl Seen {
    /// Also for a folder that is not there yet: it may come. Say it before the folder is read, so that nothing is missed.
    pub fn note(&mut self, p: impl Into<PathBuf>) {
        let p = p.into();
        let at = changed(&p);
        self.0.push((p, at));
    }
    /// Nothing came, went or was written over since. It looks at every one of them: not for a thread that draws.
    pub fn same(&self) -> bool {
        self.0.iter().all(|(p, at)| changed(p) == *at)
    }
}
