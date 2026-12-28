//! # c4-mcp
//!
//! A Model Context Protocol server over `c4-core`, so any AI can read, control and program a
//! Control4 system with tool calls. It is the native successor of `engine/mcp_server.py`:
//! every tool of the Python server is here under the same name, plus the area ops of the
//! native program (`c4_call`).
//!
//! The ways in share one [`Server`]:
//!
//! - **the open program** ([`join`]): it listens on a private socket, and `c4-mcp` carries the lines
//!   there, so the AI works in the same session with the same log and undo.
//! - **stdio** (`c4-mcp` when no program is open): one JSON-RPC message per line, logs on stderr.
//! - **streamable HTTP** (`c4-mcp --http <port>`, or [`http::router`] mounted in another
//!   axum program): `POST /mcp`.
//!
//! ## Safety
//!
//! Every tool has a class (see [`Class`]):
//!
//! - `read` and `local` tools change nothing on the controller;
//! - `control` tools make a device act (a light turns on) but do not change the project;
//! - `write` tools change the project. They are refused unless the call carries
//!   `confirm_write: true`; the refusal says in plain words what would happen. After the
//!   write the server reads the change back and says whether the Director really did it,
//!   because a Director reply of `result="1"` is not proof.
//!
//! What an AI may do at all is the person's choice: off, look only (the default) or change things
//! ([`c4_ctx::AiAccess`]). `dry_run: true` on a write goes as far as the first change and stops there.
//! Ops run through `c4_call` need `confirm: true` when they remove or overwrite.
//!
//! `--read-only` hides and refuses every `control` and `write` tool.
//!
//! ```no_run
//! # async fn demo() {
//! use c4_mcp::{Options, Server};
//! let server = Server::new(c4_ctx::Ctx::from_env(), Options::from_env());
//! let reply = server
//!     .handle(&serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
//!     .await;
//! # let _ = reply; }
//! ```

#![warn(missing_docs)]

mod areas;
pub mod cli;
pub mod http;
// The private door of the open program: a unix socket on Unix, a named pipe on Windows. `c4-mcp`
// joins it as a client everywhere; only the standalone listener ([`join::serve`]) is unix-only, since
// on Windows the Composer window is the listener (its door lives in `ui-shell`).
pub mod join;
pub mod model;
mod protocol;
pub mod schema;
pub mod sddp;
pub mod stdio;
pub mod tools;
pub mod workshop;

use c4_ctx::c4_core::guard::{Practice, PRACTICE};
use c4_ctx::log::{self, log, redact, redact_json, Entry, Level, Source};
use c4_ctx::{json, AiAccess, AreaError, AreaResult, Args, Ctx, Program, Run, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::Instrument;

pub use protocol::{everyday_tools, LATEST_PROTOCOL, SUPPORTED_PROTOCOLS};

/// Name the server gives in `initialize`.
pub const SERVER_NAME: &str = "c4-mcp";

/// What a tool does to the outside world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    /// Reads the controller. Changes nothing.
    Read,
    /// Works on this computer or listens on the local network. Never changes the controller.
    Local,
    /// Makes a device act now (a command, Identify). The project is not changed.
    Control,
    /// Changes the project or the controller's settings. Needs `confirm_write: true`.
    Write,
}

impl Class {
    /// The word used in descriptions and in `c4_tools`.
    pub fn word(self) -> &'static str {
        match self {
            Class::Read => "read",
            Class::Local => "local",
            Class::Control => "control",
            Class::Write => "write",
        }
    }
}

/// What a tool hands back: JSON (sent pretty-printed) or text (sent as is).
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// A JSON value.
    Json(Value),
    /// Plain text: raw XML from the Director, or a readable listing.
    Text(String),
}

impl From<Value> for Out {
    fn from(v: Value) -> Out {
        Out::Json(v)
    }
}

impl From<String> for Out {
    fn from(s: String) -> Out {
        Out::Text(s)
    }
}

