//! # c4-ctx
//!
//! The one thing every area crate receives: [`Ctx`]. It owns the single shared session with
//! the Director (connect on first use, reconnect when it drops), a short cache for the
//! project item tree so many callers do not ask the controller for the same megabyte over
//! and over, a generic cache for anything else, and the event hub that feeds `/ws`.
//!
//! It also holds the small shared vocabulary of an area: [`AreaError`] / [`AreaResult`],
//! [`Args`] (typed access to the JSON body of a call) and [`OpInfo`] (one line of an area's
//! op list, shown by `GET /api/areas` and used by the MCP server).
//!
//! And what the whole program shares: [`Program`] runs an op the same way for a click and for an
//! AI (look-only systems, practice runs, the log, undo), [`log`] is the one log, [`History`] the
//! one undo list, [`Changes`] what is new since a marker, [`session`] the ops of the session
//! itself (connect, account, known systems, what an AI may do, project export and restore).
//!
//! ```no_run
//! use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};
//!
//! pub const KEY: &str = "example";
//! pub const OPS: &[OpInfo] = &[OpInfo::read("ping", "Answers without touching the Director")];
//!
//! pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
//!     let args = Args::new(args);
//!     match op {
//!         "ping" => Ok(json!({ "area": KEY, "pong": true })),
//!         "room" => {
//!             let id = args.i64("id")?;
//!             let items = ctx.items().await?;
//!             let room = items.by_id(id).ok_or_else(|| AreaError::not_found(format!("no item {id}")))?;
//!             Ok(json!({ "id": room.id, "name": room.name }))
//!         }
//!         _ => Err(AreaError::unknown_op(KEY, op)),
//!     }
//! }
//! ```

#![warn(missing_docs)]

mod access;
mod account;
mod args;
mod changes;
mod ctx;
mod error;
pub mod log;
mod program;
mod said;
mod seen;
pub mod session;
pub mod tested;
mod systems;
mod known;
mod moves;
mod undo;
mod way;
pub mod work;

pub use access::{AiAccess, AiClient};
pub use account::{Account, ENDED, OTHER};
pub use said::in_words;
pub use seen::Seen;
pub use args::Args;
pub use c4_core;
pub use c4_core::line::{carry, read_as, Reader, Urgency};
pub use changes::{Change, Changes};
pub use ctx::{ConnState, Ctx, CtxConfig, HubMessage, Items, Target};
pub use error::{AreaError, AreaResult};
pub use program::{CUT, title_of, BatchStep, OpFuture, OpSet, Program, Run, Who};
pub use serde_json::{json, Value};
pub use systems::{Route, System, Systems};
pub use moves::{Moves, Waiting};
pub use known::{Differs, Known};
pub use undo::{cannot, Call, End, History, Step, Writing};
pub use way::{noted, way, ways, Way};

/// One operation of an area, for the program and for the MCP tool list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct OpInfo {
    /// Its name inside the area.
    pub name: &'static str,
    /// One plain sentence: what it does.
    pub summary: &'static str,
    /// True when it changes something on the controller.
    pub write: bool,
    /// The JSON body it takes, written as a short TypeScript-like shape (`"{ id: number }"`),
    /// or empty when it takes nothing.
    pub args: &'static str,
    /// What is lost and cannot be made again, in plain words. Empty: nothing is.
    pub destroys: &'static str,
    /// Only a person may do it (typing a password, lifting a protection); an AI is refused.
    pub person: bool,
    /// It changes files on this computer, not the controller, so a practice run cannot stop it:
    /// a practice run then only says what it would do.
    pub local: bool,
    /// Arguments that work, as JSON. Empty: none given.
    pub example: &'static str,
    /// Asked again and again while something runs: the log only hears of it when it fails.
    pub quiet: bool,
}

impl OpInfo {
    const fn new(name: &'static str, summary: &'static str, write: bool) -> OpInfo {
        OpInfo {
            name,
            summary,
            write,
            args: "",
            destroys: "",
            person: false,
            local: false,
            example: "",
            quiet: false,
        }
    }

    /// An op that only reads.
    pub const fn read(name: &'static str, summary: &'static str) -> OpInfo {
        OpInfo::new(name, summary, false)
    }

    /// An op that changes something on the controller.
    pub const fn write(name: &'static str, summary: &'static str) -> OpInfo {
        OpInfo::new(name, summary, true)
    }

    /// Describe the JSON body.
    pub const fn args(mut self, args: &'static str) -> OpInfo {
        self.args = args;
        self
    }

    /// It removes or overwrites something: say what is lost (`"The room and every device in it"`).
    pub const fn destroys(mut self, what: &'static str) -> OpInfo {
        self.destroys = what;
        self
    }

    /// Only a person may do it, never an AI.
    pub const fn person(mut self) -> OpInfo {
        self.person = true;
        self
    }

    /// It changes files on this computer, not the controller.
    pub const fn local(mut self) -> OpInfo {
        self.local = true;
        self
    }

    /// How far something is, or what a form would do that is still being filled in: a screen asks it again and again,
    /// which is no news for the log.
    pub const fn quiet(mut self) -> OpInfo {
        self.quiet = true;
        self
    }

    /// Arguments that work, as JSON.
    pub const fn example(mut self, json: &'static str) -> OpInfo {
        self.example = json;
        self
    }

    /// It works on files of this computer. Ops whose owner did not say so are known by name: a
    /// practice run must never carry these out.
    pub fn is_local(&self) -> bool {
        const NAMES: [&str; 6] =
            ["save_from_controller", "download", "import", "copy_out", "library_backup", "backup_delete"];
        self.local || self.name.starts_with("workshop_") || NAMES.contains(&self.name)
    }

    /// `read`, `write` or `destroys`. An op whose owner did not say what is lost is judged by its
    /// name.
    pub fn effect(&self) -> &'static str {
        const WORDS: [&str; 7] = ["remove", "delete", "clear", "restore", "reset", "replace", "execute"];
        if !self.write {
            "read"
        } else if !self.destroys.is_empty() || WORDS.iter().any(|w| self.name.contains(w)) {
            "destroys"
        } else {
            "write"
        }
    }
}

/// What an address type of a network address means, in the numbers of Composer's own client library.
pub fn address_type_name(address_type: i64) -> &'static str {
    match address_type {
        1 => "UUID",
        2 => "IP",
        3 => "Zigbee",
        4 => "Host name",
        5 => "IP, SSL",
        6 => "Host name, SSL",
        7 => "Local",
        8 => "Z-Wave",
        _ => "Other",
    }
}

/// The plain name of a project item type number (`8` is `"room"`).
pub fn item_type_name(item_type: i64) -> &'static str {
    use c4_core::item_type as t;
    match item_type {
        t::PROJECT => "project",
        t::SITE => "site",
        t::BUILDING => "building",
        t::FLOOR => "floor",
        t::DRIVER => "device",
        t::PROXY => "proxy",
        t::ROOM => "room",
        t::AGENT => "agent",
        _ => "other",
    }
}
