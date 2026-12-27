//! One run of an AI: what goes in, what it does while it works, how it ends.

use crate::door::{self, Door};
use crate::files;
use crate::leash::Leash;
use crate::who::{current, Ai, Start, Tooled};
use c4_ctx::{json, log, AreaError, AreaResult, Ctx, Program, Value};
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Child;
use tokio::sync::Notify;

/// A run that takes longer than this hangs.
const LONGEST: Duration = Duration::from_secs(20 * 60);

type Answer = std::pin::Pin<Box<dyn Future<Output = AreaResult> + Send>>;

/// Something the AI can use. It runs in this program.
#[derive(Clone)]
pub struct Tool {
    /// Letters, digits and `_`.
    pub name: String,
    /// What it does and when to use it, for the AI.
    pub about: String,
    /// Its arguments as a JSON schema.
    pub schema: Value,
    /// The code. A text goes to the AI as it is, everything else as JSON.
    pub run: Arc<dyn Fn(Value) -> Answer + Send + Sync>,
    /// What the person reads while it is used.
    pub says: String,
}
impl Tool {
    /// A tool of your own.
    pub fn new<F, Fut>(name: &str, about: &str, schema: Value, run: F) -> Tool
    where
        F: Fn(Value) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = AreaResult> + Send + 'static,
    {
        Tool { name: name.into(), about: about.into(), schema, run: Arc::new(move |a| Box::pin(run(a))), says: format!("Uses {}", name.replace('_', " ")) }
    }
    /// What the person reads while it is used: "Looks at the scenes".
    pub fn says(mut self, text: &str) -> Tool {
        self.says = text.into();
        self
    }
    /// An op that only reads, or that only works on this computer, as `area_op`. One that changes the house is refused here:
    /// that is for the person's own button, or for [`Tool::change`].
    pub fn op(p: &Program, area: &str, op: &str) -> AreaResult<Tool> {
        let (_, info) = p.find(area, op)?;
        if info.write && !info.is_local() || info.person {
            return Err(AreaError::bad_request(format!("{area}/{op} changes something: an AI that drafts does not get it.")));
        }
        Tool::change(p, area, op)
    }
    /// Any op. It runs as every call of an AI: look only, practice, the log and Undo hold for it, what only a person may do
    /// is refused.
    pub fn change(p: &Program, area: &str, op: &str) -> AreaResult<Tool> {
        let (_, info) = p.find(area, op)?;
        let (p, a, o) = (p.clone(), area.to_string(), op.to_string());
        let about = format!("{}{}", info.summary, if info.args.is_empty() { String::new() } else { format!(". Arguments: {}", info.args) });
        let run = move |v: Value| {
            let (p, a, o) = (p.clone(), a.clone(), o.clone());
            async move { p.run(&a, &o, v, c4_ctx::Run::ai(log::next_cause())).await }
        };
        Ok(Tool::new(&format!("{area}_{op}"), &about, json!({ "type": "object", "additionalProperties": true }), run))
    }
}
impl std::fmt::Debug for Tool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Tool({})", self.name)
    }
}

/// What the AI may use.
#[derive(Debug, Default)]
pub enum Tools {
    /// Nothing: it only answers.
    #[default]
    None,
    /// These, in the open window.
    Here(Vec<Tool>),
    /// This program started once more with these words serves them by itself (as `--plan-tools` does).
    Program {
        /// The name the AI knows them under. No `_` in it.
        name: String,
        /// The words this program is started with.
        args: Vec<String>,
        /// The names of the tools. Empty: all of them.
        tools: Vec<String>,
    },
}

