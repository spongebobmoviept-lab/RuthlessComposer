//! The tools of the AI that writes a plan here (`ai.rs`): find drivers, see what one can be joined with, keep the
//! whole plan, change parts of it. That AI starts this program once more with [`FLAG`], and the two talk through a
//! pipe: MCP, one JSON message per line. There is no controller behind these tools, so nothing here can reach one.

use crate::{drivers::txt, example::Here, keep::{self, Shelf}, load, writer::list};
use c4_ctx::{json, Args, AreaError, AreaResult, Ctx, CtxConfig, Value};
use futures_util::future::join_all;
use std::io::{BufRead, Write};

/// `composer --plan-tools [name of the plan]`
pub const FLAG: &str = "--plan-tools";
/// The name the AI knows these tools under.
pub const SERVER: &str = "plan";
/// How many drivers one search answers with.
const HITS: usize = 8;

const TOOLS: &[(&str, &str, &str)] = &[
    ("find_drivers", "Find the driver files of devices. Put everything you look for into one call. Answers for each search with lines: file | name | maker and model | kind | what it can be joined with.",
        r#"{"type":"object","required":["searches"],"properties":{"searches":{"type":"array","items":{"type":"object","properties":{
            "maker":{"type":"string"},"model":{"type":"string","description":"As exact as you have it, like XR-65A95L"},
            "kind":{"type":"string","enum":["light","keypad","controller","touch screen","thermostat","shade","tv","projector","receiver","amplifier","audio switch","video switch","player","streaming service","tuner","cable box","camera","doorbell","lock","alarm","pool","fan","button","intercom"]},
            "words":{"type":"string","description":"Only when there is no maker or model"}}}}}}"#),
    ("look_at_drivers", "What drivers can be joined with (inputs and outputs by name) and their settings. Only needed when a cable or a setting has to be exact.",
        r#"{"type":"object","required":["files"],"properties":{"files":{"type":"array","items":{"type":"string"}}}}"#),
    ("save_plan", "Keep the whole plan. The person sees it at once. Missing drivers are fetched. Answers with what is wrong with it.",
        r#"{"type":"object","required":["plan"],"properties":{"plan":{"type":"object"}}}"#),
    ("change_plan", "Change parts of the plan that is kept, without sending all of it again. `set` holds parts of a plan: a device (same room and name), cable, scene, variable, schedule (same name), script (same note), floor, keypad or room that is already there is replaced by yours as a whole, a new one is added. `remove` holds the names of what goes: devices as \"Room/Name\", scripts by their note, cables as they stand. Answers like save_plan.",
        r#"{"type":"object","properties":{"set":{"type":"object"},"remove":{"type":"object"}}}"#),
];

fn st<'v>(v: &'v Value, k: &str) -> &'v str { v[k].as_str().unwrap_or("").trim() }

/// What a kind is called in a driver.
fn proxies(kind: &str) -> &'static [&'static str] {
    match kind {
        "light" => &["light_v2", "light"], "keypad" => &["keypad_proxy"], "controller" => &["controller"], "touch screen" => &["uidevice"], "thermostat" => &["thermostatV2", "control4_thermostat_proxy"],
        "shade" => &["blind", "blindV2"], "tv" => &["tv"], "projector" => &["projector"], "receiver" => &["receiver"], "amplifier" => &["amplifier"], "audio switch" => &["aswitch", "avswitch"], "video switch" => &["avswitch"],
        "player" => &["media_player", "media_service", "dvd"], "streaming service" => &["media_service"], "tuner" => &["tuner"], "cable box" => &["cable", "satellite"], "camera" => &["camera"], "doorbell" => &["doorstation"], "lock" => &["lock"],
        "alarm" => &["security", "securitypanel"], "pool" => &["pool"], "fan" => &["fan"], "button" => &["uibutton"], "intercom" => &["intercomproxy"], _ => &[],
    }
}

