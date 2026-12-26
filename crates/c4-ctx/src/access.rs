//! What an AI may do, chosen by the person in the program: off, look only, or change things.
//! Look only is the default. Kept in `ai.json` in the data folder, so an MCP server that runs
//! without the program follows the same choice.

use crate::log::now_ms;
use crate::systems::write_private;
use crate::{AreaResult, Value};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

/// The switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AiAccess {
    /// Every tool is refused.
    Off,
    /// Reading only.
    #[default]
    Look,
    /// It can control devices and change the project.
    Change,
}

impl AiAccess {
    /// From its name: `off`, `look`, `change`.
    pub fn parse(s: &str) -> Option<AiAccess> {
        serde_json::from_value(Value::String(s.trim().to_ascii_lowercase())).ok()
    }
}

/// One AI that is or was connected.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AiClient {
    /// Its number in this run of the program.
    pub id: u64,
    /// The name it gives itself (`claude-code`).
    pub name: String,
    /// Since when, milliseconds since 1970.
    pub since_ms: u64,
    /// Still connected.
    pub connected: bool,
    /// How many tools it has called.
    pub calls: u64,
    /// The last thing it did, in short.
    pub last: String,
    /// When that was.
    pub last_ms: u64,
}

pub(crate) struct Ai {
    path: PathBuf,
    forced: Mutex<Option<AiAccess>>,
    clients: Mutex<Vec<AiClient>>,
}

impl Ai {
    pub(crate) fn new(dir: PathBuf) -> Ai {
        Ai {
            path: dir.join("ai.json"),
            forced: Mutex::new(None),
            clients: Mutex::default(),
        }
    }
    pub(crate) fn access(&self) -> AiAccess {
        if let Some(a) = *self.forced.lock().unwrap() {
            return a;
        }
        // Anything but a file that says otherwise: look only.
        self.kept().map(|k| k.0).unwrap_or_default()
    }
    /// The choice as it is kept, and whether a person made it (and not only the default was written down).
    fn kept(&self) -> Option<(AiAccess, bool)> {
        let v: Value = serde_json::from_slice(&std::fs::read(&self.path).ok()?).ok()?;
        Some((AiAccess::parse(v["access"].as_str()?)?, v["chosen"] == true))
    }
    /// A person chose it: it then also binds a server that was started with more.
    pub(crate) fn chosen(&self) -> bool {
        self.kept().is_some_and(|k| k.1)
    }
    pub(crate) fn set(&self, a: AiAccess, chosen: bool) -> AreaResult<()> {
        // The same again, only not chosen this time: a choice that was made stays one.
        if !chosen && self.kept().is_some_and(|k| k.0 == a) {
            return Ok(());
        }
        write_private(&self.path, &serde_json::to_vec(&crate::json!({ "access": a, "chosen": chosen }))?)
    }
    pub(crate) fn force(&self, a: AiAccess) {
        *self.forced.lock().unwrap() = Some(a);
    }
    pub(crate) fn joined(&self, name: &str) -> u64 {
        let mut c = self.clients.lock().unwrap();
        let id = c.last().map_or(1, |x| x.id + 1);
        c.push(AiClient {
            id,
            name: name.chars().take(60).collect(),
            since_ms: now_ms(),
            connected: true,
            calls: 0,
            last: String::new(),
            last_ms: 0,
        });
        if c.len() > 50 {
            // The oldest that is gone.
            if let Some(i) = c.iter().position(|x| !x.connected) {
                c.remove(i);
            }
        }
        id
    }
    pub(crate) fn did(&self, id: u64, what: &str) {
        if let Some(c) = self.clients.lock().unwrap().iter_mut().find(|c| c.id == id) {
            c.calls += 1;
            c.last = what.chars().take(200).collect();
            c.last_ms = now_ms();
        }
    }
    pub(crate) fn named(&self, id: u64, name: &str) {
        if let Some(c) = self.clients.lock().unwrap().iter_mut().find(|c| c.id == id) {
            c.name = name.chars().take(60).collect();
        }
    }
    pub(crate) fn left(&self, id: u64) {
        if let Some(c) = self.clients.lock().unwrap().iter_mut().find(|c| c.id == id) {
            c.connected = false;
        }
    }
    pub(crate) fn clients(&self) -> Vec<AiClient> {
        let mut v = self.clients.lock().unwrap().clone();
        v.reverse();
        v
    }
}
