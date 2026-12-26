//! Where things are kept, and files only their owner can read.
use area::c4_ctx::c4_core::place;
use std::io::Write;
use std::path::{Path, PathBuf};

fn or_test(d: PathBuf) -> PathBuf { std::env::var_os("COMPOSER_CONFIG").map(PathBuf::from).unwrap_or(d) }
/// The same folders the frame uses; `COMPOSER_CONFIG` puts all of them in one place.
pub fn config_dir() -> PathBuf { or_test(place::config().join("c4composer")) }
pub fn state_dir() -> PathBuf { or_test(place::state().join("c4composer")) }
/// Installed versions. The launcher looks in the same place (`package/launcher`).
pub fn app_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("COMPOSER_CONFIG") { return PathBuf::from(d).join("app") }
    place::data().join("c4composer").join("app")
}

/// Owner-only, written beside the old file first: a crash never leaves half a file.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() { std::fs::create_dir_all(d)? }
    let part = path.with_extension(format!("part{}", std::process::id()));
    let _ = std::fs::remove_file(&part);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    { use std::os::unix::fs::OpenOptionsExt; o.mode(0o600); }
    let mut f = o.open(&part)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&part, path)
}
