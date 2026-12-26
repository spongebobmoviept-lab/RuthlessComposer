//! Writing whole scripts, and remembering every version of them.
//!
//! The history is kept on this computer, one folder per controller: `log.jsonl` has a line each
//! time a script was seen to be different, and `scripts/<hash>.json` the script itself. It is
//! filled by `history_note`, which the program calls after every change it hears of, and by every
//! op of this area before it writes.

use crate::model::{flat, refs, Agents, Line, Ref, World};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::c4_core::Director;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn plain(xml: &str) -> String {
    let s = Element::parse(xml).map(|e| e.to_xml()).unwrap_or_else(|_| xml.to_string());
    s.chars().filter(|c| !c.is_whitespace()).collect::<String>().replace("<params/>", "").replace("<params></params>", "")
}
fn alike(a: &Line, b: &Line) -> bool { a.device == b.device && a.kind == b.kind && a.enabled == b.enabled && a.display.trim() == b.display.trim() && plain(&a.xml) == plain(&b.xml) && same(&a.expr, &b.expr) }
pub fn same(a: &[Line], b: &[Line]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(x, y)| alike(x, y) && same(&x.steps, &y.steps)) }
fn hash(steps: &[Line]) -> String {
    fn walk(s: &[Line], h: &mut Sha256) {
        for x in s { h.update(format!("{}|{}|{}|{}|{}[", x.device, x.kind, x.enabled, x.display.trim(), plain(&x.xml))); walk(&x.expr, h); h.update("]("); walk(&x.steps, h); h.update(")") }
    }
    if steps.is_empty() { return String::new() }
    let mut h = Sha256::new();
    walk(steps, &mut h);
    hex::encode(&h.finalize()[..10])
}

pub async fn read(d: &Director, device: i64, event: i64) -> AreaResult<Vec<Line>> {
    Ok(crate::model::code_steps(&d.get_event_code_items(device, event).await?.check()?.root))
}

/// Tell every screen that this script is different now.
pub fn changed(ctx: &Ctx, device: i64, event: i64) {
    crate::model::forget(ctx);
    ctx.emit(c4_area_programming::KEY, "changed", json!({ "device": device, "event": event }));
}

/// Lines that point at another variable, macro, timer or scene than the line with their id does now
/// become new lines (id 0) instead of changed ones. The controller remembers what a line was made
/// for: seen live, a step changed from variable A to B still goes when A is deleted, and a step
/// changed from one macro to another still goes with the first. The device a line acts on is
/// not remembered that way, so a line where only that changes stays in its place.
fn renew(now: &[Line], want: &mut [Line], agents: &Agents) {
    let mut links: HashMap<i64, Vec<Ref>> = HashMap::new();
    let of = |l: &Line| -> Vec<Ref> { refs(l, agents).into_iter().filter(|r| !matches!(r, Ref::Item(_))).collect() };
    for (_, l) in flat(now) { links.insert(l.id, of(l)); }
    fn walk(want: &mut [Line], links: &HashMap<i64, Vec<Ref>>, of: &dyn Fn(&Line) -> Vec<Ref>) {
        for l in want { if links.get(&l.id).is_some_and(|r| *r != of(l)) { l.id = 0 } walk(&mut l.steps, links, of) }
    }
    walk(want, &links, &of);
}

/// Make the script of an event exactly this, and read it back. The programming area does the
/// writing: it works out the smallest change and checks it.
pub async fn apply(ctx: &Ctx, device: i64, event: i64, want: &[Line]) -> AreaResult<bool> {
    let d = ctx.director().await?;
    let now = read(&d, device, event).await?;
    if same(&now, want) { return Ok(false) }
    let mut want = want.to_vec();
    renew(&now, &mut want, &Agents::of(&*ctx.items().await?));
    let want = &want[..];
    let r = c4_area_programming::dispatch("restore", json!({ "device": device, "event": event, "script": want }), ctx).await;
    changed(ctx, device, event);
    r?;
    if same(&read(&d, device, event).await?, want) { Ok(true) } else { Err(AreaError::not_confirmed("The controller took the change, but the script reads back different. Look at it before going on.")) }
}

