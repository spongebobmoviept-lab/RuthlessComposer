//! Programming that plays an entry of a media list or a playlist: Composer's room line "Select Media".
//!
//! Such a line holds the number of the entry (`mediaid`, with its `type`), not its name. The controller gives every entry
//! that is added a new number and ignores one that is sent along (tried on a sealed 4.3.0, 2026-12-24: `<id>` in `info`),
//! so an entry that Undo brings back is another one for the script, and the line then plays nothing. So the question
//! before a delete can name the scripts ([`played`]), and Undo gives their lines the new number ([`follow`]).

use crate::store::KINDS;
use c4_area_programming as programming;
use c4_ctx::c4_core::Element;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};
use std::collections::HashMap;

/// What a line plays: the controller's type word and the number.
pub type Number = (String, i64);

/// What the command of a script line plays, if it is one that plays an entry.
fn plays(xml: &str) -> Option<Number> {
    if !xml.contains("_MEDIA") {
        return None;
    }
    let e = Element::parse(xml).ok()?;
    if e.name != "devicecommand" || !matches!(e.child_text("command")?.trim(), "SELECT_AUDIO_MEDIA" | "SELECT_VIDEO_MEDIA") {
        return None;
    }
    let get = |name: &str| {
        let p = e.child("params")?.children_named("param").find(|p| p.child_text("name").is_some_and(|n| n.trim().eq_ignore_ascii_case(name)))?;
        p.child("value")?.child_text("static").map(|t| t.trim().to_string())
    };
    Some((get("type")?, get("mediaid")?.parse().ok()?))
}

/// What the room is told for an entry of this type: channels and movies are watched, everything else is listened to.
fn command(wire: &str) -> &'static str {
    if matches!(wire, "BROADCAST_VIDEO" | "MOVIE") {
        "SELECT_VIDEO_MEDIA"
    } else {
        "SELECT_AUDIO_MEDIA"
    }
}

/// `text` between `open` and `close`, looked for after `after`, replaced. The rest stays letter for letter.
fn put(xml: &str, after: &str, open: &str, close: &str, text: &str) -> Option<String> {
    let low = xml.to_ascii_lowercase();
    let start = low.find(after)?;
    let from = start + low[start..].find(open)? + open.len();
    let to = from + low[from..].find(close)?;
    Some(format!("{}{text}{}", &xml[..from], &xml[to..]))
}

/// The same command with the new number, and with the new type when the entry has another one now (a channel that became
/// a station); everything else in it stays letter for letter.
fn renumbered(xml: &str, now: &HashMap<Number, Number>) -> Option<String> {
    let was = plays(xml)?;
    let (wire, id) = now.get(&was)?;
    let xml = put(xml, "<name>mediaid</name>", "<static>", "</static>", &id.to_string())?;
    if *wire == was.0 {
        return Some(xml);
    }
    let xml = put(&xml, "<name>type</name>", "<static>", "</static>", wire)?;
    put(&xml, "<command>", "<command>", "</command>", command(wire))
}

/// The lines of a script (as the programming area gives them) with the new numbers. Answers how many were changed.
fn change(lines: &mut [Value], now: &HashMap<Number, Number>) -> usize {
    let mut n = 0;
    for l in lines {
        if let Some(xml) = l["xml"].as_str().and_then(|x| renumbered(x, now)) {
            l["xml"] = json!(xml);
            n += 1;
        }
        if let Some(inside) = l.get_mut("steps").and_then(Value::as_array_mut) {
            n += change(inside, now);
        }
    }
    n
}

/// Every script that plays something: its device and event, and what its lines play.
fn scripts(all: &Element) -> Vec<((i64, i64), Vec<Number>)> {
    let int = |e: &Element, k: &str| e.child_text(k).and_then(|t| t.trim().parse::<i64>().ok());
    all.iter("event")
        .filter_map(|e| {
            let of: Vec<Number> = e.iter("cmdcond").filter_map(|c| plays(&c.inner_xml())).collect();
            Some(((int(e, "deviceid")?, int(e, "eventid")?), of)).filter(|x| !x.1.is_empty())
        })
        .collect()
}

async fn read(ctx: &Ctx) -> AreaResult<Vec<((i64, i64), Vec<Number>)>> {
    Ok(scripts(&ctx.director().await?.get_code_items().await?.check()?.root))
}

/// "Entry: When the room turns off".
fn title(e: &Value) -> String {
    let text = |k: &str| e[k].as_str().unwrap_or("").to_string();
    match (text("device_name"), text("title")) {
        (d, t) if d.is_empty() => t,
        (d, t) => format!("{d}: {t}"),
    }
}

/// Op `media_played`: which entries and playlists a script plays, and which scripts these are.
pub async fn played(ctx: &Ctx) -> AreaResult {
    let found = read(ctx).await?;
    if found.is_empty() {
        return Ok(json!({ "played": [] }));
    }
    let all = Box::pin(programming::dispatch("all", json!({}), ctx)).await?;
    let events = all["events"].as_array().cloned().unwrap_or_default();
    let mut out: Vec<Value> = Vec::new();
    for ((device, event), of) in found {
        let name = events.iter().find(|e| e["device"] == device && e["event"] == event).map_or_else(|| "a script".to_string(), title);
        for (wire, id) in of {
            let kind = KINDS.iter().find(|k| k.wire == wire).map_or_else(|| wire.to_lowercase(), |k| k.key.to_string());
            let at = out.iter().position(|o| o["id"] == id && o["kind"] == kind.as_str()).unwrap_or_else(|| {
                out.push(json!({ "kind": kind, "id": id, "lines": 0, "scripts": [] }));
                out.len() - 1
            });
            let row = &mut out[at];
            row["lines"] = json!(row["lines"].as_i64().unwrap_or(0) + 1);
            if let Some(l) = row["scripts"].as_array_mut().filter(|l| !l.iter().any(|s| *s == name.as_str())) {
                l.push(json!(name));
            }
        }
    }
    Ok(json!({ "played": out }))
}