/// Result of a tool.
pub type ToolResult = AreaResult<Out>;
/// The future a tool handler returns.
pub type ToolFuture<'a> = Pin<Box<dyn Future<Output = ToolResult> + Send + 'a>>;
/// A tool handler.
pub type Handler = for<'a> fn(&'a Server, &'a Args) -> ToolFuture<'a>;

/// One MCP tool.
pub struct Tool {
    /// Name used in `tools/call`.
    pub name: &'static str,
    /// Short human title.
    pub title: &'static str,
    /// Group for `c4_tools` and the README table.
    pub group: &'static str,
    /// What it does to the outside world.
    pub class: Class,
    /// True when it removes or overwrites something, or makes real hardware act.
    pub destructive: bool,
    /// True when calling it twice with the same arguments ends in the same state.
    pub idempotent: bool,
    /// True when it has never been run to a confirmed result on a controller.
    pub untested_live: bool,
    /// What it does, for the AI.
    pub description: &'static str,
    /// Its parameters.
    pub params: Vec<schema::P>,
    /// The code.
    pub handler: Handler,
    /// For a write: says in plain words what the call would do, without doing it. Used for
    /// the answer to a call that came without `confirm_write`.
    pub preview: Option<Handler>,
}

impl Tool {
    /// The `inputSchema` of the tool. Write tools get `confirm_write` added.
    pub fn input_schema(&self, confirm_writes: bool) -> Value {
        let mut params = self.params.clone();
        if self.class == Class::Write && confirm_writes {
            params.push(schema::bool_(
                "confirm_write",
                "Must be true for the change to be made. Without it the tool only says what it would do.",
            ));
        }
        if matches!(self.class, Class::Write | Class::Control) {
            params.push(schema::bool_("dry_run", "Change nothing: say what would be sent."));
        }
        schema::object(&params)
    }

    /// The full description sent to the client: the class tag, the text, the safety notes.
    pub fn full_description(&self, confirm_writes: bool) -> String {
        let mut d = String::new();
        match self.class {
            Class::Read | Class::Local => {}
            Class::Control => d.push_str("CONTROLS A REAL DEVICE. "),
            Class::Write => d.push_str("CHANGES THE LIVE PROJECT. "),
        }
        d.push_str(self.description);
        if self.untested_live {
            d.push_str(" UNTESTED LIVE: read back afterwards and do not trust the reply alone.");
        }
        if self.class == Class::Write && confirm_writes {
            d.push_str(" Needs confirm_write: true.");
        }
        d
    }
}

/// How the server behaves.
#[derive(Debug, Clone)]
pub struct Options {
    /// Hide and refuse every tool that controls a device or changes the project.
    pub read_only: bool,
    /// Refuse a write tool unless the call carries `confirm_write: true`. Default true.
    pub confirm_writes: bool,
    /// What the AI may do, fixed. `None`: whatever the person chose in the program, look only until
    /// they choose.
    pub access: Option<AiAccess>,
    /// Put every tool in the list, not only the everyday ones.
    pub all_tools: bool,
    /// Longest text one tool call may return. Longer results are cut with a note.
    pub max_chars: usize,
    /// Longest time for one tool call.
    pub call_timeout: Duration,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            read_only: false,
            confirm_writes: true,
            access: None,
            all_tools: false,
            max_chars: 120_000,
            call_timeout: Duration::from_secs(120),
        }
    }
}

impl Options {
    /// Read `C4_MCP_READ_ONLY` (1/true), `C4_MCP_CONFIRM` (off/0/false to switch the
    /// confirmation off), `C4_MCP_MAX_CHARS` and `C4_MCP_TIMEOUT_SECS`.
    pub fn from_env() -> Options {
        let get = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_ascii_lowercase());
        let yes = |v: &str| matches!(v, "1" | "true" | "yes" | "on");
        let no = |v: &str| matches!(v, "0" | "false" | "no" | "off");
        let mut o = Options::default();
        if let Some(v) = get("C4_MCP_READ_ONLY") {
            o.read_only = yes(&v);
        }
        if let Some(v) = get("C4_MCP_CONFIRM") {
            o.confirm_writes = !no(&v);
        }
        if let Some(n) = get("C4_MCP_MAX_CHARS").and_then(|v| v.parse::<usize>().ok()) {
            o.max_chars = n.max(2_000);
        }
        if let Some(n) = get("C4_MCP_TIMEOUT_SECS").and_then(|v| v.parse::<u64>().ok()) {
            o.call_timeout = Duration::from_secs(n.max(1));
        }
        o
    }
}

