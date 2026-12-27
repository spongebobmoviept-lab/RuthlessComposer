//! The AI programs that can work inside Composer, and how each is started with nothing but our tools.
//!
//! Claude Code was worked with here. Codex and Gemini CLI are started the way their makers write it down (codex
//! `docs/config-reference` and `exec_events.rs`, gemini-cli `docs/reference/configuration.md` and `output/types.ts`, read on
//! 2026-12-25) and were not tried with an account yet: [`Ai::tried`].

use c4_ctx::c4_core::place::home;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::process::Command;

/// One AI program of this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ai {
    /// Claude Code, of Anthropic.
    Claude,
    /// Codex, of OpenAI.
    Codex,
    /// Gemini CLI, of Google.
    Gemini,
}
/// All of them, the one that was tried first.
pub const ALL: [Ai; 3] = [Ai::Claude, Ai::Codex, Ai::Gemini];

/// The tools for one run.
pub(crate) struct Tooled {
    pub name: String,
    pub command: PathBuf,
    pub args: Vec<String>,
    /// Empty: every tool of that server.
    pub tools: Vec<String>,
}
/// What an AI is started with.
pub(crate) struct Start<'a> {
    /// Where it works: the files of the person and nothing else.
    pub work: &'a Path,
    /// Where what we write for it lies. It does not see this folder.
    pub own: &'a Path,
    pub system: &'a str,
    pub tooled: Option<Tooled>,
    /// The files in `work`.
    pub seen: &'a [String],
}

/// What the other half of this program needs to find the same folders.
const ENV: [&str; 12] = ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_RUNTIME_DIR", "HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "SystemRoot", "C4D_DATA_DIR", "COMPOSER_CONFIG", "COMPOSER_SOCKET"];

fn folders() -> Vec<PathBuf> {
    let mut at: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    // A program that was started with a mouse click often has no useful PATH.
    let h = home();
    at.extend([".local/bin", ".claude/local", "AppData/Roaming/npm", ".npm-global/bin", ".bun/bin"].map(|d| h.join(d)));
    at.extend(std::fs::read_dir(h.join(".nvm/versions/node")).into_iter().flatten().flatten().map(|d| d.path().join("bin")));
    at.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    at
}
/// `'text'`, or `"text"` when it has such a mark in it.
fn toml(s: &str) -> String {
    if s.contains(['\'', '\n']) { json!(s).to_string() } else { format!("'{s}'") }
}

