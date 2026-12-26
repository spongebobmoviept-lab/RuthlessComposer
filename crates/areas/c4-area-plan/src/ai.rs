//! The AI program of the person writes the plan: Claude Code, Codex or Gemini CLI, whichever they picked ([`c4_ai`]). It gets
//! four tools (`tools.rs`) and nothing else of this computer or of a controller. What it writes is read while it comes in,
//! so the house can be seen growing.

use crate::{keep, load, tools, writer::list};
use c4_ai::{Ask, Event, Tools};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const SYSTEM: &str = include_str!("../WRITER.md");
/// Where a plan is asked for: one at a time.
pub const PLACE: &str = "plan";

/// What the run is about, beside what [`c4_ai::follow`] tells of every run.
#[derive(Default)]
struct Run {
    /// The plan it writes. A new one has no name until it is kept the first time.
    name: Option<String>,
    /// The words it writes from, and the names of the files: kept beside the plan as soon as there is one.
    from: Value,
    /// It changes a plan that was there before.
    changes: bool,
    /// The part of the plan that is written already, and how often it grew.
    draft: Option<Value>,
    grows: u64,
}
fn run() -> std::sync::MutexGuard<'static, Run> {
    static CELL: OnceLock<Mutex<Run>> = OnceLock::new();
    CELL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// `ai`: is there one, and what it is doing.
pub fn status(ctx: &Ctx) -> Value {
    let (here, mut v, r) = (c4_ai::current(ctx).ok(), c4_ai::follow(PLACE), run());
    let count = |k: &str| r.draft.as_ref().map_or(0, |d| list(&d[k]).len());
    let rooms = r.draft.as_ref().map_or(0, |d| list(&d["floors"]).iter().map(|f| list(&f["rooms"]).len()).sum::<usize>());
    v["program"] = json!(here.map(|h| h.0.name()));
    (v["name"], v["changes"], v["grows"], v["rooms"], v["devices"]) = (json!(r.name), json!(r.changes), json!(r.grows), json!(rooms), json!(count("devices")));
    v
}
/// The plan as far as it is written.
pub fn draft() -> Option<Value> { if c4_ai::follow(PLACE)["state"] == "running" { run().draft.clone() } else { None } }
pub fn stop() -> Value { json!({ "stopping": c4_ai::stop(PLACE) }) }