/// The process the AI starts. Ends when the AI does.
pub fn serve(name: Option<String>) -> std::io::Result<()> {
    let ctx = Ctx::new(CtxConfig { target: None, auto_connect: false, ..CtxConfig::from_env() });
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build()?;
    let mut me = Tools { ctx, name: name.filter(|n| !n.trim().is_empty()) };
    for line in std::io::stdin().lock().lines() {
        let Some(answer) = rt.block_on(me.message(&line?)) else { continue };
        let mut out = std::io::stdout().lock();
        writeln!(out, "{answer}")?;
        out.flush()?;
    }
    Ok(())
}

pub struct Tools { pub ctx: Ctx, /** The plan it works on; a new one gets its name when it is first kept. */ pub name: Option<String> }

impl Tools {
    async fn message(&mut self, line: &str) -> Option<String> {
        let m: Value = serde_json::from_str(line).ok()?;
        let (id, p) = (m.get("id").cloned()?, &m["params"]);
        let r = match m["method"].as_str().unwrap_or("") {
            "initialize" => json!({ "protocolVersion": p["protocolVersion"].as_str().unwrap_or("2025-06-18"), "capabilities": { "tools": {} }, "serverInfo": { "name": SERVER, "version": env!("CARGO_PKG_VERSION") } }),
            "ping" => json!({}),
            "tools/list" => json!({ "tools": TOOLS.iter().map(|t| json!({ "name": t.0, "description": t.1, "inputSchema": serde_json::from_str::<Value>(t.2).unwrap_or_default() })).collect::<Vec<_>>() }),
            "tools/call" => {
                let (text, bad) = match self.call(p["name"].as_str().unwrap_or(""), &p["arguments"]).await {
                    Ok(Value::String(t)) => (t, false),
                    Ok(v) => (v.to_string(), false),
                    Err(e) => (e.message, true),
                };
                json!({ "content": [{ "type": "text", "text": text }], "isError": bad })
            }
            _ => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "There is no such request here." } }).to_string()),
        };
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": r }).to_string())
    }

    pub async fn call(&mut self, tool: &str, a: &Value) -> AreaResult {
        match tool {
            "find_drivers" => {
                let all = join_all(list(&a["searches"]).iter().take(80).map(|s| find(&self.ctx, s))).await;
                remember(&self.ctx, all.iter().flat_map(|x| &x.1));
                Ok(all.into_iter().map(|x| x.0).collect::<Vec<_>>().join("\n\n").into())
            }
            "look_at_drivers" => {
                let files: Vec<String> = list(&a["files"]).iter().filter_map(Value::as_str).map(str::to_string).collect();
                fetch(&self.ctx, &files).await?;
                let here = Here::new(&self.ctx).await?;
                Ok(tokio::task::spawn_blocking(move || files.iter().map(|f| facts(&here, f)).collect::<Vec<_>>().join("\n\n")).await.map_err(|e| AreaError::internal(e.to_string()))?.into())
            }
            "save_plan" => self.keep(load::given(&Args::new(json!({ "plan": a["plan"] })))?).await,
            "change_plan" => {
                let name = self.name.clone().ok_or_else(|| AreaError::conflict("There is no plan yet. Send all of it with save_plan first."))?;
                let mut plan = load::plan_of(&self.ctx, &Args::new(json!({ "name": name })))?;
                change(&mut plan, &a["set"], &a["remove"]).map_err(AreaError::bad_request)?;
                self.keep(plan).await
            }
            _ => Err(AreaError::not_found(format!("There is no tool \"{tool}\"."))),
        }
    }

    async fn keep(&mut self, mut plan: Value) -> AreaResult {
        let shelf = Shelf::new(&self.ctx)?;
        plan["c4plan"] = json!(1);
        let was = self.name.as_ref().and_then(|n| load::plan_of(&self.ctx, &Args::new(json!({ "name": n }))).ok());
        crate::blueprint::settle(&mut plan, was.as_ref(), &crate::blueprint::folder(&self.ctx)?);
        let name = match &self.name {
            Some(n) => n.clone(),
            // A new plan never writes over another one.
            None => {
                let first = Shelf::name(&crate::writer::or(&plan, "house", "New House"))?;
                let mut n = first.clone();
                let mut i = 2;
                while n == crate::example::NAME || shelf.get(&n)?.is_some() { n = format!("{first} {i}"); i += 1 }
                n
            }
        };
        crate::hold(&self.ctx, &name, &mut plan).await?;
        shelf.put(&name, &keep::pretty(&plan))?;
        self.name = Some(name.clone());
        let nobody = fetch(&self.ctx, &crate::named(&plan)).await?;
        let r = crate::check(&self.ctx, &Args::new(json!({ "plan": &plan }))).await?;
        let problems = list(&r["problems"]);
        let mut v = json!({ "kept": name, "wrong": problems.len(), "problems": problems, "filled_in_for_you": r["guessed"], "not_known": r["not_known"] });
        // Those are no mistake: the project goes without them until somebody finds one.
        if list(&r["without_a_driver"]).len() > 0 { v["devices_without_a_driver"] = r["without_a_driver"].clone() }
        if was.as_ref().is_none_or(|w| w["blueprints"] != plan["blueprints"]) && !list(&plan["blueprints"]).is_empty() {
            let (plan, dir, work) = (plan.clone(), crate::blueprint::folder(&self.ctx)?, self.ctx.data_dir(crate::KEY)?.join("writing"));
            let shown = tokio::task::spawn_blocking(move || {
                let n = crate::look::Names::new(&plan);
                let full = |d: &str| n.full(d, "").map(str::to_string);
                let gone: Vec<Value> = crate::blueprint::told(&plan, &dir, full).iter().flat_map(|b| list(&b["gone"]).to_vec()).collect();
                (crate::blueprint::show_plan(&plan, &dir, &work, full), gone)
            }).await.map_err(|e| AreaError::internal(e.to_string()))?;
            v["look_at"] = json!(shown.0);
            if !shown.1.is_empty() { v["places_of_no_device"] = json!(shown.1) }
        }
        if !nobody.is_empty() { v["drivers_that_do_not_exist"] = json!(nobody) }
        // For the installers: no mistake of the plan either.
        if list(&r["in_the_ports"]).len() > 0 { v["in_the_ports"] = r["in_the_ports"].clone() }
        if problems.is_empty() { v["next"] = "Everything fits together. Finish with your two or three sentences.".into() }
        if let Some(note) = programming_note(&plan) { v["programming_not_in_file"] = note.into(); }
        Ok(v)
    }
}