impl Ai {
    /// From its short name.
    pub fn parse(s: &str) -> Option<Ai> {
        ALL.into_iter().find(|a| a.key().eq_ignore_ascii_case(s.trim()))
    }
    /// Its short name, also the name of its program.
    pub fn key(self) -> &'static str {
        match self { Ai::Claude => "claude", Ai::Codex => "codex", Ai::Gemini => "gemini" }
    }
    /// The name people know it by.
    pub fn name(self) -> &'static str {
        match self { Ai::Claude => "Claude Code", Ai::Codex => "Codex", Ai::Gemini => "Gemini CLI" }
    }
    /// Where its maker says how to install it.
    pub fn page(self) -> &'static str {
        match self { Ai::Claude => "https://claude.com/claude-code", Ai::Codex => "https://developers.openai.com/codex", Ai::Gemini => "https://github.com/google-gemini/gemini-cli" }
    }
    /// It has worked inside this program with a real account.
    pub fn tried(self) -> bool {
        self == Ai::Claude
    }
    /// The files it opens itself. Of all others the words go along.
    pub fn sees(self) -> &'static [&'static str] {
        match self { Ai::Codex => &["png", "jpg", "jpeg", "webp", "gif"], _ => &["pdf", "png", "jpg", "jpeg", "webp", "gif"] }
    }
    /// The program, where it is usually installed. `COMPOSER_CLAUDE`, `COMPOSER_CODEX` and `COMPOSER_GEMINI` name another place.
    pub fn program(self) -> Option<PathBuf> {
        if let Some(p) = std::env::var_os(format!("COMPOSER_{}", self.key().to_uppercase())) {
            return Some(PathBuf::from(p)).filter(|p| p.is_file());
        }
        let names = if cfg!(windows) { vec![format!("{}.exe", self.key()), format!("{}.cmd", self.key())] } else { vec![self.key().to_string()] };
        folders().iter().flat_map(|d| names.iter().map(|n| d.join(n))).find(|p| p.is_file())
    }

    /// The program with what every start of it needs.
    fn command(self, program: &Path) -> Command {
        let mut c = Command::new(program);
        // Two of them need node, which lies beside them.
        let path = program.parent().map(Path::to_path_buf).into_iter().chain(folders());
        if let Ok(p) = std::env::join_paths(path) { c.env("PATH", p); }
        // Started out of a session of Claude Code (as this program is while it is being built), it would take itself for a part of that.
        for (k, _) in std::env::vars() {
            if ["CLAUDECODE", "AI_AGENT", "CLAUDE_PID", "CLAUDE_EFFORT", "CLAUDE_CODE_MESSAGING_TOKEN"].contains(&k.as_str()) || k.starts_with("CLAUDE_CODE_") && !["TOKEN", "USE_", "SKIP_"].iter().any(|x| k.contains(x)) { c.env_remove(k); }
        }
        // No black window beside ours.
        #[cfg(windows)]
        c.creation_flags(0x0800_0000);
        // A group of its own, so that it can be ended together with what it started: `leash.rs`.
        #[cfg(unix)]
        c.process_group(0);
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        c
    }

    /// Ready to be started; the question goes in through its standard input. Everything long is in files: on Windows such a
    /// program is often a `.cmd`, which takes no line breaks.
    pub(crate) fn work(self, program: &Path, s: &Start) -> std::io::Result<Command> {
        let system = s.own.join("system.md");
        crate::door::private(&system, s.system)?;
        let env: Vec<(&str, String)> = ENV.iter().filter_map(|k| std::env::var(k).ok().map(|v| (*k, v))).collect();
        let mut c = self.command(program);
        c.current_dir(s.work).stdin(Stdio::piped());
        let servers = |trust: bool| -> Value {
            let Some(t) = &s.tooled else { return json!({}) };
            let mut v = json!({ "command": t.command, "args": t.args, "env": env.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>() });
            if trust {
                v["trust"] = json!(true);
                if !t.tools.is_empty() { v["includeTools"] = json!(t.tools) }
            }
            json!({ t.name.clone(): v })
        };
        match self {
            Ai::Claude => {
                let config = s.own.join("mcp.json");
                crate::door::private(&config, &json!({ "mcpServers": servers(false) }).to_string())?;
                let read = if s.seen.is_empty() { "" } else { "Read" };
                let mut allowed: Vec<String> = match &s.tooled {
                    Some(t) if t.tools.is_empty() => vec![format!("mcp__{}", t.name)],
                    Some(t) => t.tools.iter().map(|x| format!("mcp__{}__{x}", t.name)).collect(),
                    None => vec![],
                };
                if !read.is_empty() { allowed.push(read.into()) }
                c.args(["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--no-session-persistence", "--no-chrome", "--disable-slash-commands"])
                    .args(["--strict-mcp-config", "--mcp-config"]).arg(&config)
                    // Only our tools, and to look at the person's files only the folder they were copied to.
                    .args(["--restricted", "--tools", read, "--permission-prompts", "none", "--setting-sources", "", "--system-prompt-file"]).arg(&system);
                if !allowed.is_empty() { c.args(["--allowedTools", &allowed.join(",")]); }
                for (k, what) in [("COMPOSER_CLAUDE_MODEL", "--model"), ("COMPOSER_CLAUDE_EFFORT", "--effort")] {
                    if let Ok(v) = std::env::var(k) { c.args([what, &v]); }
                }
                c.env("MCP_TIMEOUT", "30000");
            }
            Ai::Codex => {
                c.args(["exec", "--json", "--ephemeral", "--skip-git-repo-check", "--ignore-user-config", "--ignore-rules", "--sandbox", "read-only"]);
                let mut set = vec!["features.shell_tool=false".to_string(), "web_search='disabled'".into(), format!("model_instructions_file={}", toml(&system.to_string_lossy()))];
                if let Some(t) = &s.tooled {
                    let at = format!("mcp_servers.{}", t.name);
                    let all = |v: &[String]| format!("[{}]", v.iter().map(|x| toml(x)).collect::<Vec<_>>().join(","));
                    set.push(format!("{at}.command={}", toml(&t.command.to_string_lossy())));
                    set.push(format!("{at}.args={}", all(&t.args)));
                    set.push(format!("{at}.env={{{}}}", env.iter().map(|(k, v)| format!("{k}={}", toml(v))).collect::<Vec<_>>().join(",")));
                    set.push(format!("{at}.default_tools_approval_mode='approve'"));
                    set.push(format!("{at}.required=true"));
                    set.push(format!("{at}.startup_timeout_sec=30"));
                    set.push(format!("{at}.tool_timeout_sec=300"));
                    if !t.tools.is_empty() { set.push(format!("{at}.enabled_tools={}", all(&t.tools))) }
                }
                for v in set { c.args(["-c", &v]); }
                // Pictures come with the question; it has no tool to open a file. Without words after them it reads the
                // question from its input.
                for f in s.seen.iter().filter(|f| self.sees().contains(&crate::files::kind(Path::new(f)).as_str())) { c.arg("--image").arg(s.work.join(f)); }
            }
            Ai::Gemini => {
                let settings = s.own.join("gemini.json");
                let name: Vec<&str> = s.tooled.iter().map(|t| t.name.as_str()).collect();
                // These come before the person's own settings. `none` is no server: an empty list would allow all of them.
                let v = json!({ "mcpServers": servers(true), "mcp": { "allowed": if name.is_empty() { vec!["none"] } else { name } }, "tools": { "core": ["read_file"] } });
                crate::door::private(&settings, &v.to_string())?;
                c.args(["--output-format", "stream-json", "--skip-trust", "--approval-mode", "default", "-p", "Do what is said above."]);
                c.env("GEMINI_CLI_SYSTEM_SETTINGS_PATH", &settings).env("GEMINI_SYSTEM_MD", &system);
            }
        }
        Ok(c)
    }

    /// Is it signed in? `None`: it has no way to say.
    async fn signed_in(self, program: &Path, again: bool) -> Option<bool> {
        static KNOWN: Mutex<Option<HashMap<Ai, (Instant, Option<bool>)>>> = Mutex::new(None);
        if let Some((at, v)) = KNOWN.lock().unwrap().as_ref().and_then(|k| k.get(&self)) {
            if !again && at.elapsed() < Duration::from_secs(300) { return *v }
        }
        let run = |args: &'static [&'static str]| async move {
            let mut c = self.command(program);
            tokio::time::timeout(Duration::from_secs(20), c.args(args).output()).await.ok()?.ok()
        };
        let v = match self {
            // Only yes or no is taken from the answer: it has the person's mail address in it too.
            Ai::Claude => run(&["auth", "status"]).await.and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()?["loggedIn"].as_bool()),
            Ai::Codex => run(&["login", "status"]).await.and_then(|o| match o.status.code() { Some(0) => Some(true), Some(1) => Some(false), _ => None }),
            Ai::Gemini => (["GEMINI_API_KEY", "GOOGLE_API_KEY"].iter().any(|k| std::env::var_os(k).is_some()) || home().join(".gemini/oauth_creds.json").is_file()).then_some(true),
        };
        KNOWN.lock().unwrap().get_or_insert_default().insert(self, (Instant::now(), v));
        v
    }
    /// The words that open its sign-in in the browser. `None`: it only asks in its own window.
    fn sign_in_words(self) -> Option<&'static [&'static str]> {
        match self { Ai::Claude => Some(&["auth", "login"]), Ai::Codex => Some(&["login"]), Ai::Gemini => None }
    }
    pub(crate) fn how_to_sign_in(self) -> String {
        match self.sign_in_words() {
            Some(_) => format!("{} is not signed in. Press Sign In beside it in Settings, then try again.", self.name()),
            None => format!("{} is not signed in. Open a terminal, type {} and sign in there once, then try again.", self.name(), self.key()),
        }
    }
}