/// The MCP server: one shared program ([`Program`]: session, ops, log, undo) and the tool table.
#[derive(Clone)]
pub struct Server {
    program: Program,
    opts: Options,
    tools: Arc<Vec<Tool>>,
    joined: bool,
    /// The number of this caller in [`Ctx::ai_clients`]; 0 before it says hello.
    client: Arc<AtomicU64>,
    /// The call being served, for the log.
    cause: u64,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("tools", &self.tools.len())
            .field("opts", &self.opts)
            .finish()
    }
}

/// What a client gets for a tool call.
type Text = Result<String, AreaError>;

impl Server {
    /// A server over this context, with the areas of this build.
    pub fn new(ctx: Ctx, opts: Options) -> Arc<Server> {
        Server::with_extra_tools(ctx, opts, Vec::new())
    }

    /// A server with tools of the embedding program added after the built-in ones. A tool
    /// whose name is already taken is left out.
    pub fn with_extra_tools(ctx: Ctx, opts: Options, extra: Vec<Tool>) -> Arc<Server> {
        Server::build(Program::new(ctx, areas::enabled()), opts, extra, false)
    }

    /// The server inside a running program: its session, its ops, its log, its undo. An AI that is
    /// not allowed to change things cannot switch the person's session either.
    pub fn for_program(program: Program, opts: Options) -> Arc<Server> {
        Server::build(program, opts, Vec::new(), true)
    }

    fn build(program: Program, opts: Options, extra: Vec<Tool>, joined: bool) -> Arc<Server> {
        let mut tools = tools::all();
        for t in extra {
            if !tools.iter().any(|have| have.name == t.name) {
                tools.push(t);
            }
        }
        Arc::new(Server {
            program,
            opts,
            tools: Arc::new(tools),
            joined,
            client: Arc::default(),
            cause: 0,
        })
    }

    /// The same server for one more caller.
    pub(crate) fn for_client(&self) -> Server {
        Server {
            client: Arc::default(),
            ..self.clone()
        }
    }
    pub(crate) fn said_hello(&self, name: &str) {
        let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
        match self.client.load(Ordering::Relaxed) {
            0 => self.client.store(self.ctx().ai_joined(&name), Ordering::Relaxed),
            id => self.ctx().ai_named(id, &name),
        }
        log().push(Entry::new(Level::Info, Source::Mcp, "joined", &name));
    }
    pub(crate) fn client_left(&self) {
        let id = self.client.load(Ordering::Relaxed);
        if id != 0 {
            self.ctx().ai_left(id);
            log().push(Entry::new(Level::Info, Source::Mcp, "left", &format!("AI number {id}")));
        }
    }

    /// The shared session.
    pub fn ctx(&self) -> &Ctx {
        self.program.ctx()
    }

    /// The session and its ops.
    pub fn program(&self) -> &Program {
        &self.program
    }

    /// The settings.
    pub fn options(&self) -> &Options {
        &self.opts
    }

    /// It runs inside the program a person has open.
    pub fn is_joined(&self) -> bool {
        self.joined
    }

    /// What the AI may do now. Asked for every call, so the person's switch works at once.
    pub fn access(&self) -> AiAccess {
        let chosen = self.ctx().ai_access();
        // Off is the person's own stop. A start option of the AI's settings (--allow-changes) gives more than
        // "look", never more than the person allows at all.
        if chosen == AiAccess::Off {
            return AiAccess::Off;
        }
        // So does "Look only" when a person picked it, and it is not just what the program starts with.
        if chosen == AiAccess::Look && self.ctx().ai_access_chosen() {
            return AiAccess::Look;
        }
        match self.opts.access.unwrap_or(chosen) {
            AiAccess::Change if self.opts.read_only => AiAccess::Look,
            a => a,
        }
    }