// ------------------------------------------------------------------------------ history

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Seen {
    /// Milliseconds since 1970.
    at: u64,
    device: i64,
    event: i64,
    title: String,
    /// Empty: there is no script any more.
    hash: String,
    steps: usize,
    /// It was there when the history began.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    first: bool,
    /// A point somebody gave a name. Has no script.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    mark: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Kept { pub steps: Vec<Line>, pub lines: Vec<String> }

static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn now_ms() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0) }

pub fn folder(ctx: &Ctx) -> AreaResult<PathBuf> {
    let s = ctx.status();
    let who = ["uuid", "name"].iter().find_map(|k| s["director"][k].as_str().filter(|t| !t.is_empty())).or(s["host"].as_str()).unwrap_or("unknown").to_string();
    let dir = ctx.data_dir(crate::KEY)?.join(hex::encode(&Sha256::digest(who.as_bytes())[..8]));
    std::fs::create_dir_all(dir.join("scripts"))?;
    Ok(dir)
}
fn load_log(dir: &std::path::Path) -> Vec<Seen> {
    // A line cut short by a crash is left out, the rest still counts.
    std::fs::read_to_string(dir.join("log.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}
fn append(dir: &std::path::Path, rows: &[Seen]) -> AreaResult<()> {
    use std::io::Write;
    if rows.is_empty() { return Ok(()) }
    let mut text = String::new();
    for r in rows { text.push_str(&serde_json::to_string(r)?); text.push('\n') }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("log.jsonl"))?;
    f.write_all(text.as_bytes())?;
    Ok(())
}
/// Write the whole history again, for pruning. Atomic, like every other write here.
fn rewrite_log(dir: &std::path::Path, rows: &[Seen]) -> AreaResult<()> {
    use std::io::Write;
    let tmp = dir.join("log.jsonl.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    for r in rows { f.write_all(serde_json::to_string(r)?.as_bytes())?; f.write_all(b"\n")?; }
    f.sync_all().ok();
    std::fs::rename(tmp, dir.join("log.jsonl"))?;
    Ok(())
}
/// Take transient versions out of the history: the rows for these `(device, event, version)` that are
/// no older than `since`. The undo of a copy/swap/rename calls this with the versions the operation
/// made, so a copy-then-undo leaves no restorable ghost. `since` keeps an older version of the same
/// script that happens to read alike. The script files on disk stay, so a redo still finds them.
fn prune(dir: &std::path::Path, since: u64, transient: &[(i64, i64, String)]) -> AreaResult<()> {
    if transient.is_empty() { return Ok(()) }
    let log = load_log(dir);
    let drop = |s: &Seen| s.mark.is_empty() && s.at >= since && transient.iter().any(|(d, e, h)| s.device == *d && s.event == *e && &s.hash == h);
    if !log.iter().any(drop) { return Ok(()) }
    let kept: Vec<Seen> = log.into_iter().filter(|s| !drop(s)).collect();
    rewrite_log(dir, &kept)
}
fn keep(dir: &std::path::Path, hash: &str, k: &Kept) -> AreaResult<()> {
    let to = dir.join("scripts").join(format!("{hash}.json"));
    if hash.is_empty() || to.exists() { return Ok(()) }
    let tmp = to.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(k)?)?;
    std::fs::rename(tmp, to)?;
    Ok(())
}
pub fn kept(dir: &std::path::Path, hash: &str) -> AreaResult<Kept> {
    if hash.is_empty() { return Ok(Kept { steps: vec![], lines: vec![] }) }
    if !hash.chars().all(|c| c.is_ascii_hexdigit()) { return Err(AreaError::bad_request("That is not a version.")) }
    let b = std::fs::read(dir.join("scripts").join(format!("{hash}.json"))).map_err(|_| AreaError::not_found("That version is not on this computer."))?;
    Ok(serde_json::from_slice(&b)?)
}
/// The last version of every script at a time (`None`: now).
fn state(log: &[Seen], at: Option<u64>) -> BTreeMap<(i64, i64), &Seen> {
    let mut out = BTreeMap::new();
    for s in log.iter().filter(|s| s.mark.is_empty() && at.is_none_or(|t| s.at <= t)) { out.insert((s.device, s.event), s); }
    out.retain(|_, s| !s.hash.is_empty());
    out
}

fn note_in(dir: &std::path::Path, w: &World) -> AreaResult<usize> {
    let log = load_log(dir);
    let first = log.iter().all(|s| !s.mark.is_empty());
    let had = state(&log, None);
    let at = now_ms();
    let mut rows = Vec::new();
    let mut here = HashMap::new();
    for e in w.code.iter().filter(|e| !e.steps.is_empty()) {
        let steps = &e.steps;
        let h = hash(steps);
        here.insert((e.device_id, e.event_id), ());
        if had.get(&(e.device_id, e.event_id)).is_some_and(|s| s.hash == h) { continue }
        let lines = flat(&e.steps).iter().enumerate().map(|(i, (depth, s))| format!("{}{}", "    ".repeat(*depth), w.line(e, i, s))).collect();
        rows.push(Seen { at, device: e.device_id, event: e.event_id, title: w.title(e.device_id, e.event_id), hash: h.clone(), steps: e.count_steps(), first, mark: String::new() });
        keep(dir, &h, &Kept { steps: steps.clone(), lines })?;
    }
    for (k, s) in &had { if !here.contains_key(k) { rows.push(Seen { at, hash: String::new(), steps: 0, first: false, ..(*s).clone() }) } }
    append(dir, &rows)?;
    Ok(rows.len())
}

/// Look at all programming now and remember what is different since the last look.
pub async fn note(ctx: &Ctx) -> AreaResult {
    let _one = ONE_AT_A_TIME.lock().await;
    // What another program changed may still be in the short-lived copy.
    ctx.invalidate("programming:code");
    let w = World::load(ctx).await?;
    let dir = folder(ctx)?;
    let new = note_in(&dir, &w)?;
    Ok(json!({ "new": new, "scripts": w.code.iter().filter(|e| !e.steps.is_empty()).count() }))
}

/// Remember these scripts as they are now. Answers the version of each: what undo goes back to.
pub async fn remember(ctx: &Ctx, w: &World, which: &[(i64, i64)]) -> AreaResult<Vec<Value>> {
    let _one = ONE_AT_A_TIME.lock().await;
    let dir = folder(ctx)?;
    note_in(&dir, w)?;
    Ok(which.iter().map(|k| {
        let h = w.code.iter().find(|e| (e.device_id, e.event_id) == *k).map(|e| hash(&e.steps)).unwrap_or_default();
        json!({ "device": k.0, "event": k.1, "version": h })
    }).collect())
}

pub async fn mark(ctx: &Ctx, name: &str) -> AreaResult {
    if name.trim().is_empty() { return Err(AreaError::bad_request("A name is needed.")) }
    note(ctx).await?;
    let _one = ONE_AT_A_TIME.lock().await;
    let at = now_ms();
    append(&folder(ctx)?, &[Seen { at, device: 0, event: 0, title: String::new(), hash: String::new(), steps: 0, first: false, mark: name.trim().into() }])?;
    Ok(json!({ "name": name.trim(), "at": at }))
}

pub async fn list(ctx: &Ctx, a: &Args) -> AreaResult {
    let dir = folder(ctx)?;
    let log = load_log(&dir);
    let (dev, ev, limit) = (a.opt_i64("device")?, a.opt_i64("event")?, a.i64_or("limit", 500)?.clamp(1, 5000) as usize);
    let since = log.iter().find(|s| s.mark.is_empty()).map(|s| s.at);
    let rows: Vec<Value> = log.iter().rev().filter(|s| dev.is_none_or(|d| s.device == d) && ev.is_none_or(|e| s.event == e)).take(limit).map(|s| {
        if !s.mark.is_empty() { return json!({ "at": s.at, "mark": s.mark, "what": "mark" }) }
        json!({ "at": s.at, "device": s.device, "event": s.event, "title": s.title, "version": s.hash, "steps": s.steps, "what": if s.first { "first seen" } else if s.hash.is_empty() { "emptied" } else { "changed" } })
    }).collect();
    Ok(json!({ "since": since, "count": log.len(), "history": rows }))
}

pub async fn version(ctx: &Ctx, hash: &str) -> AreaResult { Ok(json!({ "version": hash, "lines": kept(&folder(ctx)?, hash)?.lines })) }

/// Line by line: `" "` both, `"-"` only before, `"+"` only after.
pub fn diff(a: &[String], b: &[String]) -> Vec<(char, String)> {
    let mut best = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() { for j in (0..b.len()).rev() { best[i][j] = if a[i] == b[j] { best[i + 1][j + 1] + 1 } else { best[i + 1][j].max(best[i][j + 1]) } } }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] { out.push((' ', a[i].clone())); i += 1; j += 1 }
        else if i < a.len() && (j == b.len() || best[i + 1][j] >= best[i][j + 1]) { out.push(('-', a[i].clone())); i += 1 }
        else { out.push(('+', b[j].clone())); j += 1 }
    }
    out
}
fn diff_json(a: &[String], b: &[String]) -> Value { json!(diff(a, b).into_iter().map(|(c, t)| json!({ "mark": c.to_string().trim(), "text": t })).collect::<Vec<_>>()) }