/// Entries came back with other numbers: every script line that played one of them plays it again. `now`: the number each
/// has now, by its type and the one it had. Answers how many lines were changed. When a script could not be changed the
/// others get their old lines back, so that the same call once more starts from the same numbers: a number that is free
/// again can be given to the next entry, and a line that was changed already would then be changed to a wrong one.
pub async fn follow(ctx: &Ctx, now: &HashMap<Number, i64>) -> AreaResult<usize> {
    follow_as(ctx, &now.iter().map(|((wire, old), new)| ((wire.clone(), *old), (wire.clone(), *new))).collect()).await
}

/// The same when an entry also has another type now.
pub async fn follow_as(ctx: &Ctx, now: &HashMap<Number, Number>) -> AreaResult<usize> {
    if now.is_empty() {
        return Ok(0);
    }
    let (mut n, mut left, mut back) = (0, Vec::new(), Vec::new());
    for ((device, event), of) in read(ctx).await? {
        if !of.iter().any(|o| now.contains_key(o)) {
            continue;
        }
        let script = Box::pin(programming::dispatch("script", json!({ "device": device, "event": event }), ctx)).await?;
        let mut lines = script["lines"].as_array().cloned().unwrap_or_default();
        let changed = change(&mut lines, now);
        let args = json!({ "device": device, "event": event, "script": lines, "expect": script["mark"] });
        match Box::pin(programming::dispatch("restore", args, ctx)).await {
            Ok(r) => {
                n += changed;
                back.push(r["undo"][0]["args"].clone());
            }
            Err(e) => {
                tracing::warn!(device, event, error = %e.message, "a script still plays the old number of a media entry");
                left.push(title(&script));
            }
        }
    }
    if left.is_empty() {
        return Ok(n);
    }
    for args in back.into_iter().filter(|a| a.is_object()) {
        if let Err(e) = Box::pin(programming::dispatch("restore", args, ctx)).await {
            tracing::warn!(error = %e.message, "a script did not get its old line back");
        }
    }
    Err(AreaError::not_confirmed(format!("It is in the list, but the scripts that played it do not play it yet, because this one could not be changed: {}. Try it once more, or choose it again in Programming.", left.join(", "))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: &str, id: i64) -> String {
        format!("<devicecommand><command>SELECT_AUDIO_MEDIA</command><params><param><name>deselect</name><value type=\"BOOL\"><static>8</static></value></param><param><name>mediaid</name><value type=\"INT\"><static>{id}</static></value></param><param><name>type</name><value type=\"STRING\"><static>{kind}</static></value></param></params></devicecommand>")
    }
    fn now() -> HashMap<Number, Number> {
        HashMap::from([(("BROADCAST_AUDIO".to_string(), 8), ("BROADCAST_AUDIO".to_string(), 13))])
    }

    #[test]
    fn a_line_follows_an_entry_that_became_a_channel() {
        let to = HashMap::from([(("BROADCAST_AUDIO".to_string(), 8), ("BROADCAST_VIDEO".to_string(), 13))]);
        let new = renumbered(&line("BROADCAST_AUDIO", 8), &to).unwrap();
        assert_eq!(new, line("BROADCAST_VIDEO", 13).replace("SELECT_AUDIO_MEDIA", "SELECT_VIDEO_MEDIA"), "it is watched now, not listened to");
        let back = HashMap::from([(("BROADCAST_VIDEO".to_string(), 13), ("BROADCAST_AUDIO".to_string(), 21))]);
        assert_eq!(renumbered(&new, &back).unwrap(), line("BROADCAST_AUDIO", 21), "undone");
        assert_eq!(command("ALBUM"), "SELECT_AUDIO_MEDIA");
    }

    #[test]
    fn a_line_that_plays_an_entry_gets_its_new_number() {
        assert_eq!(plays(&line("BROADCAST_AUDIO", 8)), Some(("BROADCAST_AUDIO".into(), 8)));
        assert_eq!(renumbered(&line("BROADCAST_AUDIO", 8), &now()), Some(line("BROADCAST_AUDIO", 13)), "only the number of the entry, not the other 8");
        assert_eq!(renumbered(&line("ALBUM", 8), &now()), None, "an album is numbered apart");
        assert_eq!(renumbered(&line("BROADCAST_AUDIO", 9), &now()), None);
        assert_eq!(plays("<devicecommand><command>ROOM_OFF</command></devicecommand>"), None);
        assert_eq!(plays(""), None);
    }

    #[test]
    fn lines_inside_an_if_are_found_too() {
        let mut l = vec![json!({ "id": 1, "type": 2, "xml": "<deviceconditional/>", "steps": [{ "id": 2, "type": 1, "xml": line("BROADCAST_AUDIO", 8) }] }), json!({ "id": 3, "type": 5 })];
        assert_eq!(change(&mut l, &now()), 1);
        assert_eq!(l[0]["steps"][0]["xml"], line("BROADCAST_AUDIO", 13));
        let all = format!("<event_mgr><event><deviceid>14</deviceid><eventid>1</eventid><codeitem><id>0</id><cmdcond/><subitems><codeitem><id>1</id><cmdcond>{}</cmdcond></codeitem></subitems></codeitem></event><event><deviceid>15</deviceid><eventid>2</eventid><codeitem><cmdcond/></codeitem></event></event_mgr>", line("PLAYLIST", 4));
        assert_eq!(scripts(&Element::parse(&all).unwrap()), [((14, 1), vec![("PLAYLIST".to_string(), 4)])]);
    }
}
