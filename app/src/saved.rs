//! What is remembered between runs: `~/.config/c4composer/ui.json`. Never a secret.
use area::Value;
use area::c4_ctx::c4_core::place;
use kit::theme::Theme;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved { pub theme: Theme, pub page: String, pub narrow: bool, pub panes: BTreeMap<String, f32>, pub settings: BTreeMap<String, Value>, #[serde(skip_serializing_if = "Option::is_none")] pub window: Option<crate::window::Stood> }

/// `COMPOSER_CONFIG` instead, for tests and for a second copy.
pub fn config_dir() -> PathBuf { std::env::var_os("COMPOSER_CONFIG").map(PathBuf::from).unwrap_or_else(|| place::config().join("c4composer")) }
pub fn log_dir() -> PathBuf { std::env::var_os("COMPOSER_CONFIG").map(PathBuf::from).unwrap_or_else(|| place::state().join("c4composer")) }

impl Saved {
    pub fn load(dir: &Path) -> Saved { std::fs::read(dir.join("ui.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    /// Written next to the old file first, so a crash never leaves half a file.
    pub fn write(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let part = dir.join("ui.json.part");
        std::fs::write(&part, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(part, dir.join("ui.json"))
    }
}
