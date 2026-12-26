//! Holds the optional dependency kit of the workspace so every crate in
//! `[workspace.dependencies]` has a pinned version in `Cargo.lock`.
//!
//! An area owner who needs, say, `regex` adds `regex.workspace = true` to the area's own
//! `Cargo.toml`; the version is already locked, so no new resolution happens and two
//! owners building at the same time do not fight over the lock file.
//!
//! Nothing depends on this crate and it has no code.

use anyhow as _;
use async_trait as _;
use base64 as _;
use chrono as _;
use dirs as _;
use flate2 as _;
use futures_util as _;
use hex as _;
use indexmap as _;
use once_cell as _;
use parking_lot as _;
use quick_xml as _;
use regex as _;
use roxmltree as _;
use sha2 as _;
use tempfile as _;
use thiserror as _;
use tokio_stream as _;
use tokio_util as _;
use uuid as _;
use walkdir as _;
use zip as _;
