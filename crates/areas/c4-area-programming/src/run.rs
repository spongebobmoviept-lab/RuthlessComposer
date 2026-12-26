//! Running: a whole event, or only some lines through a scratch script.

use std::time::Duration;

use c4_ctx::c4_core::Param;
use c4_ctx::{AreaError, AreaResult, Ctx, json};
use once_cell::sync::Lazy;
use tokio::sync::Mutex;

use crate::actions::event_text;
use crate::check::waits;
use crate::edit::{check_event, picked};
use crate::script::{ELSE, Event, IF, Line, WHILE, apply, locate, under};
use crate::{load, read_event, read_script};

/// An event nothing ever sends. The controller runs its script when asked, and forgets the
/// event once it is empty (seen on the sealed controller).
pub const SCRATCH: (i64, i64) = (100_000, 900_001);
/// The scratch script must stay until it is done: taking it away during a Delay ends the run.
const LONGEST: i64 = 30_000;

pub async fn whole(ctx: &Ctx, device: i64, event: i64) -> AreaResult {
    let p = load(ctx).await?;
    check_event(&p, device, event)?;
    let d = ctx.director().await?;
    let (lines, off) = read_event(&d, device, event).await?;
    if lines.is_empty() { return Err(AreaError::bad_request("This event has no script, so there is nothing to execute.")) }
    // Tried on 4.3.0: the controller says yes and runs nothing.
    if off { return Err(AreaError::bad_request("This event is disabled, so the controller would not run its script. Enable the event first.")) }
    d.execute_command(device, event).await?.check()?;
    // The script may have set variables: who reads them next gets the new values.
    ctx.invalidate("programming:vars");
    Ok(json!({
        "device": device, "event": event, "title": event_text(&p, device, event), "sent": true, "tests": lines.iter().any(|l| l.kind == IF),
        "note": "The controller accepted the request to run this script. It does not report back when the script has finished.",
    }))
}

/// A command that restarts, clears or removes something, by its name.
fn heavy(key: &str) -> bool {
    let k = key.to_ascii_uppercase();
    ["REBOOT", "RESTART", "RESET", "FACTORY", "ERASE", "FORMAT", "DELETE", "REMOVE", "CLEAR", "FIRMWARE", "UPDATE_DEVICE", "LEAVE", "UNPAIR", "SHUTDOWN"].iter().any(|w| k.contains(w))
}
/// One command of an item, sent to that item now: what a script would do with this line, without a script. A room is in no
/// way asked, so it works while the room is off or plays something else.
pub async fn press(ctx: &Ctx, device: i64, key: &str, values: c4_ctx::Value, confirm: bool) -> AreaResult {
    if heavy(key) && !confirm { return Err(AreaError::new(409, "needs_confirm", "This one restarts, clears or removes something. Send it again with confirm: true to do it.")) }
    let action = json!({ "device": device, "key": key, "values": values });
    // Volume up is pressed ten times in a row: what the line is does not have to be worked out ten times.
    let line = ctx.cached(&format!("programming:press:{action}"), Duration::from_secs(300), || async {
        let mut p = load(ctx).await?;
        crate::ready_for(ctx, &mut p, &action).await;
        let b = crate::build_from(&p, &action)?;
        if b.kind != 1 || b.device == crate::model::PROGRAMMING_CONTROL || b.xml.is_empty() { return Err(AreaError::bad_request("Only a command of a device can be sent like this, not a condition or a step of a script.")) }
        // The engine for scripts puts the value in; nobody does when it is sent just like that.
        if b.xml.contains("<variable") { return Err(AreaError::bad_request("This one takes its value from a variable, and only a script can do that. Choose a fixed value.")) }
        let text = crate::model::render_display(&b.display, b.device, &p.names);
        Ok((b.device, b.xml, text))
    }).await?;
    let (to, xml, text) = &*line;
    let name = xml.split_once("<command>").and_then(|x| x.1.split_once("</command>")).map_or("", |x| x.0);
    ctx.call(ctx.way_to_send(*to, name).await, &[Param::number("iddevice", *to), Param::raw("data", xml.clone())]).await?;
    ctx.invalidate("programming:vars");
    Ok(json!({ "device": to, "command": name, "text": text, "sent": true }))
}