/// What the AI does, for a page that wants to show more than the steps.
#[derive(Debug)]
pub enum Event<'a> {
    /// Words to the person.
    Says(&'a str),
    /// It is writing the arguments of a tool: the JSON as far as it is. Only Claude Code tells this.
    Writes(&'a str, &'a str),
    /// It uses a tool, with these arguments.
    Uses(&'a str, &'a Value),
    /// The answer of a tool.
    Answered(&'a str, &'a str),
    /// It is through and says that all is well. Not sent when it was stopped or failed.
    Ended,
}
/// Hears every [`Event`]. A text that comes back is a step for the person to read; for [`Event::Uses`] it replaces the usual
/// one, and an empty one leaves it out. After [`Event::Ended`] it is what went wrong all the same ("It ended without a plan").
pub type On = Box<dyn FnMut(Event<'_>) -> Option<String> + Send>;

/// A question.
pub struct Ask {
    /// Where it was asked: "plan", "programming", "workshop". One run at a time in each.
    pub place: String,
    /// Finishes "Claude Code ...", for the question before the program closes: "writes a plan".
    pub does: String,
    /// Who the AI is here and how it has to work.
    pub system: String,
    /// What the person wants.
    pub text: String,
    /// What the AI has to know besides: how things are now, a format, a list. It stands before the question, and is not in the talk.
    pub know: String,
    /// Files of the person.
    pub files: Vec<PathBuf>,
    /// Names of files the page has put into [`desk`] itself.
    pub seen: Vec<String>,
    /// What it may use.
    pub tools: Tools,
    /// Go on with the talk before.
    pub more: bool,
    /// Who hears what it does.
    pub on: Option<On>,
}
impl Ask {
    /// A question without files and tools.
    pub fn new(place: &str, does: &str, text: &str) -> Ask {
        Ask { place: place.into(), does: does.into(), system: String::new(), text: text.trim().into(), know: String::new(), files: vec![], seen: vec![], tools: Tools::None, more: false, on: None }
    }
}

#[derive(Default)]
struct Run {
    id: u64,
    state: &'static str,
    ai: Option<Ai>,
    /// What it did, one line each, with the second it began.
    steps: Vec<(f32, String)>,
    said: String,
    error: Option<String>,
    files: Vec<String>,
    began: Option<Instant>,
    took: f32,
    /// `true`: the AI.
    talk: Vec<(bool, String)>,
    stop: Arc<Notify>,
}
fn runs() -> MutexGuard<'static, BTreeMap<String, Run>> {
    static ALL: Mutex<BTreeMap<String, Run>> = Mutex::new(BTreeMap::new());
    ALL.lock().unwrap_or_else(|e| e.into_inner())
}
fn step(place: &str, what: String) {
    if let Some(r) = runs().get_mut(place) {
        let t = r.began.map_or(0.0, |b| b.elapsed().as_secs_f32());
        if !what.is_empty() && r.steps.last().is_none_or(|s| s.1 != what) { r.steps.push((t, what)) }
    }
}
fn busy() -> AreaError {
    AreaError::conflict("The AI is still working here. Wait for it, or stop it first.")
}

/// How far it is in this place.
pub fn follow(place: &str) -> Value {
    let runs = runs();
    let Some(r) = runs.get(place) else { return json!({ "place": place, "state": "idle", "id": 0, "steps": [], "said": "", "talk": [], "files": [], "seconds": 0 }) };
    json!({
        "place": place, "id": r.id, "state": if r.state.is_empty() { "idle" } else { r.state }, "ai": r.ai.map(Ai::name),
        "steps": r.steps.iter().map(|(t, s)| json!({ "at": t, "text": s })).collect::<Vec<_>>(), "said": r.said, "error": r.error, "files": r.files,
        "seconds": if r.state == "running" { r.began.map_or(0.0, |b| b.elapsed().as_secs_f32()) } else { r.took },
        "talk": r.talk.iter().map(|(ai, t)| json!({ "who": if *ai { "ai" } else { "person" }, "text": t })).collect::<Vec<_>>(),
    })
}
/// Stops it. `false`: nothing was running there.
pub fn stop(place: &str) -> bool {
    let runs = runs();
    let r = runs.get(place).filter(|r| r.state == "running");
    if let Some(r) = r { r.stop.notify_one() }
    r.is_some()
}
/// Forgets the talk of this place.
pub fn forget(place: &str) -> AreaResult<()> {
    let mut runs = runs();
    match runs.get_mut(place) {
        Some(r) if r.state == "running" => Err(busy()),
        Some(r) => {
            *r = Run { id: r.id, ..Run::default() };
            Ok(())
        }
        None => Ok(()),
    }
}