    pub(crate) fn may_switch_system(&self) -> AreaResult<()> {
        if self.joined && self.access() != AiAccess::Change {
            return Err(look_only("Switching or closing the session the person has open"));
        }
        Ok(())
    }

    /// How an op runs for this caller.
    pub(crate) fn op_run(&self) -> Run {
        let mut r = Run::ai(self.cause);
        r.timeout = self.opts.call_timeout;
        r
    }

    /// Every tool this build has, hidden ones included.
    pub fn all_tools(&self) -> &[Tool] {
        &self.tools
    }

    /// True when the tool can be used with the current settings.
    pub fn is_offered(&self, tool: &Tool) -> bool {
        match self.access() {
            AiAccess::Off => false,
            AiAccess::Look => !matches!(tool.class, Class::Control | Class::Write),
            AiAccess::Change => true,
        }
    }

    /// The tools that can be used with the current settings.
    pub fn offered_tools(&self) -> impl Iterator<Item = &Tool> {
        self.tools.iter().filter(|t| self.is_offered(t))
    }

    /// The tools in `tools/list`: the everyday ones, or all of them.
    pub fn listed_tools(&self) -> impl Iterator<Item = &Tool> {
        self.offered_tools().filter(|t| self.opts.all_tools || tools::EVERYDAY.contains(&t.name))
    }

    /// One tool by name.
    pub fn tool(&self, name: &str) -> Option<&Tool> {
        self.tools.iter().find(|t| t.name == name)
    }

    /// Run one tool the way `tools/call` does: what the AI may do, confirmation, practice, timeout,
    /// the log, and a result without secrets, cut to the size limit. `Err` is what the client sees
    /// as a tool error.
    pub async fn call_tool(&self, name: &str, arguments: Value) -> Text {
        let started = Instant::now();
        let mut me = self.clone();
        me.cause = log::next_cause();
        let shown = self.shown(name, &arguments);
        let done = me.call_inner(name, arguments).await;
        let failed = done.as_ref().err();
        // c4_call, c4_batch and c4_undo are logged by the ops they run; the log tools would only
        // log themselves.
        let own = matches!(name, "c4_call" | "c4_batch" | "c4_undo") || name.starts_with("log_");
        if !own || failed.is_some() {
            let mut e = Entry::new(
                if failed.is_some() { Level::Warn } else { Level::Info },
                Source::Mcp,
                name,
                &failed.map_or_else(|| shown.clone(), |e| format!("{} [{}] {shown}", e.message, e.code)),
            );
            (e.cause, e.took) = (me.cause, Some(started.elapsed().as_millis() as u32));
            log().push(e);
        }
        let id = self.client.load(Ordering::Relaxed);
        if id != 0 {
            self.ctx().ai_did(id, &format!("{name} {shown}{}", if failed.is_some() { " (failed)" } else { "" }));
        }
        done
    }

    /// The arguments of a tool as the log and the list of what an AI did may have them. An op that is quiet (names, streets,
    /// phones, the number on a label) says nothing but its name here, and so does one that does not exist: it may be a quiet
    /// one that was spelled wrong.
    fn shown(&self, name: &str, arguments: &Value) -> String {
        let one = |v: &Value| {
            let word = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("");
            if self.program.find(word("area"), word("op")).is_ok_and(|(_, info)| !info.quiet) {
                return v.clone();
            }
            let left: serde_json::Map<String, Value> = v.as_object().into_iter().flatten().filter(|(k, x)| matches!(k.as_str(), "area" | "op") && x.is_string() || x.is_boolean()).map(|(k, x)| (k.clone(), x.clone())).collect();
            Value::Object(left)
        };
        let v = match name {
            "c4_call" => one(arguments),
            "c4_batch" => {
                let mut v = arguments.clone();
                match v.get_mut("steps").and_then(Value::as_array_mut) {
                    Some(steps) => steps.iter_mut().for_each(|s| *s = one(s)),
                    None => v = json!({}),
                }
                v
            }
            _ => arguments.clone(),
        };
        redact_json(&v).to_string()
    }