/// Keeps what a plan was written from beside it.
fn let_note(ctx: &Ctx, name: &str, from: &Value) -> AreaResult<()> {
    let shelf = crate::keep::Shelf::new(ctx)?;
    let v = if from["more"] == true { crate::keep::joined(shelf.beside(crate::keep::FROM, name), list(&from["files"]), from["text"].as_str().unwrap_or("")) } else { from.clone() };
    shelf.note(crate::keep::FROM, name, &v)
}
pub async fn start(ctx: &Ctx, a: &Args) -> AreaResult {
    c4_ai::current(ctx)?;
    let text = a.opt_str("text")?.unwrap_or("").trim().to_string();
    let old = match a.opt_str("name")?.map(str::trim).filter(|n| !n.is_empty()) { Some(n) => Some((n.to_string(), load::plan_of(ctx, &Args::new(json!({ "name": n })))?)), None => None };
    let work = c4_ai::desk(ctx, PLACE)?;
    let drawings = crate::blueprint::folder(ctx)?;
    let (mut plans, mut names, mut files, mut said) = (vec![], vec![], vec![], text.clone());
    for f in list(a.get("files").unwrap_or(&Value::Null)).iter().filter_map(Value::as_str) {
        let p = c4_area_drivers::workshop::expand_home(f.trim());
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        let kind = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let picture = ["pdf", "png", "jpg", "jpeg", "webp", "gif"].contains(&kind.as_str());
        // A floor plan is kept, and shown page by page with lines to read places from.
        if picture {
            let (dir, from, to, name) = (drawings.clone(), p.clone(), work.clone(), name.clone());
            plans.push(tokio::task::spawn_blocking(move || { let f = crate::blueprint::take(&dir, &from).ok()?; Some(crate::blueprint::show_pages(&dir, f["file"].as_str()?, &name, &to)) }));
        }
        // Its words are kept beside the plan. They reach the AI with the file itself.
        match crate::paper::words(p.clone()).await { Ok(w) => said = format!("{said}\n\n## {name}\n\n{w}"), Err(e) if !picture => return Err(e), Err(_) => said = format!("{said}\n\n{}", crate::keep::no_words(&name)) }
        names.push(name);
        files.push(p);
    }
    if text.is_empty() && files.is_empty() { return Err(AreaError::bad_request("Say what the house should have first.")) }
    if let Some((_, plan)) = &old {
        let (plan, dir, to) = (plan.clone(), drawings, work.clone());
        plans.push(tokio::task::spawn_blocking(move || { let n = crate::look::Names::new(&plan); Some(crate::blueprint::show_plan(&plan, &dir, &to, |d| n.full(d, "").map(str::to_string))) }));
    }
    let mut pictures = vec![];
    for p in plans { pictures.extend(p.await.ok().flatten().unwrap_or_default()) }
    // A change is no proposal, unless papers came with it.
    let from = if old.is_none() { json!({ "files": names, "text": said.trim() }) } else if !names.is_empty() { json!({ "files": names, "text": said.trim(), "more": true }) } else { Value::Null };
    let mut ask = Ask::new(PLACE, if old.is_some() { "changes a plan" } else { "writes a plan" }, &text);
    (ask.system, ask.know, ask.files) = (SYSTEM.into(), know(ctx, &pictures, old.as_ref()).await?, files);
    // The pictures this program made of the drawings.
    ask.seen = std::fs::read_dir(&work)?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    ask.seen.sort();
    let args = std::iter::once(tools::FLAG.to_string()).chain(old.as_ref().map(|o| o.0.clone())).collect();
    ask.tools = Tools::Program { name: tools::SERVER.into(), args, tools: ["find_drivers", "look_at_drivers", "save_plan", "change_plan"].map(String::from).to_vec() };
    { let mut r = run(); *r = Run { from, name: old.as_ref().map(|o| o.0.clone()), changes: old.is_some(), grows: r.grows, ..Run::default() }; }
    let (own, mut now) = (ctx.clone(), Now::default());
    ask.on = Some(Box::new(move |e| now.take(&own, e)));
    c4_ai::start(ctx, ask).await?;
    Ok(status(ctx))
}

/// What an AI has to know to write a plan, apart from what the person says.
async fn know(ctx: &Ctx, pictures: &[String], old: Option<&(String, Value)>) -> AreaResult<String> {
    let lib = c4_area_drivers::library::get(ctx).await?;
    let own: Vec<String> = lib.drivers.iter().filter(|d| d.source == "file" && !d.latest.agent && d.latest.manufacturer.eq_ignore_ascii_case("control4") && !d.latest.proxies.iter().any(|p| p == "media_service"))
        .map(|d| format!("{} | {} | {} | {}", d.latest.file, d.latest.name, d.latest.model, d.latest.proxies.iter().take(3).cloned().collect::<Vec<_>>().join(", "))).collect();
    let mut s = format!("{}\n\n# A made-up house as a plan\n\n{}\n\n# Control4's own drivers\n\nfile | name | model | kind\n{}\n", crate::FORMAT, crate::EXAMPLE, own.join("\n"));
    if !pictures.is_empty() { s += &format!("\n# Pictures with numbered lines\n\nIn the working folder. Open those that are floor plans, all in one go{}.\n\n{}\n", if old.is_some() { ", when the change has to do with where something is" } else { "" }, pictures.join("\n")) }
    if let Some((name, plan)) = old { s += &format!("\n# The plan \"{name}\" as it is now\n\nThe person wants something changed in it. Change only that, with change_plan. Everything else stays as it is.\n\n{}\n", keep::pretty(plan)) }
    Ok(s)
}

/// What it is in the middle of.
#[derive(Default)]
struct Now { looked: Option<Instant>, writes: bool, said: String }