fn folder(ctx: &Ctx, place: &str, which: &str) -> AreaResult<PathBuf> {
    if place.is_empty() || !place.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(AreaError::bad_request("A place is one word of letters, digits and -."));
    }
    let dir = ctx.data_dir(crate::KEY)?.join(place).join(which);
    // Nothing of an earlier question lies about for this one.
    if dir.is_dir() { for e in std::fs::read_dir(&dir)?.flatten() { let _ = std::fs::remove_file(e.path()); } }
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
/// The empty folder the next question of this place works in, for a page that puts files of its own there. Name them in
/// [`Ask::seen`].
pub fn desk(ctx: &Ctx, place: &str) -> AreaResult<PathBuf> {
    if runs().get(place).is_some_and(|r| r.state == "running") { return Err(busy()) }
    folder(ctx, place, "files")
}

/// This program, also after a newer one was put in its place.
fn me() -> std::io::Result<PathBuf> {
    let p = std::env::current_exe()?;
    Ok(match p.to_string_lossy().strip_suffix(" (deleted)") { Some(s) => PathBuf::from(s), None => p })
}

/// Starts it and answers at once, as [`follow`] does.
pub async fn start(ctx: &Ctx, ask: Ask) -> AreaResult {
    let (ai, program) = current(ctx)?;
    if ask.text.trim().is_empty() && ask.files.is_empty() && ask.seen.is_empty() {
        return Err(AreaError::bad_request("Say first what you want."));
    }
    let place = ask.place.clone();
    let (id, before) = {
        let mut runs = runs();
        let r = runs.entry(place.clone()).or_default();
        if r.state == "running" { return Err(busy()) }
        let before = if ask.more { std::mem::take(&mut r.talk) } else { vec![] };
        *r = Run { id: r.id + 1, state: "running", ai: Some(ai), began: Some(Instant::now()), talk: before.clone(), ..Run::default() };
        (r.id, before)
    };
    match launch(ctx, ai, &program, ask, id, before).await {
        Ok(()) => Ok(follow(&place)),
        Err(e) => {
            end(&place, id, "failed", Some(e.message.clone()));
            Err(e)
        }
    }
}

async fn launch(ctx: &Ctx, ai: Ai, program: &std::path::Path, ask: Ask, id: u64, before: Vec<(bool, String)>) -> AreaResult<()> {
    let place = ask.place.clone();
    let work = if ask.seen.is_empty() { folder(ctx, &place, "files")? } else { ctx.data_dir(crate::KEY)?.join(&place).join("files") };
    let own = folder(ctx, &place, "own")?;
    let (mut seen, words) = {
        let (files, work) = (ask.files.clone(), work.clone());
        tokio::task::spawn_blocking(move || files::pack(&files, ai.sees(), ai.name(), &work)).await.map_err(|e| AreaError::internal(e.to_string()))??
    };
    seen.extend(ask.seen.iter().cloned());
    let question = question(ai, &ask, &before, &seen, &words);
    {
        let mut runs = runs();
        if let Some(r) = runs.get_mut(&place) {
            r.files = ask.files.iter().map(|f| f.file_name().unwrap_or_default().to_string_lossy().to_string()).collect();
            r.talk.push((false, if ask.text.trim().is_empty() { r.files.join(", ") } else { ask.text.trim().into() }));
        }
    }
    let mut says = HashMap::new();
    let mut opened: Option<Door> = None;
    let me = me()?;
    let tooled = match ask.tools {
        Tools::None => None,
        Tools::Here(v) if v.is_empty() => None,
        Tools::Here(v) => {
            says = v.iter().map(|t| (t.name.clone(), t.says.clone())).collect();
            let names = v.iter().map(|t| t.name.clone()).collect();
            let d = door::open(own.join("door.json"), v).await?;
            let args = vec!["--mcp".into(), door::FLAG.into(), d.file.to_string_lossy().to_string()];
            opened = Some(d);
            Some(Tooled { name: "composer".into(), command: me, args, tools: names })
        }
        Tools::Program { name, args, tools } => Some(Tooled { name, command: me, args, tools }),
    };
    let failed = |e: std::io::Error| AreaError::new(502, "ai", format!("{} did not start: {e}", ai.name()));
    let mut leash = Leash::new();
    let mut child = ai.work(program, &Start { work: &work, own: &own, system: &ask.system, tooled, seen: &seen }).and_then(|mut c| c.spawn()).map_err(failed)?;
    if let Some(id) = child.id() { leash.hold(id) }
    let mut to = child.stdin.take().ok_or_else(|| AreaError::internal("There is no way to talk to it."))?;
    tokio::spawn(async move { let _ = to.write_all(question.as_bytes()).await; });
    let does = format!("{} {}", ai.name(), ask.does);
    let alive = Alive::new();
    let on = ask.on;
    tokio::spawn(async move {
        let (_alive, _work) = (alive, c4_ctx::work::begin(&does));
        let (mut state, mut error) = listen(&place, ai, (child, leash), on, &says).await;
        // Without its tools it can only talk: what it says then is no result, however nice it sounds.
        let used = runs().get(&place).is_some_and(|r| !r.steps.is_empty());
        if state == "done" && !used && opened.as_ref().is_some_and(|d| !d.came.load(std::sync::atomic::Ordering::Relaxed)) {
            (state, error) = ("failed", Some(format!("{} could not reach this program, so nothing was made. Close other copies of this program and ask again.", ai.name())));
        }
        drop(opened);
        end(&place, id, state, error);
    });
    Ok(())
}

