//! The versions of each script this program has seen, kept on this computer: what changed when,
//! and a way back that is still there tomorrow.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use c4_ctx::{AreaResult, Ctx, Value, json};

use crate::script::{self, Line};
use crate::{KEY, load, read_script};

const KEEP: usize = 60;

/// One file per event, in a folder per controller.
fn file(ctx: &Ctx, device: i64, event: i64) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let s = ctx.status();
    let who = s["director"]["uuid"].as_str().or(s["host"].as_str())?;
    let mut h = std::hash::DefaultHasher::new();
    who.hash(&mut h);
    let dir = ctx.data_dir(KEY).ok()?.join(format!("{:016x}", h.finish()));
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join(format!("{device}-{event}.json")))
}
fn read(ctx: &Ctx, device: i64, event: i64) -> Vec<Value> {
    file(ctx, device, event).and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn note(ctx: &Ctx, device: i64, event: i64, old: &[Line], now: &[Line], what: &str) {
    let Some(f) = file(ctx, device, event) else { return };
    let mut all = read(ctx, device, event);
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let entry = |at: u64, what: &str, l: &[Line]| json!({ "at": at, "what": what, "mark": script::print(l), "script": script::lines_json(l) });
    if all.last().map(|v| v["mark"].clone()) != Some(json!(script::print(old))) {
        all.push(entry(at.saturating_sub(1), if all.is_empty() { "as it was before the first change here" } else { "changed by somebody else, or in another program" }, old));
    }
    all.push(entry(at, what, now));
    if all.len() > KEEP { all.drain(..all.len() - KEEP); }
    let tmp = f.with_extension("tmp");
    if let Err(e) = std::fs::write(&tmp, serde_json::to_vec(&all).unwrap_or_default()).and_then(|_| std::fs::rename(&tmp, &f)) { tracing::warn!("programming: the history of a script could not be saved: {e}") }
}

/// The last change, when the script still is as it was left then.
pub fn last(ctx: &Ctx, device: i64, event: i64, now: &[Line]) -> Value {
    let Some(v) = read(ctx, device, event).pop() else { return Value::Null };
    if v["mark"] == json!(script::print(now)) { json!({ "at": v["at"], "what": v["what"] }) } else { json!({ "at": v["at"], "what": v["what"], "changed_since": true }) }
}

pub async fn op(ctx: &Ctx, device: i64, event: i64) -> AreaResult {
    let p = load(ctx).await?;
    let now = script::print(&read_script(&ctx.director().await?, device, event).await?);
    let versions: Vec<Value> = read(ctx, device, event)
        .into_iter()
        .rev()
        .filter_map(|v| {
            let lines = script::lines_from_json(&v["script"]).ok()?;
            let mut text = Vec::new();
            crate::model::script_text(&lines, &p.names, 0, &mut text);
            Some(json!({ "at": v["at"], "what": v["what"], "mark": v["mark"], "now": v["mark"] == json!(now), "step_count": lines.iter().map(Line::count).sum::<usize>(), "text": text.join("\n"), "script": v["script"] }))
        })
        .collect();
    Ok(json!({ "device": device, "event": event, "mark": now, "versions": versions }))
}