/// What `save` and `save_plan` say plainly when the plan carries programming that a saved project
/// file will not hold, so a dealer who opens the file elsewhere is not surprised to find the house
/// without its scripts. The scripts are in the plan only for reading and comparing; a load never
/// writes them back.
pub(crate) fn programming_note(plan: &Value) -> Option<&'static str> {
    plan.get("programming").and_then(|p| p.as_array()).is_some_and(|a| !a.is_empty()).then_some(
        "This project file does NOT contain the house's programming. The scripts are kept in the plan for reading and comparing only; they are not written into the saved .c4p, so the programming stays on the controller.",
    )
}

#[cfg(test)]
mod save_note_tests {
    use super::programming_note;
    use serde_json::json;
    #[test]
    fn the_save_answer_says_a_file_has_no_programming_only_when_the_plan_carries_some() {
        let with = json!({ "house": "H", "programming": [{ "on": "Keypad", "device": 100, "event": 1, "script": [{ "display": "on" }] }] });
        assert!(programming_note(&with).is_some_and(|n| n.contains("does NOT contain the house's programming")));
        assert_eq!(programming_note(&json!({ "house": "H" })), None, "no note when there is no programming");
        assert_eq!(programming_note(&json!({ "house": "H", "programming": [] })), None, "no note for an empty block");
    }
}