/// The whole question. There is no memory between two runs, so the talk before goes along: that works with every AI.
fn question(ai: Ai, ask: &Ask, before: &[(bool, String)], seen: &[String], words: &str) -> String {
    let mut s = String::new();
    if !ask.know.trim().is_empty() { s += &format!("{}\n\n", ask.know.trim()) }
    if !before.is_empty() {
        s += "# What was said before\n\n";
        for (ai, t) in before { s += &format!("{}: {t}\n\n", if *ai { "You" } else { "The person" }) }
    }
    if !seen.is_empty() {
        let names = seen.join(", ");
        s += &match ai {
            Ai::Codex => format!("# Files of the person\n\nThe pictures that came with this: {names}.\n\n"),
            _ => format!("# Files of the person\n\nThey are in the working folder: {names}. Open them when the question has to do with them. The words of a PDF stand at the end already; open it as well when they are missing there, or when something is only in its drawings or tables.\n\n"),
        };
    }
    s += &format!("# What the person wants\n\n{}\n", if ask.text.trim().is_empty() { "It is in the files." } else { ask.text.trim() });
    if !words.is_empty() { s += &format!("\n# The words of the files{words}\n") }
    s
}

fn end(place: &str, id: u64, state: &'static str, error: Option<String>) {
    let mut runs = runs();
    let Some(r) = runs.get_mut(place).filter(|r| r.id == id) else { return };
    r.took = r.began.map_or(0.0, |b| b.elapsed().as_secs_f32());
    if state == "done" && !r.said.is_empty() { r.talk.push((true, r.said.clone())) }
    (r.state, r.error) = (state, error);
}

/// The AI and what it started: it may be a small script, or a `.cmd` with the real program below it.
async fn kill(child: &mut Child, leash: &mut Leash) {
    let _all = leash.end();
    // Without a job only what still hangs together is found.
    #[cfg(windows)]
    if let Some(id) = child.id().filter(|_| !_all) {
        let mut c = tokio::process::Command::new("taskkill");
        let _ = c.args(["/T", "/F", "/PID", &id.to_string()]).creation_flags(0x0800_0000).output().await;
    }
    let _ = child.kill().await;
}