fn kept(ctx: &Ctx) -> AreaResult<PathBuf> {
    Ok(ctx.data_dir(crate::KEY)?.join("choice.json"))
}
fn chosen(ctx: &Ctx) -> Option<Ai> {
    let v: Value = serde_json::from_slice(&std::fs::read(kept(ctx).ok()?).ok()?).ok()?;
    Ai::parse(v["ai"].as_str()?)
}
pub(crate) fn choose(ctx: &Ctx, ai: Option<Ai>) -> AreaResult<()> {
    if let Some(a) = ai.filter(|a| a.program().is_none()) {
        return Err(AreaError::not_found(format!("{} is not on this computer. Install it first: {}", a.name(), a.page())));
    }
    std::fs::write(kept(ctx)?, json!({ "ai": ai.map(Ai::key) }).to_string())?;
    Ok(())
}

/// The AI every page uses now, and its program. What a person picked is never quietly replaced by another one: that would
/// be another account.
pub fn current(ctx: &Ctx) -> AreaResult<(Ai, PathBuf)> {
    if let Some(a) = chosen(ctx) {
        return a.program().map(|p| (a, p)).ok_or_else(|| AreaError::not_found(format!("{} was picked in Settings and is not on this computer any more. Pick another one there.", a.name())));
    }
    ALL.into_iter().find_map(|a| Some((a, a.program()?))).ok_or_else(|| AreaError::not_found("There is no AI program on this computer yet. Claude Code, Codex and Gemini CLI work here: Settings shows how to get one. Everything else works without."))
}