impl Now {
    fn take(&mut self, ctx: &Ctx, e: Event<'_>) -> Option<String> {
        match e {
            Event::Says(t) => { self.said = t.trim().into(); None }
            // Only one of them tells what it is writing before it is through. The others show the house when it is kept.
            Event::Writes("save_plan", json) => {
                let first = !std::mem::replace(&mut self.writes, true);
                if !json.is_empty() && self.looked.is_none_or(|t| t.elapsed() > Duration::from_millis(350)) {
                    self.looked = Some(Instant::now());
                    if let Some(mut plan) = half(json).map(|mut v| v["plan"].take()).filter(Value::is_object) {
                        // The one it is writing right now may not say yet where it is.
                        if let Some(Value::Array(d)) = plan.get_mut("devices") { d.retain(|d| d["room"].is_string() && d["name"].is_string()) }
                        let mut r = run();
                        if r.draft.as_ref() != Some(&plan) { r.draft = Some(plan); r.grows += 1 }
                    }
                }
                first.then(|| "Writes the house down".into())
            }
            Event::Uses(tool, a) => { self.writes = false; does(tool, a) }
            Event::Answered(_, text) => {
                let r = serde_json::from_str::<Value>(text).ok().filter(|r| r["kept"].is_string())?;
                // The drivers it fetched are new to this side.
                ctx.invalidate("drivers:");
                let name = r["kept"].as_str().unwrap_or("").to_string();
                let from = { let mut n = run(); n.name = Some(name.clone()); n.draft = None; n.from.take() };
                if !from.is_null() && let_note(ctx, &name, &from).is_err() { return Some("The proposal could not be kept beside the plan".into()) }
                Some(match r["wrong"].as_u64()? { 0 => "Everything fits together".to_string(), 1 => "One thing to correct".into(), n => format!("{n} things to correct") })
            }
            Event::Ended => run().name.is_none().then(|| format!("It ended without a plan. {}", self.said).trim().to_string()),
            _ => None,
        }
    }
}
/// A tool call in the words of the person. `None`: the usual words are good.
fn does(tool: &str, a: &Value) -> Option<String> {
    let name = |s: &Value| { let j = [&s["maker"], &s["model"], &s["words"]].iter().filter_map(|x| x.as_str()).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" "); if j.is_empty() { s["kind"].as_str().unwrap_or("").to_string() } else { j } };
    Some(match tool {
        "find_drivers" => { let v: Vec<String> = list(&a["searches"]).iter().map(name).collect(); format!("Looks for the drivers of {}{}", v.iter().take(5).cloned().collect::<Vec<_>>().join(", "), if v.len() > 5 { format!(" and {} more", v.len() - 5) } else { String::new() }) }
        "look_at_drivers" => "Looks at what the devices can be joined with".into(),
        "save_plan" => "Fetches the drivers and checks the plan".into(),
        "change_plan" => "Corrects the plan".into(),
        _ => return None,
    })
}

/// As much of a JSON text as is complete: what is still being written is left out, and what is open is closed.
fn half(text: &str) -> Option<Value> {
    let (mut open, mut quoted, mut skip) = (vec![], false, false);
    let mut good: Option<(usize, Vec<char>)> = None;
    for (i, c) in text.char_indices() {
        if skip { skip = false; continue }
        match c {
            '\\' if quoted => skip = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '{' | '[' => { open.push(if c == '{' { '}' } else { ']' }); good = Some((i + 1, open.clone())) }
            '}' | ']' => { open.pop(); good = Some((i + 1, open.clone())) }
            ',' => good = Some((i, open.clone())),
            _ => {}
        }
    }
    let (n, open) = good?;
    serde_json::from_str(&(text[..n].to_string() + &open.iter().rev().collect::<String>())).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_a_plan_is_a_plan() {
        let whole = r#"{"plan":{"house":"A \"B\", {C}","floors":[{"name":"Main","rooms":["Entry","Kitchen"]}],"devices":[{"name":"TV","room":"Kitchen"},{"name":"Cans","room":"Entry"}]}}"#;
        assert_eq!(half(whole).unwrap(), serde_json::from_str::<Value>(whole).unwrap());
        let mut last = 0;
        for n in 1..whole.len() {
            if !whole.is_char_boundary(n) { continue }
            let v = half(&whole[..n]).unwrap_or_else(|| panic!("{}", &whole[..n]));
            let now = list(&v["plan"]["devices"]).len();
            assert!(now >= last);
            last = now;
        }
        assert_eq!(last, 2);
        assert_eq!(half(r#"{"plan":{"house":"A","floors":[{"name":"Main","rooms":["Entry","Kit"#).unwrap()["plan"]["floors"][0]["rooms"], json!(["Entry"]));
        assert!(half("").is_none());
    }
}