/// How many programs of an AI run now.
static ALIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct Alive;
impl Alive { fn new() -> Alive { ALIVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst); Alive } }
impl Drop for Alive { fn drop(&mut self) { ALIVE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst); } }
/// This program closes: what it started ends with it. The process goes without dropping anything, so `kill_on_drop` alone does
/// not do it. Waits for it, but never longer than two seconds.
pub fn end_all() {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while ALIVE.load(std::sync::atomic::Ordering::SeqCst) > 0 && std::time::Instant::now() < end {
        for r in runs().values() { r.stop.notify_one() }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Reads what comes in until it is over. Answers with how it ended.
async fn listen(place: &str, ai: Ai, (mut child, mut leash): (Child, Leash), mut on: Option<On>, says: &HashMap<String, String>) -> (&'static str, Option<String>) {
    let stop = runs().get(place).map(|r| r.stop.clone()).unwrap_or_default();
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else { return ("failed", Some(format!("Nothing can be read from {}.", ai.name()))) };
    let complains = tokio::spawn(async move {
        let mut s = vec![];
        let mut err = err;
        let _ = (&mut err).take(20_000).read_to_end(&mut s).await;
        // It must not stand still because nobody listens any more.
        let _ = tokio::io::copy(&mut err, &mut tokio::io::sink()).await;
        String::from_utf8_lossy(&s).into_owned()
    });
    let mut lines = BufReader::new(out).lines();
    let mut now = Now::default();
    let late = tokio::time::sleep(LONGEST);
    tokio::pin!(late);
    loop {
        let line = tokio::select! {
            l = lines.next_line() => l,
            () = stop.notified() => { kill(&mut child, &mut leash).await; return ("stopped", None) }
            () = &mut late => { kill(&mut child, &mut leash).await; return ("failed", Some("It took more than 20 minutes and was stopped.".into())) }
        };
        let Ok(Some(line)) = line else { break };
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        now.take(ai, &v, &mut |e| {
            let usual = match &e {
                Event::Says(t) => {
                    if let Some(r) = runs().get_mut(place) { r.said = t.trim().into() }
                    None
                }
                Event::Uses("Read" | "read_file", a) => Some(format!("Looks at {}", a["file_path"].as_str().unwrap_or("").rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or("a file"))),
                Event::Uses(t, _) => Some(says.get(*t).cloned().unwrap_or_else(|| format!("Uses {}", t.replace('_', " ")))),
                _ => None,
            };
            if let Some(what) = on.as_mut().and_then(|f| f(e)).or(usual) { step(place, what) }
        });
    }
    let ok = child.wait().await.is_ok_and(|s| s.success());
    // What it left running works for nobody any more.
    leash.end();
    let words = complains.await.unwrap_or_default();
    match now.end {
        Some(Ok(())) => match on.as_mut().and_then(|f| f(Event::Ended)) {
            Some(wrong) => ("failed", Some(wrong)),
            None => ("done", None),
        },
        Some(Err(e)) => ("failed", Some(plainly(ai, &e))),
        None if ok && now.last.is_empty() => ("failed", Some("It ended without an answer.".into())),
        None => ("failed", Some(plainly(ai, if now.last.is_empty() { words.trim() } else { &now.last }))),
    }
}

/// What an AI program says when it cannot work, for somebody who never sees it.
fn plainly(ai: Ai, e: &str) -> String {
    let l = e.to_lowercase();
    if ["/login", "not logged in", "invalid api key", "authentication", "auth method", "401", "unauthorized"].iter().any(|x| l.contains(x)) { return ai.how_to_sign_in() }
    let short: String = e.chars().take(400).collect();
    if l.contains("limit") || l.contains("quota") { return format!("{} says: {short}", ai.name()) }
    if short.is_empty() { format!("{} stopped without saying why.", ai.name()) } else { format!("{} stopped: {short}", ai.name()) }
}

/// What it is in the middle of.
#[derive(Default)]
struct Now {
    /// The tool it writes the arguments of, and those as far as they are.
    tool: String,
    json: String,
    /// Which tool a number belongs to.
    called: HashMap<String, String>,
    /// Words that still come in pieces.
    words: String,
    /// The last complaint that did not end it.
    last: String,
    end: Option<Result<(), String>>,
}

/// "save_plan" out of "mcp__plan__save_plan".
fn bare(ai: Ai, name: &str) -> &str {
    match ai {
        Ai::Claude => name.strip_prefix("mcp__").and_then(|n| n.split_once("__")).map_or(name, |n| n.1),
        Ai::Gemini => name.strip_prefix("mcp_").and_then(|n| n.split_once('_')).map_or(name, |n| n.1),
        Ai::Codex => name,
    }
}
fn texts(v: &Value) -> String {
    v.as_str().map_or_else(|| v.as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect(), str::to_string)
}

impl Now {
    fn take(&mut self, ai: Ai, v: &Value, tell: &mut dyn FnMut(Event<'_>)) {
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let kind = v["type"].as_str().unwrap_or("");
        match (ai, kind) {
            (Ai::Claude, "stream_event") => match (&v["event"], v["event"]["type"].as_str().unwrap_or("")) {
                (e, "content_block_start") => {
                    self.tool = bare(ai, e["content_block"]["name"].as_str().unwrap_or("")).into();
                    self.json.clear();
                    if !self.tool.is_empty() { tell(Event::Writes(&self.tool, "")) }
                }
                (e, "content_block_delta") if !self.tool.is_empty() => {
                    self.json.push_str(e["delta"]["partial_json"].as_str().unwrap_or(""));
                    tell(Event::Writes(&self.tool, &self.json));
                }
                _ => {}
            },
            (Ai::Claude, "assistant") => for b in v["message"]["content"].as_array().into_iter().flatten() {
                match b["type"].as_str() {
                    Some("text") if !s(&b["text"]).trim().is_empty() => tell(Event::Says(b["text"].as_str().unwrap_or(""))),
                    Some("tool_use") => {
                        let name = bare(ai, b["name"].as_str().unwrap_or("")).to_string();
                        tell(Event::Uses(&name, &b["input"]));
                        self.called.insert(s(&b["id"]), name);
                    }
                    _ => {}
                }
            },
            (Ai::Claude, "user") => for b in v["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_result") {
                let name = self.called.remove(&s(&b["tool_use_id"])).unwrap_or_default();
                tell(Event::Answered(&name, &texts(&b["content"])));
            },
            (Ai::Claude, "result") => {
                let said = s(&v["result"]);
                if v["is_error"] == true { self.end = Some(Err(said)) } else {
                    if !said.trim().is_empty() { tell(Event::Says(&said)) }
                    self.end = Some(Ok(()));
                }
            }
            (Ai::Codex, "item.started" | "item.completed") => {
                let i = &v["item"];
                match (i["type"].as_str().unwrap_or(""), kind) {
                    ("agent_message", "item.completed") => tell(Event::Says(i["text"].as_str().unwrap_or(""))),
                    ("mcp_tool_call", "item.started") => tell(Event::Uses(i["tool"].as_str().unwrap_or(""), &i["arguments"])),
                    ("mcp_tool_call", _) => tell(Event::Answered(i["tool"].as_str().unwrap_or(""), &i["error"]["message"].as_str().map_or_else(|| texts(&i["result"]["content"]), str::to_string))),
                    ("error", "item.completed") => self.last = s(&i["message"]),
                    _ => {}
                }
            }
            (Ai::Codex, "turn.completed") => self.end = Some(Ok(())),
            (Ai::Codex, "turn.failed") => self.end = Some(Err(s(&v["error"]["message"]))),
            (Ai::Gemini, "message") if v["role"] == "assistant" => {
                if v["delta"] == true { self.words += v["content"].as_str().unwrap_or("") } else { self.words = s(&v["content"]) }
                tell(Event::Says(&self.words));
            }
            (Ai::Gemini, "tool_use") => {
                self.words.clear();
                let name = bare(ai, v["tool_name"].as_str().unwrap_or("")).to_string();
                tell(Event::Uses(&name, &v["parameters"]));
                self.called.insert(s(&v["tool_id"]), name);
            }
            (Ai::Gemini, "tool_result") => {
                let name = self.called.remove(&s(&v["tool_id"])).unwrap_or_default();
                tell(Event::Answered(&name, v["output"].as_str().or(v["error"]["message"].as_str()).unwrap_or("")));
            }
            (Ai::Gemini, "result") => self.end = Some(if v["status"] == "success" { Ok(()) } else { Err(s(&v["error"]["message"])) }),
            (Ai::Codex | Ai::Gemini, "error") => self.last = s(&v["message"]),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(ai: Ai, lines: &[Value]) -> (Vec<String>, Now) {
        let (mut now, mut all) = (Now::default(), vec![]);
        for l in lines { now.take(ai, l, &mut |e| all.push(format!("{e:?}"))) }
        (all, now)
    }

    #[test]
    fn all_three_tell_the_same_story() {
        let claude = [
            json!({ "type": "stream_event", "event": { "type": "content_block_start", "content_block": { "type": "tool_use", "name": "mcp__plan__save_plan" } } }),
            json!({ "type": "stream_event", "event": { "type": "content_block_delta", "delta": { "partial_json": "{\"a\":" } } }),
            json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "1", "name": "mcp__plan__save_plan", "input": { "a": 1 } }] } }),
            json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": "1", "content": [{ "type": "text", "text": "kept" }] }] } }),
            json!({ "type": "result", "is_error": false, "result": "Done." }),
        ];
        let codex = [
            json!({ "type": "thread.started", "thread_id": "x" }),
            json!({ "type": "item.started", "item": { "id": "1", "type": "mcp_tool_call", "server": "plan", "tool": "save_plan", "arguments": { "a": 1 }, "status": "in_progress" } }),
            json!({ "type": "item.completed", "item": { "id": "1", "type": "mcp_tool_call", "server": "plan", "tool": "save_plan", "arguments": { "a": 1 }, "result": { "content": [{ "type": "text", "text": "kept" }] }, "status": "completed" } }),
            json!({ "type": "item.completed", "item": { "id": "2", "type": "agent_message", "text": "Done." } }),
            json!({ "type": "turn.completed", "usage": {} }),
        ];
        let gemini = [
            json!({ "type": "message", "role": "user", "content": "..." }),
            json!({ "type": "tool_use", "tool_name": "mcp_plan_save_plan", "tool_id": "1", "parameters": { "a": 1 } }),
            json!({ "type": "tool_result", "tool_id": "1", "status": "success", "output": "kept" }),
            json!({ "type": "message", "role": "assistant", "content": "Do", "delta": true }),
            json!({ "type": "message", "role": "assistant", "content": "ne.", "delta": true }),
            json!({ "type": "result", "status": "success" }),
        ];
        for (ai, lines) in [(Ai::Claude, &claude[..]), (Ai::Codex, &codex[..]), (Ai::Gemini, &gemini[..])] {
            let (all, now) = told(ai, lines);
            let rest: Vec<&str> = all.iter().map(String::as_str).filter(|e| !e.starts_with("Writes") && *e != "Says(\"Do\")").collect();
            assert_eq!(rest, ["Uses(\"save_plan\", Object {\"a\": Number(1)})", "Answered(\"save_plan\", \"kept\")", "Says(\"Done.\")"], "{ai:?}");
            assert_eq!(now.end, Some(Ok(())), "{ai:?}");
        }
        assert_eq!(told(Ai::Claude, &claude[..2]).0[1], "Writes(\"save_plan\", \"{\\\"a\\\":\")");
        assert_eq!(told(Ai::Codex, &[json!({ "type": "turn.failed", "error": { "message": "no" } })]).1.end, Some(Err("no".into())));
        assert_eq!(told(Ai::Gemini, &[json!({ "type": "result", "status": "error", "error": { "message": "no" } })]).1.end, Some(Err("no".into())));
    }

    #[test]
    fn trouble_in_plain_words() {
        assert!(plainly(Ai::Claude, "Invalid API key · Please run /login").contains("Press Sign In"));
        assert!(plainly(Ai::Gemini, "Please set an Auth method").contains("type gemini"));
        assert_eq!(plainly(Ai::Codex, ""), "Codex stopped without saying why.");
        assert!(plainly(Ai::Claude, "You've hit your limit").starts_with("Claude Code says"));
    }
}