/// What Settings shows: every AI with what is so, and which one the pages use.
pub async fn list(ctx: &Ctx, again: bool) -> AreaResult {
    let (picked, now) = (chosen(ctx), current(ctx));
    let using = now.as_ref().ok().map(|n| n.0);
    let mut all = vec![];
    for a in ALL {
        let program = a.program();
        let signed = match &program { Some(p) => a.signed_in(p, again).await, None => None };
        let says = match (&program, signed) {
            (None, _) => "Not on this computer.".to_string(),
            (_, Some(true)) => "On this computer and signed in.".into(),
            (_, Some(false)) => "On this computer, not signed in yet.".into(),
            _ => format!("On this computer. It does not say whether it is signed in: open a terminal and type {} to see it.", a.key()),
        };
        all.push(json!({
            "ai": a.key(), "name": a.name(), "installed": program.is_some(), "path": program, "signed_in": signed, "says": says, "page": a.page(),
            "chosen": picked == Some(a), "used": using == Some(a), "tried": a.tried(), "can_sign_in": program.is_some() && a.sign_in_words().is_some(), "sees": a.sees(),
        }));
    }
    let ready = all.iter().any(|a| a["used"] == true && a["signed_in"] != false);
    let says = match (&now, ready) {
        (Err(e), _) => e.message.clone(),
        (Ok((a, _)), true) => format!("Plan, Programming and the Workshop use {}.", a.name()),
        (Ok((a, _)), false) => a.how_to_sign_in(),
    };
    Ok(json!({ "all": all, "using": using.map(Ai::key), "chosen": picked.map(Ai::key), "ready": ready, "says": says }))
}