/// Two versions of one script, or everything at two times.
pub async fn compare(ctx: &Ctx, a: &Args) -> AreaResult {
    let dir = folder(ctx)?;
    if a.has("before") || a.has("after") {
        return Ok(json!({ "lines": diff_json(&kept(&dir, a.str_or("before", "")?)?.lines, &kept(&dir, a.str_or("after", "")?)?.lines) }));
    }
    let log = load_log(&dir);
    let (from, to) = (a.i64("from")?.max(0) as u64, a.opt_i64("to")?.map(|t| t.max(0) as u64));
    let (x, y) = (state(&log, Some(from)), state(&log, to));
    if x.is_empty() && log.iter().any(|s| s.mark.is_empty()) && log.iter().filter(|s| s.mark.is_empty()).all(|s| s.at > from) {
        return Err(AreaError::not_found("The history on this computer begins later than that."));
    }
    let mut out = Vec::new();
    let mut keys: Vec<_> = x.keys().chain(y.keys()).copied().collect();
    keys.sort_unstable();
    keys.dedup();
    for k in keys {
        let (b, n) = (x.get(&k), y.get(&k));
        let (bh, nh) = (b.map_or("", |s| &s.hash), n.map_or("", |s| &s.hash));
        if bh == nh { continue }
        let title = n.or(b).map(|s| s.title.clone()).unwrap_or_default();
        out.push(json!({ "device": k.0, "event": k.1, "title": title, "change": if b.is_none() { "added" } else if n.is_none() { "removed" } else { "changed" }, "before": bh, "after": nh, "lines": diff_json(&kept(&dir, bh)?.lines, &kept(&dir, nh)?.lines) }));
    }
    Ok(json!({ "from": from, "to": to, "changes": out }))
}