    async fn call_inner(&self, name: &str, arguments: Value) -> Text {
        let tool = self
            .tool(name)
            .ok_or_else(|| AreaError::not_found(format!("There is no tool '{name}'.")))?;
        if self.access() == AiAccess::Off {
            return Err(AreaError::new(
                403,
                "ai_off",
                "AI access is switched off. The person can switch it on in the program.",
            ));
        }
        if !(arguments.is_object() || arguments.is_null()) {
            return Err(AreaError::bad_request("Tool arguments must be a JSON object."));
        }
        let args = Args::new(arguments);
        let changes = matches!(tool.class, Class::Write | Class::Control);
        if changes && args.bool_or("dry_run", false)? {
            return self.rehearse(tool, &args).await;
        }
        if !self.is_offered(tool) {
            return Err(look_only(&format!(
                "'{name}' {}, and that",
                if tool.class == Class::Control { "controls a device" } else { "changes the project" }
            )));
        }
        if changes && self.ctx().is_read_only() {
            return Err(self.ctx().look_only_why());
        }
        let yes = args.bool_or("confirm_write", false)? || args.bool_or("confirm", false)?;
        if tool.class == Class::Write && self.opts.confirm_writes && !yes {
            // Say what the call would do, when the tool can tell. A preview only reads.
            let what = self.preview(tool, &args).await?;
            return Err(AreaError::new(
                409,
                "needs_confirmation",
                format!(
                    "Nothing was changed. {what} If that is what the user wants, call it again with the same arguments plus confirm_write: true."
                ),
            ));
        }
        let span = tracing::info_span!(target: "c4::op", "op", cause = self.cause, area = "mcp", op = tool.name);
        let history = self.ctx().undo().clone();
        let project = history.project();
        let was = tools::back::before(self, tool.name, &args).await;
        let writing = (tool.class == Class::Write && !tools::back::by_an_op(tool.name)).then(|| history.writing());
        let work = (tool.handler)(self, &args).instrument(span);
        let done = tokio::time::timeout(self.opts.call_timeout, work).await;
        drop(writing);
        if changes {
            // Whatever came of it, what this server keeps of the project may be stale now.
            self.ctx().wrote("");
        }
        let mut out = match done {
            // The core gives up on a reply after its own time. For a write that says nothing
            // about whether the controller made the change.
            Ok(Err(mut e)) if e.code == "timeout" && changes => {
                e.message = format!(
                    "{}. The controller was too slow to answer, so the change MAY still have been made: read the project back before trying '{name}' again.",
                    e.message.trim_end_matches('.')
                );
                return Err(e);
            }
            Ok(r) => r?,
            Err(_) => {
                return Err(AreaError::new(
                    504,
                    "timeout",
                    format!(
                        "'{name}' did not finish in {} s and was stopped. If it was a write, read the project back before trying again.",
                        self.opts.call_timeout.as_secs()
                    ),
                ))
            }
        };
        if changes {
            self.ctx().changes().op("mcp", name, args.raw(), "ai");
            if tool.class == Class::Write {
                tools::back::after(self, tool.name, tool.title, &args, was, &mut out, project).await;
            }
        }
        Ok(self.text(out))
    }

    async fn preview(&self, tool: &Tool, args: &Args) -> AreaResult<String> {
        let what = format!("'{}' changes the live project ({}).", tool.name, tool.title);
        let Some(preview) = tool.preview else { return Ok(what) };
        match tokio::time::timeout(Duration::from_secs(30), preview(self, args)).await {
            Ok(Ok(Out::Text(t))) => Ok(t),
            Ok(Ok(Out::Json(v))) => Ok(v.to_string()),
            // A wrong argument or a thing that does not exist is the better answer.
            Ok(Err(e)) if matches!(e.code.as_str(), "bad_request" | "not_found") => Err(e),
            _ => Ok(what),
        }
    }