/// What was found, for the page: until the files are here, it still knows that this one is a TV by Sony.
fn remember<'v>(ctx: &Ctx, hits: impl Iterator<Item = &'v Value>) {
    let Ok(file) = ctx.data_dir(crate::KEY).map(|d| d.join("writing").join(FOUND)) else { return };
    let mut all = found(ctx);
    for h in hits { all[st(h, "file").to_lowercase()] = json!({ "name": h["name"], "manufacturer": h["manufacturer"], "model": h["model"], "proxies": h["proxies"] }) }
    let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file)).and_then(|()| std::fs::write(&file, all.to_string()));
}
const FOUND: &str = "found.json";
pub fn found(ctx: &Ctx) -> Value {
    let v = ctx.data_dir(crate::KEY).ok().and_then(|d| std::fs::read(d.join("writing").join(FOUND)).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    v.filter(Value::is_object).unwrap_or_else(|| json!({}))
}

/// Brings driver files here that are not. Answers with those nobody has.
async fn fetch(ctx: &Ctx, files: &[String]) -> AreaResult<Vec<String>> {
    let (_, gone) = crate::have(ctx, files).await?;
    let got = join_all(gone.iter().map(|f| c4_area_drivers::online::fetch(ctx, f, None))).await;
    Ok(gone.iter().zip(got).filter(|(_, r)| matches!(r, Ok(None) | Err(_))).map(|(f, _)| f.clone()).collect())
}

// ------------------------------------------------------------------ drivers

/// One search: the model itself, and when nobody made a driver for that, what comes nearest: the maker's drivers of
/// this kind, all others of the maker, or the words alone. Answers with the lines, and with the drivers as found.
async fn find(ctx: &Ctx, s: &Value) -> (String, Vec<Value>) {
    let (maker, model, kind, words) = (st(s, "maker"), st(s, "model"), st(s, "kind"), st(s, "words"));
    let title = [maker, model, words].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    let title = if kind.is_empty() { title } else if title.is_empty() { kind.to_string() } else { format!("{title} ({kind})") };
    let proxy = proxies(kind);
    let same = |h: &Value| !model.is_empty() && plain(&format!("{} {}", st(h, "name"), st(h, "model"))).contains(&plain(model));
    let fits = |h: &Value| proxy.is_empty() || list(&h["proxies"]).iter().filter_map(Value::as_str).any(|p| proxy.contains(&p));
    let mut hits: Vec<Value> = vec![];
    let add = |hits: &mut Vec<Value>, more: Vec<Value>| for h in more { if !hits.iter().any(|x| st(x, "file").eq_ignore_ascii_case(st(&h, "file"))) { hits.push(h) } };
    if !model.is_empty() {
        for q in [json!({ "q": model, "manufacturer": maker }), json!({ "q": format!("{maker} {model}") })] {
            if hits.is_empty() { add(&mut hits, ask(ctx, q, 40).await.into_iter().filter(|h| same(h)).collect()) }
        }
    }
    let exact = !hits.is_empty();
    if !exact {
        let mut near = vec![];
        if !words.is_empty() { near.push(json!({ "q": words, "manufacturer": maker })); near.push(json!({ "q": format!("{maker} {words}"), "proxy": proxy.first() })) }
        if !maker.is_empty() { near.extend([json!({ "manufacturer": maker }), json!({ "q": maker })]) }
        // Without a maker or a word there is only the kind.
        if near.is_empty() { near.extend(proxy.iter().map(|p| json!({ "proxy": p }))) }
        for r in join_all(near.into_iter().map(|q| ask(ctx, q, 120))).await { add(&mut hits, r) }
        let by = plain(maker);
        hits.retain(|h| {
            let who = format!("{} {} {}", st(h, "manufacturer"), st(h, "name"), st(h, "file"));
            // A short name has to be a word of its own: "DSC" is no motorizeDSCreen.
            if by.is_empty() { fits(h) } else if by.len() < 5 { who.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| w == by) } else { plain(&who).contains(&by) }
        });
    }
    // The model itself, the right kind, the most words in common, what is still made today.
    let say = parts(&format!("{model} {words}"));
    let common = |h: &Value| { let has = parts(&format!("{} {} {}", st(h, "name"), st(h, "model"), st(h, "file"))); say.iter().filter(|w| has.contains(w)).count() };
    // What the model itself is a bridge for: a dimmer with a "Zone Link" belongs to the processor with one.
    let ties: Vec<String> = hits.iter().filter(|h| same(h)).flat_map(|h| list(&h["connections"])).filter_map(Value::as_str).filter(|c| behind(c)).map(str::to_string).collect();
    let tied = |h: &Value| list(&h["connections"]).iter().filter_map(Value::as_str).any(|c| ties.iter().any(|t| t == c));
    hits.sort_by_cached_key(|h| (!same(h), !fits(h), !tied(h), std::cmp::Reverse((common(h), st(h, "modified").to_string()))));
    // Drivers with the same connections share a line: often they only differ in the number of the model.
    let mut rows: Vec<(String, Vec<&Value>)> = vec![];
    for h in &hits {
        let kinds: Vec<&str> = list(&h["proxies"]).iter().filter_map(Value::as_str).take(4).collect();
        let ends: Vec<&str> = list(&h["connections"]).iter().filter_map(Value::as_str).filter(|c| !c.contains("MiniApp") && !c.contains("Network")).collect();
        let what = format!("{} | {}", kinds.join(", "), counted(&ends).join(", "));
        match rows.iter_mut().find(|r| r.0 == what && st(r.1[0], "manufacturer") == st(h, "manufacturer") && same(r.1[0]) == same(h)) { Some(r) => r.1.push(h), None => rows.push((what, vec![h])) }
    }
    // The plain one stands first: "Blind" before "Blind Group".
    for r in &mut rows { r.1.sort_by_key(|h| st(h, "file").len()) }
    let hubs = join_all(rows.iter().take(3).map(|r| needs(ctx, r.1[0]))).await;
    let mut out = vec![format!("## {title}")];
    if hits.is_empty() { out.push("Nothing found.".into()) } else if !exact && !model.is_empty() && !hits.iter().any(same) { out.push("Nothing for this model itself. The nearest there is:".into()) }
    for (n, (what, all)) in rows.iter().take(HITS).enumerate() {
        let (h, more) = (all[0], &all[1..]);
        let maker = st(h, "manufacturer");
        out.push(format!("{} | {} | {maker} {} | {what}", st(h, "file"), st(h, "name"), st(h, "model").strip_prefix(maker).unwrap_or(st(h, "model")).trim()));
        let few = more.len() < 5;
        let v: Vec<String> = more.iter().take(24).map(|h| if few { format!("{} ({})", st(h, "file"), st(h, "name")) } else { st(h, "file").to_string() }).collect();
        if !v.is_empty() { out.push(format!("  the same connections: {}{}", v.join(", "), if more.len() > 24 { ", ..." } else { "" })) }
        if let Some(Some(hub)) = hubs.get(n) { out.push(format!("  {hub}")) }
    }
    if rows.len() > HITS { out.push(format!("(and {} more)", rows.len() - HITS)) }
    (out.join("\n"), hits)
}
/// The words of a name, to compare: "RA2 Fan (IP)" is ra2, fan.
fn parts(s: &str) -> Vec<String> { s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(str::to_string).collect() }

