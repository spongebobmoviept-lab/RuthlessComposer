//! What is known of a move, kept on this computer after every step: a crash in the middle can be continued or taken back.
use crate::look::Moves;
use crate::wires::{Alone, Wire};
use crate::zigbee::Mesh;
use c4_ctx::{AreaResult, Ctx};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Is { #[default] Waiting, Running, Done, /** Nothing to do here. */ Skipped, /** The person has to do it, the rest goes on. */ ByHand, /** The person has to do something before it goes on. */ Asks, Failed }
impl Is { pub fn over(self) -> bool { matches!(self, Is::Done | Is::Skipped | Is::ByHand) } }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Step { pub key: String, pub title: String, /** What it will do, in the plan. */ pub does: String, pub is: Is, #[serde(default)] pub said: String }
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Side { pub id: i64, pub name: String, pub model: String, pub kind: String, pub address: String, pub version: String, pub main: bool, #[serde(default)] pub uuid: String, #[serde(default)] pub timezone: String }
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Whole { #[default] Running, /** A step waits for the person. */ Asks, Stopped, Failed, Done, GoingBack, BackFailed, BackDone }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub id: String,
    pub project: String,
    pub old: Side, pub new: Side,
    /// The Director this program was connected to.
    pub host: String, pub port: u16,
    pub moves: Moves,
    pub is: Whole,
    pub steps: Vec<Step>,
    /// The steps of the way back, once it was begun.
    pub back: Vec<Step>,
    pub wires: Vec<Wire>, pub alone: Vec<Alone>,
    pub warnings: Vec<String>,
    pub mesh: Mesh, pub mesh_moved: bool,
    /// The backup everything can be put back from, and the same as one file.
    pub backup: String, pub file: String,
    /// The old controller had an account when it began.
    pub was_registered: bool,
    /// The project on the old one was touched / the project of the new one was.
    pub cleared: bool, pub filled: bool,
    /// Services that were switched, to switch them back: written down before each is sent.
    pub off_old: Vec<String>, pub on_new: Vec<String>,
    /// How the app connection of the new one was before it was switched for the start.
    pub broker_was: Option<bool>,
    /// How long to wait for a Director that starts, in minutes.
    pub wait: u64,
    pub began: String, pub ended: String,
    pub report: String,
}
impl Saved {
    pub fn step(&mut self, key: &str) -> Option<&mut Step> { self.steps.iter_mut().chain(self.back.iter_mut()).find(|s| s.key == key) }
    pub fn did(&self, key: &str) -> bool { self.steps.iter().any(|s| s.key == key && s.is.over()) }
    /// The old one has its project as it was.
    pub fn is_back(&mut self) { self.cleared = false; for w in &mut self.wires { if w.at != crate::wires::At::Left { w.at = crate::wires::At::Old } } }
    /// A new move may begin.
    pub fn over(&self) -> bool { matches!(self.is, Whole::Done | Whole::BackDone) }
    /// What state both controllers are in, said so that a person can act on it.
    pub fn stand(&self) -> (String, String) {
        let (o, n) = (&self.old.name, &self.new.name);
        if self.is == Whole::BackDone { return (if self.moves.project { format!("{o} has its project back and runs it.") } else { format!("{o} is as it was.") }, if self.filled { format!("{n} still holds a copy of the project, but its Director is off.") } else { format!("{n} is as it was.") }) }
        if !self.moves.project {
            let moved = self.wires.iter().filter(|w| w.at == crate::wires::At::New).count();
            let nowhere = self.wires.iter().filter(|w| w.at == crate::wires::At::Nowhere).count();
            let left = self.wires.iter().filter(|w| w.at == crate::wires::At::Old).count();
            let lost = if nowhere > 0 { format!(" {nowhere} is on neither of them now.") } else { String::new() };
            return (if left == 0 { format!("{o} has none of the connections any more. The project was not moved.") } else { format!("{o} still has {left} of the connections. The project was not moved.") }, format!("{n} has {moved} of the connections.{lost}"));
        }
        let old = if !self.cleared { format!("{o} has its whole project{}.", if self.off_old.is_empty() { " and runs it" } else { ", but its Director is off" }) }
            else if self.off_old.iter().any(|s| s == "director") { format!("{o} has no project any more, and its Director is off. The project is in the backup.") }
            else { format!("{o} has no project any more, or only a part of it. The project is in the backup.") };
        let new = if !self.filled { if self.on_new.is_empty() { format!("{n} was not changed.") } else if self.did("start_new") { format!("{n} runs its Director, but does not have the project yet.") } else { format!("{n} was being started. Its Director may run or not, and it does not have the project yet.") } }
            else if self.did("restore") { format!("{n} has the project and runs it.") }
            else { format!("{n} may have only a part of the project.") };
        (old, new)
    }
    /// The way out of here, in one sentence.
    pub fn way(&self) -> String {
        match self.is {
            Whole::Asks => self.steps.iter().chain(&self.back).find(|s| s.is == Is::Asks).map(|s| s.said.clone()).unwrap_or_default(),
            Whole::Failed | Whole::Stopped => format!("Press Continue to try this step again, or Go Back to make {} the one in use again.", self.old.name),
            Whole::BackFailed if self.moves.project => format!("Press Go Back to try again. By hand: turn {} off, connect to {} at {}, and put the backup \"{}\" back in Tools > Backup and Restore.", self.new.name, self.old.name, self.old.address, self.backup),
            Whole::BackFailed => "Press Go Back to try again. The report names every connection and where it was.".into(),
            _ => String::new(),
        }
    }
}

fn file(ctx: &Ctx) -> AreaResult<PathBuf> { Ok(ctx.data_dir(crate::KEY)?.join("current.json")) }
pub fn load(ctx: &Ctx) -> Option<Saved> { serde_json::from_slice(&std::fs::read(file(ctx).ok()?).ok()?).ok() }
pub fn save(ctx: &Ctx, s: &Saved) -> AreaResult<()> {
    let to = file(ctx)?;
    let part = to.with_extension("part");
    std::fs::write(&part, serde_json::to_vec_pretty(s)?)?;
    std::fs::rename(&part, &to)?;
    Ok(())
}
pub fn forget(ctx: &Ctx) -> AreaResult<()> { let f = file(ctx)?; if f.exists() { std::fs::rename(&f, f.with_extension("old"))? } Ok(()) }

/// Another program on this computer that is at it writes its mark every few seconds.
const FRESH: Duration = Duration::from_secs(20);
fn mark(ctx: &Ctx) -> AreaResult<PathBuf> { Ok(ctx.data_dir(crate::KEY)?.join("at-it")) }
pub fn at_it(ctx: &Ctx) { if let Ok(f) = mark(ctx) { let _ = std::fs::write(f, std::process::id().to_string()); } }
pub fn not_at_it(ctx: &Ctx) { if let Ok(f) = mark(ctx) { let _ = std::fs::remove_file(f); } }
pub fn somebody(ctx: &Ctx) -> bool {
    mark(ctx).ok().and_then(|f| std::fs::metadata(f).ok()).and_then(|m| m.modified().ok()).is_some_and(|t| SystemTime::now().duration_since(t).map_or(true, |d| d < FRESH))
}