/// This line and all that comes after it: its own block, then what follows the lines around it.
fn from_here(lines: &[Line], id: i64) -> AreaResult<Vec<Line>> {
    let mut out = Vec::new();
    let mut at = id;
    let mut first = true;
    loop {
        let (up, i) = locate(lines, at, 0).ok_or_else(|| AreaError::not_found("That line is no longer in this script. Read the script again."))?;
        if up != 0 && crate::script::find(lines, up).is_some_and(|l| l.kind == WHILE) { return Err(AreaError::bad_request("This line is inside a loop, and a run cannot start in the middle of one. Start at the While, or run only this line.")) }
        let sib = under(lines, up).unwrap_or(&[]);
        let mut rest = &sib[if first { i } else { i + 1 }..];
        // An Else is only for when its If was not true.
        if rest.first().is_some_and(|l| l.kind == ELSE) { if first { return Err(AreaError::bad_request("A run cannot start at an Else. Start at its If, or at a line inside it.")) } rest = &rest[1..] }
        out.extend(rest.iter().cloned());
        if up == 0 { return Ok(crate::script::without_ids(&out)) }
        (at, first) = (up, false);
    }
}
/// The longest this can take, `None` when a loop makes that unknown.
fn length(lines: &[Line]) -> Option<i64> {
    let mut sum = 0;
    for l in lines.iter().filter(|l| l.enabled) {
        if l.kind == WHILE { return None }
        sum += waits(l) + length(&l.steps)?;
    }
    Some(sum)
}

static ONE: Lazy<Mutex<()>> = Lazy::new(Default::default);

pub async fn part(ctx: &Ctx, device: i64, event: i64, steps: Vec<i64>, from: Option<i64>) -> AreaResult {
    let p = load(ctx).await?;
    check_event(&p, device, event)?;
    let d = ctx.director().await?;
    let all = read_script(&d, device, event).await?;
    let mut lines = match from { Some(id) => from_here(&all, id)?, None if steps.is_empty() => return Err(AreaError::bad_request("Pick the lines to run.")), None => picked(&all, &steps)? };
    // Asked for by hand: a line that is switched off runs too.
    if from.is_none() { for l in &mut lines { l.enabled = true } }
    let long = length(&lines).ok_or_else(|| AreaError::bad_request("There is a loop in these lines, so nobody can say when they are done. Run the whole script instead."))?;
    if long > LONGEST { return Err(AreaError::bad_request(format!("The Delays in these lines take {} seconds together. Up to {} can be run this way; run the whole script instead.", long / 1000, LONGEST / 1000))) }
    let _one = ONE.lock().await;
    let wire = Event { d: &d, device: SCRATCH.0, event: SCRATCH.1 };
    let old = read_script(&d, SCRATCH.0, SCRATCH.1).await?;
    let now = apply(&wire, &old, &lines).await?.now;
    let ran = d.execute_command(SCRATCH.0, SCRATCH.1).await.and_then(|r| r.check());
    // Ifs decide which Delays count, so this waits for all of them, and a moment for the commands.
    tokio::time::sleep(Duration::from_millis(long as u64 + 700 + 20 * now.len() as u64)).await;
    let cleared = apply(&wire, &now, &[]).await;
    ctx.invalidate("programming:vars");
    ran?;
    if let Err(e) = cleared { tracing::warn!("programming: the scratch script could not be taken away: {}", e.message) }
    Ok(json!({ "device": device, "event": event, "title": event_text(&p, device, event), "sent": true, "lines": lines.iter().map(Line::count).sum::<usize>(), "tests": lines.iter().any(|l| l.kind == IF) }))
}

#[cfg(test)]
mod tests {
    /// What restarts or clears something asks for a yes; what a person presses all day does not.
    #[test]
    fn only_the_heavy_ones_ask() {
        for k in ["dw:FACTORY_RESET", "px:REBOOT_DEVICE", "dw:Clear History", "dw:Delete User"] { assert!(super::heavy(k), "{k}") }
        for k in ["px:DOWN", "px:SET_INPUT", "px:PULSE_VOL_UP", "cmd:ON", "dw:Set Eco", "light.set", "px:LOCK"] { assert!(!super::heavy(k), "{k}") }
    }
}