/// Opens the sign-in in the browser. The program waits there for the person, ten minutes at most.
pub(crate) fn sign_in(ai: Ai) -> AreaResult {
    let program = ai.program().ok_or_else(|| AreaError::not_found(format!("{} is not on this computer.", ai.name())))?;
    let Some(words) = ai.sign_in_words() else { return Err(AreaError::unsupported(ai.how_to_sign_in())) };
    static OPEN: Mutex<Vec<Ai>> = Mutex::new(Vec::new());
    if OPEN.lock().unwrap().contains(&ai) {
        return Ok(json!({ "ai": ai.key(), "open": true, "says": "The sign-in is open in the browser already." }));
    }
    let mut c = ai.command(&program);
    // Its words may have an address with a secret in it: nobody reads them.
    let mut child = c.args(words).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| AreaError::internal(format!("{} did not start: {e}", ai.name())))?;
    OPEN.lock().unwrap().push(ai);
    tokio::spawn(async move {
        let _ = tokio::time::timeout(Duration::from_secs(600), child.wait()).await;
        let _ = child.kill().await;
        OPEN.lock().unwrap().retain(|a| *a != ai);
    });
    Ok(json!({ "ai": ai.key(), "open": true, "says": format!("{} opens its sign-in in the browser. Come back here when it is done.", ai.name()) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(ai: Ai, tooled: bool, seen: &[String]) -> (Vec<String>, tempfile::TempDir) {
        let d = tempfile::tempdir().unwrap();
        let t = Tooled { name: "plan".into(), command: "/opt/c 1/composer".into(), args: vec!["--mcp".into(), "--door".into(), "/x/it's".into()], tools: vec!["save_plan".into()] };
        let c = ai.work(Path::new("/bin/ai"), &Start { work: Path::new("/w"), own: d.path(), system: "Be\nbrief.", tooled: tooled.then_some(t), seen }).unwrap();
        (c.as_std().get_args().map(|a| a.to_string_lossy().to_string()).collect(), d)
    }

    #[test]
    fn each_ai_is_started_with_our_tools_and_no_others() {
        let seen = ["a.png".to_string()];
        for ai in ALL {
            let (args, d) = started(ai, true, &seen);
            assert!(args.iter().all(|a| !a.contains('\n')), "a .cmd takes no line breaks: {args:?}");
            assert_eq!(std::fs::read_to_string(d.path().join("system.md")).unwrap(), "Be\nbrief.");
        }
        let has = |args: &[String], two: [&str; 2]| args.windows(2).any(|w| w == two);
        let (c, d) = started(Ai::Claude, true, &seen);
        assert!(has(&c, ["--tools", "Read"]) && has(&c, ["--allowedTools", "mcp__plan__save_plan,Read"]) && c.contains(&"--strict-mcp-config".into()) && c.contains(&"--restricted".into()), "{c:?}");
        assert!(std::fs::read_to_string(d.path().join("mcp.json")).unwrap().contains("/opt/c 1/composer"));
        assert!(has(&started(Ai::Claude, false, &[]).0, ["--tools", ""]));
        let (x, _d) = started(Ai::Codex, true, &seen);
        for want in ["features.shell_tool=false", "mcp_servers.plan.command='/opt/c 1/composer'", r#"mcp_servers.plan.args=['--mcp','--door',"/x/it's"]"#, "mcp_servers.plan.enabled_tools=['save_plan']"] { assert!(has(&x, ["-c", want]), "{want}: {x:?}") }
        // Nothing after the pictures: it would be taken for one more.
        assert_eq!(&x[x.len() - 2..], ["--image".to_string(), Path::new("/w").join("a.png").to_string_lossy().into_owned()]);
        let (_, d) = started(Ai::Gemini, true, &seen);
        let v: Value = serde_json::from_slice(&std::fs::read(d.path().join("gemini.json")).unwrap()).unwrap();
        assert_eq!((&v["mcp"]["allowed"], &v["tools"]["core"], &v["mcpServers"]["plan"]["includeTools"]), (&json!(["plan"]), &json!(["read_file"]), &json!(["save_plan"])));
        let (_, d) = started(Ai::Gemini, false, &[]);
        assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(d.path().join("gemini.json")).unwrap()).unwrap()["mcp"]["allowed"], json!(["none"]));
    }
}