/// The library of this computer and the maker's database, together.
async fn ask(ctx: &Ctx, mut q: Value, size: usize) -> Vec<Value> {
    if let Some(o) = q.as_object_mut() { o.retain(|_, v| v.as_str().is_some_and(|t| !t.trim().is_empty())); }
    (q["size"], q["agents"]) = (json!(size), json!(false));
    let mut here = q.clone();
    here["with_file"] = json!(true);
    let (here, online) = tokio::join!(c4_area_drivers::dispatch("search", here, ctx), c4_area_drivers::dispatch("online_search", q, ctx));
    [here, online].into_iter().flatten().flat_map(|r| list(&r["results"]).to_vec()).collect()
}

/// A shade, a dimmer or a keypad of another system only works behind a bridge or a processor, which has a driver of
/// its own. Its connection says so ("Lutron SmartBridge Pro Control").
async fn needs(ctx: &Ctx, h: &Value) -> Option<String> {
    const GIVES: [&str; 9] = ["bridge", "processor", "gateway", "controller", "hub", "repeater", "network", "interface", "panel"];
    let gives = |x: &Value| { let n = format!("{} {} {}", st(x, "name"), st(x, "model"), st(x, "file")).to_lowercase(); GIVES.iter().any(|g| n.contains(g)) && !list(&x["proxies"]).iter().filter_map(Value::as_str).any(standard) };
    if gives(h) { return None }
    let end = list(&h["connections"]).iter().filter_map(Value::as_str).find(|c| behind(c))?;
    let mine = parts(&format!("{end} {}", st(h, "name")));
    let mut hubs: Vec<(usize, Value)> = ask(ctx, json!({ "manufacturer": st(h, "manufacturer") }), 120).await.into_iter()
        .filter(|x| gives(x) && !list(&x["connections"]).is_empty())
        .map(|x| { let theirs = parts(&format!("{} {}", st(&x, "name"), st(&x, "model"))); // The same connection on its side says it best.
            let same = list(&x["connections"]).iter().any(|c| c.as_str() == Some(end));
            (mine.iter().filter(|w| theirs.contains(w)).count() + if same { 10 } else { 0 }, x) }).collect();
    hubs.sort_by_key(|x| std::cmp::Reverse(x.0));
    let mut seen = std::collections::HashSet::new();
    hubs.retain(|(_, x)| seen.insert(st(x, "file").to_lowercase()));
    let best = hubs.first()?.0;
    let v: Vec<String> = hubs.iter().filter(|x| x.0 == best).take(3).map(|(_, x)| format!("{} ({})", st(x, "file"), st(x, "name"))).collect();
    (best > 1).then(|| format!("needs \"{end}\" from: {}", v.join(", or ")))
}
/// A connection that leads to a bridge or a processor, and not to a wire on the wall.
fn behind(c: &str) -> bool {
    let c = c.to_lowercase();
    [" control", " controller", " gateway", " bridge", " processor", "zone link", "group link"].iter().any(|e| c.ends_with(e)) && !["button link", "relay", "ip control", "serial", "volume", "ir "].iter().any(|x| c.contains(x))
}
/// A kind of device every system has, so not a bridge.
fn standard(p: &str) -> bool { ["light", "keypad", "controller", "touch screen", "thermostat", "shade", "tv", "projector", "receiver", "amplifier", "audio switch", "player", "streaming service", "tuner", "cable box", "camera", "doorbell", "lock", "alarm", "pool", "fan", "button", "intercom"].iter().any(|k| proxies(k).contains(&p)) }