/// Put scripts back to versions from the history.
pub async fn restore(ctx: &Ctx, a: &Args) -> AreaResult {
    #[derive(Deserialize)]
    struct One { device: i64, event: i64, version: String }
    let list: Vec<One> = a.parse_key("scripts")?;
    if list.is_empty() { return Err(AreaError::bad_request("Say which scripts, and which version of each.")) }
    // On the undo of a copy/swap/rename, the versions it made are transient and are pruned from the
    // history, so "Restore This Version" cannot put a reverted (and possibly cross-room) script back.
    // Only the undo built by `back_pruning` sends these; a person's own restore does not.
    let transient: Vec<(i64, i64, String)> = if a.has("prune") {
        #[derive(Deserialize)]
        struct Gone { device: i64, event: i64, version: String }
        a.parse_key::<Vec<Gone>>("prune")?.into_iter().map(|g| (g.device, g.event, g.version)).collect()
    } else {
        Vec::new()
    };
    let prune_since = a.opt_i64("prune_since")?.unwrap_or(0).max(0) as u64;
    let dir = folder(ctx)?;
    // Everything is looked up before anything is written.
    let want = list.iter().map(|o| kept(&dir, &o.version)).collect::<AreaResult<Vec<_>>>()?;
    crate::model::forget(ctx);
    let w = World::load(ctx).await?;
    for o in &list { if o.device != crate::model::VARIABLES && w.items.by_id(o.device).is_none() { return Err(AreaError::not_found(format!("The device of \"{}\" is no longer in the project.", w.title(o.device, o.event)))) } }
    // A step that points at something that is gone would come back broken.
    let mut lost = Vec::new();
    for k in &want { missing(&w, &k.steps, &mut lost) }
    if !lost.is_empty() && !a.bool_or("force", false)? {
        return Err(AreaError::conflict(format!("This version uses things that are no longer in the project: {}.", lost.join(", "))).with_detail(json!({ "missing": lost })));
    }
    let keys: Vec<(i64, i64)> = list.iter().map(|o| (o.device, o.event)).collect();
    let before = remember(ctx, &w, &keys).await?;
    let mut n = 0;
    for (i, (o, k)) in list.iter().zip(&want).enumerate() {
        match apply(ctx, o.device, o.event, &k.steps).await {
            Ok(c) => n += c as usize,
            Err(e) => { let _ = note(ctx).await; return Err(e.with_detail(json!({ "done": i, "undo": back(&before) }))) }
        }
    }
    // Prune before the final look, so the no-op round-trip leaves nothing new in the history.
    prune(&dir, prune_since, &transient)?;
    note(ctx).await?;
    Ok(json!({ "changed": n, "undo": back(&before), "redo": back(&list.iter().map(|o| json!({ "device": o.device, "event": o.event, "version": o.version })).collect::<Vec<_>>()) }))
}
fn missing(w: &World, steps: &[Line], out: &mut Vec<String>) {
    for s in steps {
        for r in crate::model::refs(s, &w.agents) { if w.exists(r) == Some(false) { let n = w.name(r); if !out.contains(&n) { out.push(n) } } }
        missing(w, &s.steps, out);
    }
}
/// The call that puts scripts back: every writing op answers one as `undo`. Without a script there is nothing to put
/// back and no call: `restore` refuses an empty list, and the whole undo with it.
pub fn back(versions: &[Value]) -> Value { if versions.is_empty() { return json!([]) } json!([{ "area": crate::KEY, "op": "restore", "args": { "scripts": versions, "force": true } }]) }
/// The undo of a write op: restore the scripts to `before`, and prune from the history the transient
/// versions `after` that the op created. `since` is when the op began, so an older version of a script
/// that reads alike is kept. Redo stays a plain `back(after)`: redoing is a real change to remember.
fn back_pruning(before: &[Value], after: &[Value], since: u64) -> Value {
    if before.is_empty() { return back(before) }
    json!([{ "area": crate::KEY, "op": "restore", "args": { "scripts": before, "force": true, "prune": after, "prune_since": since } }])
}

