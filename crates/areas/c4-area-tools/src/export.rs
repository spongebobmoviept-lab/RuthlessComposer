//! `history_export`: what the History agent recorded, as a table to open in a spreadsheet.
//!
//! The reading itself is `agents/history_query` (proven, F11). The controller hands out no more than so many events for
//! one search (its own setting, 2000 from the factory): when a search ends, the next one begins where it stopped.
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

/// No file with more lines than a spreadsheet opens.
const MOST: usize = 200_000;
const PAGE: i64 = 1000;

/// A search from the newest event back to `from`: `ask(to, offset)` gives one page. Answers the events, the newest first,
/// and whether some are missing. `full`: how many one search holds.
async fn all<F: std::future::Future<Output = AreaResult>>(to: i64, full: usize, ask: impl Fn(i64, i64) -> F) -> AreaResult<(Vec<Value>, bool)> {
    let (mut out, mut to): (Vec<Value>, i64) = (vec![], to);
    let time = |e: &Value| e["time"].as_i64().unwrap_or(0);
    loop {
        let (mut found, mut offset) = (vec![], 0);
        loop {
            let v = ask(to, offset).await?;
            let page = v["events"].as_array().cloned().unwrap_or_default();
            let next = v["next_offset"].as_i64().unwrap_or(0);
            let end = page.is_empty() || v["more"] != true || next <= offset;
            found.extend(page);
            offset = next;
            if end || out.len() + found.len() >= MOST { break }
        }
        let Some(oldest) = found.iter().map(time).min() else { return Ok((out, false)) };
        // The last second of the search before is read again as a whole: its events are here once more.
        let again = out.iter().rev().take_while(|e| time(e) == to).count();
        // More within one second than one search holds: there is no smaller step, so the rest of that second is lost.
        let lost = oldest >= to && found.len() >= full;
        if !out.is_empty() && found.len() <= again { return Ok((out, lost)) }
        if !out.is_empty() { out.truncate(out.len() - again) }
        out.extend(found);
        if out.len() >= MOST { out.truncate(MOST); return Ok((out, true)) }
        if oldest >= to { return Ok((out, lost)) }
        to = oldest;
    }
}
fn cell(v: &Value) -> String {
    let t = match v { Value::Null => String::new(), Value::String(s) => s.clone(), v => v.to_string() };
    // A text that begins like a formula stays a text in a spreadsheet.
    let t = if t.starts_with(['=', '+', '-', '@']) { format!("'{t}") } else { t };
    if t.contains([',', '"', '\n', '\r']) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t }
}
fn table(events: &[Value]) -> String {
    let when = |t: i64| chrono::DateTime::from_timestamp(t, 0).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default();
    // The mark at the beginning tells a spreadsheet that letters like \u{fc} are written the usual way.
    let mut t = "\u{feff}Time,Severity,Device,Name when it happened,Experience,Device Type,Event,Description\r\n".to_string();
    for e in events {
        t += &when(e["time"].as_i64().unwrap_or(0));
        for k in ["severity", "device", "name", "category", "subcategory", "event", "about"] { t += ","; t += &cell(&e[k]) }
        t += "\r\n";
    }
    t
}
/// `history_export`
pub async fn run(ctx: &Ctx, a: &Args) -> AreaResult {
    let to = a.i64_or("to", chrono::Local::now().timestamp())?;
    let from = a.i64("from")?;
    if to <= from { return Err(AreaError::bad_request("The end is before the beginning.")) }
    let severity = a.opt_str("severity")?.map(str::to_string);
    let full = c4_area_agents::dispatch("history", json!({}), ctx).await?["max_result_set_size"].as_u64().unwrap_or(2000) as usize;
    let (events, cut) = all(to, full, |to, offset| {
        let q = json!({ "from": from, "to": to, "severity": severity, "limit": PAGE, "offset": offset });
        // The last second alone is no span of time.
        async move { if to <= from { Ok(json!({ "events": [] })) } else { c4_area_agents::dispatch("history_query", q, ctx).await } }
    }).await?;
    if events.is_empty() { return Ok(json!({ "count": 0, "file": null, "note": "Nothing was recorded in this time, so no file was made." })) }
    let text = table(&events);
    let day = |t: i64| chrono::DateTime::from_timestamp(t, 0).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()).unwrap_or_default();
    let v = crate::report::save_new(&format!("History {} to {}.csv", day(from), day(to)), &text)?;
    Ok(json!({ "count": events.len(), "file": v["file"], "note": if cut { "There is more: choose a shorter time for the rest." } else { "" } }))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A History agent that hands out at most `most` events for one search.
    async fn search(times: Vec<i64>, most: usize) -> (Vec<i64>, bool) {
        let all_of = std::sync::Arc::new(times);
        let (e, cut) = all(1000, most, |to, offset| {
            let a = all_of.clone();
            async move {
                let fit: Vec<i64> = a.iter().copied().filter(|t| *t <= to).take(most).collect();
                let page: Vec<Value> = fit.iter().skip(offset as usize).take(3).map(|t| json!({ "time": t })).collect();
                let next = offset + page.len() as i64;
                Ok(json!({ "more": (next as usize) < fit.len(), "next_offset": next, "events": page }))
            }
        }).await.unwrap();
        (e.iter().map(|e| e["time"].as_i64().unwrap()).collect(), cut)
    }
    #[tokio::test]
    async fn every_event_once_even_where_one_search_does_not_hold_them_all() {
        let t = vec![900, 800, 800, 800, 700, 600, 600, 500, 400, 400];
        for most in [100, 4, 5, 7] { assert_eq!(search(t.clone(), most).await, (t.clone(), false), "{most} for one search") }
        assert_eq!(search(vec![], 5).await, (vec![], false));
        // More within one second than one search holds: said, not hidden.
        assert!(search(vec![800, 800, 800, 800], 2).await.1);
    }
    #[test]
    fn a_table_a_spreadsheet_reads() {
        let t = table(&[json!({ "time": 0, "severity": "Info", "device": "Den, left", "about": "said \"hi\"", "event": "=1+1" })]);
        assert!(t.starts_with('\u{feff}') && t.contains(",Info,\"Den, left\",,,,'=1+1,\"said \"\"hi\"\"\"\r\n"), "{t}");
    }
}