/// "HDMI 1, HDMI 2, HDMI 3" is "HDMI 1-3".
fn counted(names: &[&str]) -> Vec<String> {
    let mut v: Vec<(&str, Vec<u32>, &str)> = vec![];
    for n in names {
        let at = n.find(|c: char| c.is_ascii_digit()).unwrap_or(n.len());
        let end = n[at..].find(|c: char| !c.is_ascii_digit()).map_or(n.len(), |e| at + e);
        let Ok(i) = n[at..end].parse::<u32>() else { if !v.iter().any(|x| x.0 == *n) { v.push((n, vec![], "")) } continue };
        match v.iter_mut().find(|x| x.0 == &n[..at] && x.2 == &n[end..] && !x.1.is_empty()) { Some(x) => if !x.1.contains(&i) { x.1.push(i) }, None => v.push((&n[..at], vec![i], &n[end..])) }
    }
    v.into_iter().take(30).map(|(a, n, z)| match n[..] {
        [] => a.to_string(),
        [first, .., last] if last as i64 - first as i64 == n.len() as i64 - 1 => format!("{a}{first}-{last}{z}"),
        _ => format!("{a}{}{z}", n.iter().map(u32::to_string).collect::<Vec<_>>().join("/")),
    }).collect()
}
/// "XR-65A95L" and "xr65a95l" are the same.
fn plain(s: &str) -> String { s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect() }