    /// The tool itself, on a session that stops at the first change.
    async fn rehearse(&self, tool: &Tool, args: &Args) -> Text {
        let held = Arc::new(Practice::default());
        let mut me = self.clone();
        me.program = self.program.on(self.ctx().practice(held.clone()));
        let span = tracing::info_span!(target: "c4::op", "practice", cause = self.cause, area = "mcp", op = tool.name);
        let work = PRACTICE.scope(held.clone(), (tool.handler)(&me, args)).instrument(span);
        let done = tokio::time::timeout(self.opts.call_timeout, work)
            .await
            .map_err(|_| AreaError::new(504, "timeout", "The practice run took too long. Nothing was changed."))?;
        let stopped = held.stopped();
        let mut out = json!({ "practice": true, "changed": false });
        match (stopped.first(), done) {
            (Some(first), _) => {
                out["first_change"] = json!(first);
                out["note"] = json!("Checked against the controller up to its first change, which was not sent. More steps may follow it.");
            }
            // Refused before any change: that is what would happen for real too.
            (None, Err(e)) => return Err(e),
            (None, Ok(_)) => out["note"] = json!("It ended without a change to send."),
        }
        Ok(self.text(Out::Json(out)))
    }

    fn text(&self, out: Out) -> String {
        let text = match out {
            Out::Text(t) => redact(&t),
            Out::Json(v) => {
                let v = redact_json(&v);
                let pretty = serde_json::to_string_pretty(&v).unwrap_or_default();
                if pretty.len() > 4_000 {
                    v.to_string()
                } else {
                    pretty
                }
            }
        };
        clip(text, self.opts.max_chars)
    }
}

/// The answer to an AI that may only look.
pub(crate) fn look_only(what: &str) -> AreaError {
    AreaError::new(
        403,
        "read_only",
        format!("{what} is not allowed: the AI may look only. The person can allow changes in the program. dry_run: true works."),
    )
}