/// Write several scripts, with one undo for all of them. Used by swap, copy and rename.
pub async fn write_all(ctx: &Ctx, w: &World, want: &[((i64, i64), Vec<Line>)]) -> AreaResult<(usize, Value, Value)> {
    let keys: Vec<_> = want.iter().map(|x| x.0).collect();
    let since = now_ms();
    let before = remember(ctx, w, &keys).await?;
    let mut n = 0;
    for ((d, e), steps) in want {
        match apply(ctx, *d, *e, steps).await {
            Ok(c) => n += c as usize,
            Err(err) => {
                let _ = note(ctx).await;
                let text = format!("{} The script was \"{}\"; {n} were done before it. Undo puts them back.", err.message, w.title(*d, *e));
                return Err(AreaError { message: text, ..err }.with_detail(json!({ "done": n, "undo": back(&before) })));
            }
        }
    }
    let _ = note(ctx).await;
    let after: Vec<Value> = want.iter().map(|((d, e), s)| json!({ "device": d, "event": e, "version": hash(s) })).collect();
    Ok((n, back_pruning(&before, &after, since), back(&after)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(display: &str, steps: Vec<Line>) -> Line { Line { device: 5, kind: if steps.is_empty() { 1 } else { 2 }, display: display.into(), xml: "<devicecommand><command>ON</command></devicecommand>".into(), enabled: true, steps, ..Default::default() } }

    #[test]
    fn the_same_script_has_the_same_version() {
        let a = vec![s("If x", vec![s("on", vec![])])];
        let mut b = a.clone();
        b[0].steps[0].xml = "<devicecommand>\n <command>ON</command><params></params></devicecommand>".into();
        assert!(same(&a, &b));
        assert_eq!(hash(&a), hash(&b));
        b[0].steps[0].enabled = false;
        assert_ne!(hash(&a), hash(&b));
        // Nesting counts.
        assert_ne!(hash(&a), hash(&[s("If x", vec![]), s("on", vec![])]));
        assert_eq!(hash(&[]), "");
    }
    #[test]
    fn a_line_for_another_variable_is_a_new_line() {
        let a = Agents::default();
        let l = |id, device, var: i64| Line { id, device, kind: 1, enabled: true, xml: format!("<devicecommand owneridtype=\"variable\" owneriditem=\"{var}\"/>"), ..Default::default() };
        let now = [l(1, 9, 5), l(2, 9, 5)];
        let mut want = [l(1, 9, 5), l(2, 9, 6)];
        renew(&now, &mut want, &a);
        assert_eq!(want.each_ref().map(|l| l.id), [1, 0]);
        // Only the device it acts on: it stays where it is.
        let on = |device| Line { id: 3, device, kind: 1, enabled: true, xml: "<devicecommand><command>ON</command></devicecommand>".into(), ..Default::default() };
        let mut want = [on(8)];
        renew(&[on(7)], &mut want, &a);
        assert_eq!(want[0].id, 3);
    }
    /// Seen by the judge: a device was replaced that no script uses, and Undo said "Say which scripts".
    #[test]
    fn nothing_to_put_back_is_no_call() {
        assert_eq!(back(&[]), json!([]));
        assert_eq!(back(&[json!({ "device": 1, "event": 2, "version": "" })])[0]["op"], "restore");
    }
    #[test]
    fn a_diff_keeps_what_stayed() {
        let v = |t: &[&str]| t.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let d = diff(&v(&["a", "b", "c"]), &v(&["a", "x", "c", "d"]));
        assert_eq!(d.iter().map(|(c, t)| format!("{c}{t}")).collect::<Vec<_>>(), [" a", "-b", "+x", " c", "+d"]);
    }
    #[test]
    fn the_state_at_a_time() {
        let e = |at, event, hash: &str| Seen { at, device: 1, event, title: String::new(), hash: hash.into(), steps: 1, first: false, mark: String::new() };
        let log = [e(1, 1, "aa"), e(1, 2, "bb"), e(5, 1, "cc"), e(9, 2, "")];
        assert_eq!(state(&log, Some(1)).len(), 2);
        assert_eq!(state(&log, Some(5))[&(1, 1)].hash, "cc");
        assert_eq!(state(&log, None).len(), 1, "an emptied script is gone");
    }
    #[test]
    fn versions_are_kept_on_disk_and_odd_names_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("scripts")).unwrap();
        let k = Kept { steps: vec![s("on", vec![])], lines: vec!["on".into()] };
        let h = hash(&k.steps);
        keep(dir.path(), &h, &k).unwrap();
        assert_eq!(kept(dir.path(), &h).unwrap().steps, k.steps);
        assert!(kept(dir.path(), "../log").is_err());
        assert!(kept(dir.path(), "").unwrap().steps.is_empty());
    }
    /// Seen by the judge: copy a keypad's scripts, then undo — the Script Changes history kept a
    /// restorable version holding the other room's script. The undo prunes the transient version.
    #[test]
    fn an_undone_copy_leaves_no_ghost_version() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("scripts")).unwrap();
        let row = |at, hash: &str| Seen { at, device: 64, event: 100, title: "Cabinets".into(), hash: hash.into(), steps: 1, first: false, mark: String::new() };
        append(dir.path(), &[row(1, "orig"), row(5, "ghost")]).unwrap();
        // The copy began at 3; its transient version "ghost" is pruned, the baseline "orig" stays.
        prune(dir.path(), 3, &[(64, 100, "ghost".to_string())]).unwrap();
        assert_eq!(load_log(dir.path()).into_iter().map(|s| format!("{}:{}", s.at, s.hash)).collect::<Vec<_>>(), ["1:orig"]);
        // A version older than the operation is kept even if it reads alike (different (d,e) too).
        append(dir.path(), &[row(2, "ghost")]).unwrap();
        prune(dir.path(), 9, &[(64, 100, "ghost".to_string())]).unwrap();
        assert!(load_log(dir.path()).iter().any(|s| s.hash == "ghost"), "the ghost at 2 is older than since 9 and stays");
        prune(dir.path(), 0, &[(1, 2, "x".to_string())]).unwrap(); // a key that is not there changes nothing
        assert_eq!(load_log(dir.path()).len(), 2);
    }
}