/// A driver for somebody who draws cables.
fn facts(here: &Here, file: &str) -> String {
    let dr = crate::reader(here);
    let Some(x) = dr.xml(file) else { return format!("## {file}\nThis file does not exist.") };
    let ends = dr.ends(file);
    let side = |takes: bool| {
        let v: Vec<String> = ends.iter().filter(|e| e.takes == takes && !e.name.starts_with("MiniApp")).take(40).map(|e| format!("{} ({})", e.name, e.kinds.join(", "))).collect();
        if v.is_empty() { "none".to_string() } else { v.join("; ") }
    };
    let set: Vec<String> = x.iter("property").filter(|p| txt(p, "readonly") != "true" && !matches!(txt(p, "type"), "LABEL" | "")).take(30).map(|p| {
        let choices: Vec<&str> = p.iter("item").map(|i| i.text_trim()).take(12).collect();
        format!("{} = {}{}", txt(p, "name"), txt(p, "default"), if choices.is_empty() { String::new() } else { format!(" [{}]", choices.join(", ")) })
    }).collect();
    format!("## {file}\nname: {}\noutputs: {}\ninputs: {}\nsettings: {}", txt(&x, "name"), side(false), side(true), if set.is_empty() { "none".into() } else { set.join("; ") })
}

// ------------------------------------------------------------------ changing a plan

/// What makes two things of a plan the same one.
fn who(part: &str, v: &Value) -> String {
    let t = |k: &str| st(v, k).to_lowercase();
    match part {
        "devices" => match v.as_str() { Some(s) => s.trim().to_lowercase(), None => format!("{}/{}", t("room"), t("name")) },
        "cables" => format!("{}>{}", t("from"), t("to")),
        "scripts" => v.as_str().map_or_else(|| t("note"), |s| s.trim().to_lowercase()),
        "wake ups" => v.as_str().map_or_else(|| t("room"), |s| s.trim().to_lowercase()),
        "button screens" if v.is_object() && !v["room"].is_null() => format!("{}/{}", t("room"), t("name")),
        _ => v.as_str().map_or_else(|| t("name"), |s| s.trim().to_lowercase()),
    }
}