/// Cut a result that is too long for a client, on a character boundary, and say so.
fn clip(mut text: String, max: usize) -> String {
    if text.len() <= max {
        return text;
    }
    let total = text.len();
    let mut cut = max;
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    text.push_str(&format!(
        "\n\n[CUT: this is the first {cut} of {total} characters. Ask for less: fields (only these keys), filter and limit of c4_call, or the tool's own filters (a device id, a name, a type, limit/offset). Or raise C4_MCP_MAX_CHARS.]"
    ));
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_keeps_short_text_and_marks_long_text() {
        assert_eq!(clip("abc".into(), 10), "abc");
        let long = "é".repeat(100);
        let cut = clip(long, 11);
        assert!(cut.starts_with("ééééé\n\n[CUT"), "{cut}");
        assert!(cut.contains("of 200 characters"));
    }

    /// An area with the name of the one that asks a person, and what its ops answer.
    fn asking() -> (tempfile::TempDir, Arc<Server>) {
        use c4_ctx::{OpInfo, OpSet};
        const OPS: &[OpInfo] = &[
            OpInfo::read("status", "x"),
            OpInfo::read("check", "x").args("{ device?: string }"),
            OpInfo::write("customer_new", "x").args("{ first: string }").quiet(),
            OpInfo::write("answer", "x").args("{ ask: string, yes: boolean }").person(),
        ];
        let set = OpSet {
            key: "ovrc",
            ops: OPS,
            dispatch: |op, _, _| {
                Box::pin(async move {
                    match op.as_str() {
                        "status" => Ok(json!({ "questions": [{ "ask": "WORD1", "says": "Really?" }] })),
                        "check" => Ok(json!({ "can": true, "yes": "WORD2", "registered": { "is": "yes" } })),
                        _ => Err(AreaError::new(409, "needs_yes", "A person has to say yes.").with_detail(json!({ "ask": "WORD3", "says": "Really?" }))),
                    }
                })
            },
        };
        let dir = tempfile::tempdir().unwrap();
        let ctx = Ctx::new(c4_ctx::CtxConfig { data_dir: dir.path().to_path_buf(), ..Default::default() });
        let server = Server::for_program(Program::new(ctx, vec![set]), Options { access: Some(AiAccess::Change), ..Options::default() });
        server.ctx().choose_ai_access(AiAccess::Change).unwrap();
        (dir, server)
    }

    #[tokio::test]
    async fn an_ai_never_gets_the_word_of_a_question() {
        let (_dir, s) = asking();
        let call = |op: &str| json!({ "area": "ovrc", "op": op, "args": { "first": "A" }, "confirm": true });
        let mut all = String::new();
        for op in ["status", "check"] {
            all += &s.call_tool("c4_call", call(op)).await.unwrap();
        }
        assert!(all.contains("Really?") && all.contains("\"can\": true") && all.contains("\"is\": \"yes\""), "the rest is there: {all}");
        let e = s.call_tool("c4_call", call("customer_new")).await.unwrap_err();
        assert_eq!((e.code.as_str(), &e.detail.as_ref().unwrap()["says"]), ("needs_yes", &json!("Really?")));
        all += &format!("{e:?}");
        let steps: Vec<Value> = ["status", "check", "customer_new"].iter().map(|op| json!({ "area": "ovrc", "op": op, "args": { "first": "A" } })).collect();
        all += &format!("{:?}", s.call_tool("c4_batch", json!({ "steps": steps, "confirm": true })).await);
        assert!(all.matches("Really?").count() >= 3 && !all.contains("WORD"), "{all}");
    }

    #[tokio::test]
    async fn the_arguments_of_a_quiet_op_stay_out_of_the_log() {
        let (_dir, s) = asking();
        let seeded = json!({ "first": "SEEDED-NAME", "address1": "SEEDED-STREET" });
        for op in ["customer_new", "custmer_new"] {
            let a = json!({ "area": "ovrc", "op": op, "args": seeded, "filter": "SEEDED-WORD", "confirm": true });
            assert!(!s.shown("c4_call", &a).contains("SEEDED") && s.shown("c4_call", &a).contains(op));
            let b = json!({ "steps": [{ "area": "ovrc", "op": op, "args": seeded }, { "area": "ovrc", "op": "check", "args": { "device": "seen" } }], "confirm": true });
            assert!(!s.shown("c4_batch", &b).contains("SEEDED") && s.shown("c4_batch", &b).contains("seen"));
            for (tool, a) in [("c4_call", a), ("c4_batch", b)] {
                let _ = s.call_tool(tool, a).await;
            }
        }
        let text: String = log().find(&log::Filter::default(), 1000).iter().map(Entry::line).collect::<Vec<_>>().join("\n");
        assert!(text.contains("customer_new") && !text.contains("SEEDED"), "{text}");
    }

    #[tokio::test]
    async fn off_is_the_persons_stop_whatever_the_server_was_started_with() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Ctx::new(c4_ctx::CtxConfig {
            data_dir: dir.path().to_path_buf(),
            ..Default::default()
        });
        // Started with --allow-changes.
        let server = Server::new(
            ctx.clone(),
            Options {
                access: Some(AiAccess::Change),
                ..Options::default()
            },
        );
        assert_eq!(server.access(), AiAccess::Change, "nothing chosen yet: the start option decides");
        ctx.set_ai_access(AiAccess::Look).unwrap();
        assert_eq!(server.access(), AiAccess::Change, "the start option gives more than the look a program starts with");
        ctx.choose_ai_access(AiAccess::Look).unwrap();
        assert_eq!(server.access(), AiAccess::Look, "a person picked look only: that binds");
        ctx.set_ai_access(AiAccess::Look).unwrap();
        assert_eq!(server.access(), AiAccess::Look, "the program starts again: still picked");
        ctx.set_ai_access(AiAccess::Off).unwrap();
        assert_eq!(server.access(), AiAccess::Off, "never more than the person allows at all");
        assert!(server.listed_tools().next().is_none());
        let e = server.call_tool("c4_status", json!({})).await.unwrap_err();
        assert_eq!(e.code, "ai_off");
    }
}