/// Parts of a plan over a plan. Lists go by what a thing is called, the rest by its key.
pub fn change(plan: &mut Value, set: &Value, remove: &Value) -> Result<(), String> {
    let mut wrong = vec![];
    for (part, gone) in remove.as_object().into_iter().flatten() {
        let names: Vec<Value> = match gone { Value::Array(a) => a.clone(), v => vec![v.clone()] };
        for g in names {
            let hit = match &mut plan[part.as_str()] {
                Value::Array(all) => { let (n, me) = (all.len(), who(part, &g)); all.retain(|x| who(part, x) != me); all.len() < n }
                Value::Object(all) => g.as_str().is_some_and(|k| all.remove(k).is_some()),
                _ => false,
            };
            if !hit { wrong.push(format!("{part}: there is no {}", g.as_str().map_or_else(|| g.to_string(), str::to_string))) }
        }
    }
    for (part, new) in set.as_object().into_iter().flatten() {
        match (&mut plan[part.as_str()], new) {
            (Value::Array(all), Value::Array(new)) => for n in new {
                let me = who(part, n);
                // Something without a name is always one more.
                let nameless = me.is_empty() || me == "/" || me == ">";
                match all.iter_mut().find(|x| !nameless && who(part, x) == me) { Some(x) if part == "blueprints" && x.is_object() => crate::blueprint::over(x, n), Some(x) => *x = n.clone(), None => all.push(n.clone()) }
            },
            (Value::Object(all), Value::Object(new)) => for (k, v) in new { all.insert(k.clone(), v.clone()); },
            (old, new) => *old = new.clone(),
        }
    }
    if wrong.is_empty() { Ok(()) } else { Err(format!("Nothing was changed. {}", wrong.join("; "))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_connections_in_few_words() {
        assert_eq!(counted(&["TV", "HDMI 1", "HDMI 2", "HDMI 3", "Channel 1 Motion", "Channel 1 Line", "Channel 2 Motion", "Zone 1", "Zone 5", "Output", "Output"]), ["TV", "HDMI 1-3", "Channel 1-2 Motion", "Channel 1 Line", "Zone 1/5", "Output"]);
    }

    #[test]
    fn parts_of_a_plan_go_over_it() {
        let mut p = json!({ "house": "A", "devices": [{ "name": "TV", "room": "Den" }, { "name": "TV", "room": "Bed" }], "cables": [{ "from": "A:1", "to": "B" }], "rooms": { "Den": { "watch": "Den/TV" } }, "scripts": [{ "note": "One" }] });
        change(&mut p, &json!({ "house": "B", "devices": [{ "name": "tv", "room": "Den", "driver": "x.c4z" }, { "name": "Cans", "room": "Den" }], "rooms": { "Bed": { "watch": "Bed/TV" } }, "scripts": [{ "note": "Two" }], "scenes": [{ "name": "S" }] }),
            &json!({ "devices": ["Bed/TV"], "cables": [{ "from": "A:1", "to": "B" }] })).unwrap();
        assert_eq!(p, json!({ "house": "B", "devices": [{ "name": "tv", "room": "Den", "driver": "x.c4z" }, { "name": "Cans", "room": "Den" }], "cables": [], "rooms": { "Den": { "watch": "Den/TV" }, "Bed": { "watch": "Bed/TV" } }, "scripts": [{ "note": "One" }, { "note": "Two" }], "scenes": [{ "name": "S" }] }));
        let e = change(&mut p, &json!({}), &json!({ "devices": ["Hall/Lamp"], "scenes": "Nope" })).unwrap_err();
        assert!(e.contains("Hall/Lamp") && e.contains("Nope"), "{e}");
    }

    #[tokio::test]
    async fn an_ai_keeps_a_plan_and_corrects_it() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Ctx::new(CtxConfig { target: None, auto_connect: false, data_dir: dir.path().into(), ..CtxConfig::default() });
        let mut t = Tools { ctx: ctx.clone(), name: None };
        let ask = |m: &str, p: Value| json!({ "jsonrpc": "2.0", "id": 7, "method": m, "params": p }).to_string();
        let r = t.message(&ask("tools/list", json!({}))).await.unwrap();
        for (name, ..) in TOOLS { assert!(r.contains(&format!("\"{name}\""))) }
        for x in serde_json::from_str::<Value>(&r).unwrap()["result"]["tools"].as_array().unwrap() { assert_eq!(x["inputSchema"]["type"], "object", "{x}") }
        assert!(t.message(&json!({ "method": "notifications/initialized" }).to_string()).await.is_none());

        let mut plan: Value = serde_json::from_str(crate::example::HOUSE).unwrap();
        plan["house"] = "Lake House".into();
        plan["scenes"][0]["lights"] = json!({ "Attic/Lamp": 10 });
        let said = |r: String| -> Value { serde_json::from_str(serde_json::from_str::<Value>(&r).unwrap()["result"]["content"][0]["text"].as_str().unwrap()).unwrap() };
        let r = said(t.message(&ask("tools/call", json!({ "name": "save_plan", "arguments": { "plan": plan } }))).await.unwrap());
        assert!(r["kept"] == "Lake House" && r["wrong"].as_u64() > Some(0) && r["problems"].to_string().contains("Attic/Lamp"), "{r}");
        let mut scene = plan["scenes"][0].clone();
        scene["lights"] = json!({ "Kitchen/Cans": 10 });
        let r = said(t.message(&ask("tools/call", json!({ "name": "change_plan", "arguments": { "set": { "scenes": [scene] } } }))).await.unwrap());
        // A computer without the driver files of Control4 cannot say more than that they are missing.
        if !r["problems"].to_string().contains("not among our driver files") { assert!(r["wrong"] == 0 && r["next"].is_string(), "{r}") }
        // The next plan for a house of this name is another one.
        let mut other = Tools { ctx, name: None };
        assert_eq!(other.keep(plan).await.unwrap()["kept"], "Lake House 2");
    }
}
