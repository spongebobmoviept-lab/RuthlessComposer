//! Agents: the Scheduler, Advanced Lighting scenes, and a readable summary of all agents.

use super::{canon, director, format_param, handler, name_arg, read_reply, tool, wants_xml, write_reply, Proof};
use crate::model;
use crate::schema::{bool_, int, str_};
use crate::{Out, Server, Tool, ToolResult};
use c4_ctx::c4_core::{decode, unescape, Director, Element, Response, ScheduleEntry};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::collections::HashMap;
use std::time::Duration;

pub(super) fn tools() -> Vec<Tool> {
    let agent = || int("agent_id", "Item id of the Advanced Lighting agent. Default: the agent named 'Advanced Lighting'");
    vec![
        tool!(
            "get_agents",
            "agents",
            Read,
            "Agents as text",
            "The project's agents as readable text: Advanced Lighting scenes (each light's level and fade), Scheduler entries (clock, sunrise or sunset with offset, how often), Timers and Intercom stations, with device names filled in. format json gives the same as structured data.",
            [str_("format", "text (default) or json").default("text").one_of(&["text", "json"])],
            get_agents
        ),
        tool!(
            "get_schedules",
            "agents",
            Read,
            "All schedules",
            "All Scheduler entries: eventid, description, enabled, start (offset 0 clock / 1 sunrise / 2 sunset, offset_minutes, start_date), repeat (frequency 0 once / 1 daily / 2 weekly / 3 monthly / 4 yearly, daymask Sun 1 .. Sat 64). The programming of an entry is event (100100, eventid).",
            [format_param()],
            get_schedules
        ),
        tool!(
            "get_schedule",
            "agents",
            Read,
            "One schedule",
            "One Scheduler entry by its eventid. format xml gives the <entry> to change and hand to modify_schedule.",
            [int("event_id", "The entry's eventid").req(), format_param()],
            get_schedule
        ),
        tool!(
            "add_schedule",
            "agents",
            Write,
            "Add a schedule",
            "Create a Scheduler entry. offset: 0 clock (offset_minutes = minutes after midnight), 1 sunrise, 2 sunset (offset_minutes = minutes before (-) or after (+) the sun). frequency: 0 once, 1 daily, 2 weekly, 3 monthly, 4 yearly. daymask bits: Sun 1, Mon 2, Tue 4, Wed 8, Thu 16, Fri 32, Sat 64 (127 = every day). The entry does nothing until something is programmed on its event (100100, the new eventid). The Scheduler keeps the entry at once; it does not wait for save_project.",
            [
                str_("description", "Name of the entry").req(),
                bool_("enabled", "Whether it fires").default(true),
                int("offset", "0 clock, 1 sunrise, 2 sunset").default(0),
                int("offset_minutes", "Minutes after midnight, or minutes from the sun event").default(720),
                int("frequency", "0 once, 1 daily, 2 weekly, 3 monthly, 4 yearly").default(1),
                int("daymask", "Day bits, 127 = every day").default(127),
                int("rate", "Repeat every N periods").default(1),
                int("start_day", "Start date: day. Before its start date an entry does not run; today when left out"),
                int("start_month", "Start date: month"),
                int("start_year", "Start date: year"),
            ],
            add_schedule
        ),
        tool!(
            "modify_schedule",
            "agents",
            Write,
            "Change a schedule",
            "Replace an existing Scheduler entry. entry_xml is the whole <entry> from get_schedule (format xml) with the changed fields; it must keep its real <eventid>.",
            [str_("entry_xml", "The whole <entry>...</entry> element").req()],
            modify_schedule
        )
        .destructive()
        .idempotent(),
        tool!(
            "delete_schedule",
            "agents",
            Write,
            "Delete a schedule",
            "Delete a Scheduler entry by its eventid. Programming on its event is left without a trigger.",
            [int("event_id", "The entry's eventid").req()],
            delete_schedule
        )
        .destructive()
        .preview(handler!(delete_schedule_preview)),
        tool!(
            "list_scenes",
            "agents",
            Read,
            "Lighting scenes",
            "Advanced Lighting scenes: scene_id, name, is_active, ramp_capable, and the item id of the agent (needed by add_code_item_scene).",
            [agent(), format_param()],
            list_scenes
        ),
        tool!(
            "get_scene",
            "agents",
            Read,
            "One lighting scene",
            "One Advanced Lighting scene's full editable <AdvScene>: name, colors, hold rates, all_members = the lights and their levels. format xml gives the text to change and hand to edit_scene.",
            [int("scene_id", "Scene id").req(), agent(), format_param()],
            get_scene
        ),
        tool!(
            "edit_scene",
            "agents",
            Write,
            "Write a lighting scene",
            "Write an Advanced Lighting scene (EDIT_SCENE with the scene as SCENE_XML). scene_xml is the whole <AdvScene> from get_scene (format xml) with the fields you changed; its <scene_id> selects the scene. The scene is read back afterwards: on some controller versions a bare scene write is accepted and ignored, and then this tool says so instead of claiming success.",
            [str_("scene_xml", "The whole <AdvScene>...</AdvScene> element").req(), agent()],
            edit_scene
        )
        .destructive()
        .idempotent()
        .untested(),
    ]
}

// ---------------------------------------------------------------------------------------
// agents summary

async fn get_agents(s: &Server, a: &Args) -> ToolResult {
    let as_json = match a.str_or("format", "text")?.trim().to_ascii_lowercase().as_str() {
        "text" | "" => false,
        "json" => true,
        other => return Err(AreaError::bad_request(format!("argument 'format' must be text or json, not '{other}'"))),
    };
    let decoded = full_view(s).await?;
    let (agents, names) = (&decoded.agents, &decoded.names);
    if as_json {
        return Ok(Out::Json(json!({ "total": agents.len(), "agents": agents })));
    }
    Ok(Out::Text(format!("# {} agents{}", agents.len(), model::render_agents(agents, names))))
}

/// What only the full item list holds (the Composer view leaves it out): the agents'
/// saved state and the events each driver declares.
pub(super) struct FullView {
    pub agents: Vec<Value>,
    pub names: HashMap<String, String>,
    pub events: HashMap<(String, String), String>,
}

/// The full item list is large (megabytes), so it is read once and kept a moment.
pub(super) async fn full_view(s: &Server) -> AreaResult<std::sync::Arc<FullView>> {
    let d = director(s).await?;
    s.ctx()
        .cached(super::FULL_VIEW_KEY, Duration::from_secs(15), || async move {
            let r = d.get_items(None).await?.check()?;
            Ok(FullView {
                agents: model::decode_agents(&r.root),
                names: decode::items_flat(&r.root)
                    .into_iter()
                    .filter(|i| !i.name.is_empty())
                    .map(|i| (i.id, i.name))
                    .collect(),
                events: model::event_name_map(&r.root),
            })
        })
        .await
}

// ---------------------------------------------------------------------------------------
// scheduler

/// The `<entry>` elements of a Scheduler reply, whether they come as elements or as
/// escaped text.
fn entries_of(r: &Response) -> Vec<Element> {
    let direct: Vec<Element> = r.root.iter("entry").cloned().collect();
    if !direct.is_empty() {
        return direct;
    }
    let text = r.root.text_content();
    if text.contains("<entry") {
        if let Ok(e) = Element::parse(&format!("<x>{}</x>", text.trim())) {
            return e.iter("entry").cloned().collect();
        }
    }
    let twice = unescape(&text);
    if twice.contains("<entry") {
        if let Ok(e) = Element::parse(&format!("<x>{}</x>", twice.trim())) {
            return e.iter("entry").cloned().collect();
        }
    }
    Vec::new()
}

fn entry_id(e: &Element) -> Option<i64> {
    e.child_text("eventid").and_then(|t| t.trim().parse().ok())
}

async fn all_entries(d: &Director) -> AreaResult<Vec<Element>> {
    Ok(entries_of(&d.get_schedules().await?.check()?))
}

/// Every schedule's eventid and description, for wording the Scheduler's events.
pub(super) async fn schedule_names(d: &Director) -> AreaResult<Vec<(String, String)>> {
    Ok(all_entries(d)
        .await?
        .iter()
        .filter_map(|e| Some((entry_id(e)?.to_string(), e.child_text("description")?.trim().to_string())))
        .collect())
}

async fn entry_now(d: &Director, id: i64) -> AreaResult<Option<Element>> {
    Ok(all_entries(d).await?.into_iter().find(|e| entry_id(e) == Some(id)))
}

/// The fields of an entry that say when it fires and what it is called.
fn entry_facts(e: &Element) -> Vec<(&'static str, String)> {
    [
        "description",
        "enabled",
        "start/offset",
        "start/offset_minutes",
        "start/start_date/start_day",
        "start/start_date/start_month",
        "start/start_date/start_year",
        "repeat/frequency",
        "repeat/rate",
        "repeat/daymask",
    ]
    .into_iter()
    .map(|p| (p, e.find_text(p).unwrap_or("").trim().to_string()))
    .collect()
}

async fn get_schedules(s: &Server, a: &Args) -> ToolResult {
    let xml = wants_xml(a)?;
    read_reply(director(s).await?.get_schedules().await?, xml)
}

async fn get_schedule(s: &Server, a: &Args) -> ToolResult {
    let (id, xml) = (a.i64("event_id")?, wants_xml(a)?);
    let r = director(s).await?.get_schedule(id).await?.check()?;
    // A missing entry is answered with an empty <entries/>.
    if !entries_of(&r).iter().any(|e| entry_id(e) == Some(id)) {
        return Err(AreaError::not_found(format!("There is no schedule with eventid {id}.")));
    }
    read_reply(r, xml)
}

async fn add_schedule(s: &Server, a: &Args) -> ToolResult {
    let description = name_arg(a, "description")?;
    use chrono::Datelike;
    let today = chrono::Local::now().date_naive();
    let entry = ScheduleEntry {
        enabled: a.bool_or("enabled", true)?,
        offset: a.i64_or("offset", 0)?,
        offset_minutes: a.i64_or("offset_minutes", 720)?,
        frequency: a.i64_or("frequency", 1)?,
        daymask: a.i64_or("daymask", 127)?,
        rate: a.i64_or("rate", 1)?,
        start_date: (
            a.i64_or("start_day", today.day().into())?,
            a.i64_or("start_month", today.month().into())?,
            a.i64_or("start_year", today.year().into())?,
        ),
        ..ScheduleEntry::new(description)
    };
    let bad = |what: &str| Err(AreaError::bad_request(what.to_string()));
    if !(0..=2).contains(&entry.offset) {
        return bad("argument 'offset' must be 0 (clock), 1 (sunrise) or 2 (sunset)");
    }
    if !(0..=4).contains(&entry.frequency) {
        return bad("argument 'frequency' must be 0 (once), 1 (daily), 2 (weekly), 3 (monthly) or 4 (yearly)");
    }
    if !(1..=127).contains(&entry.daymask) {
        return bad("argument 'daymask' must be 1..127 (Sun 1, Mon 2, Tue 4, Wed 8, Thu 16, Fri 32, Sat 64)");
    }
    let minutes_ok = if entry.offset == 0 {
        (0..1440).contains(&entry.offset_minutes)
    } else {
        (-720..=720).contains(&entry.offset_minutes)
    };
    if !minutes_ok {
        return bad("argument 'offset_minutes' must be 0..1439 for a clock time, or -720..720 around sunrise or sunset");
    }
    let (day, month, year) = entry.start_date;
    if !(1..=31).contains(&day) || !(1..=12).contains(&month) || !(2000..=2100).contains(&year) || entry.rate < 1 {
        return bad("The start date or the rate is out of range.");
    }
    let d = director(s).await?;
    let before: Vec<i64> = all_entries(&d).await?.iter().filter_map(entry_id).collect();
    let r = d.add_schedule(&entry.to_xml()).await?.check()?;
    let now = all_entries(&d).await?;
    let made = now
        .iter()
        .find(|e| entry_id(e).is_some_and(|id| !before.contains(&id)) && e.child_text("description") == Some(description));
    let new_id = made.and_then(entry_id);
    let proof = match new_id {
        Some(id) => Proof::yes(format!("Schedule {id} '{description}' reads back from the Scheduler.")),
        None => Proof::no("The Director accepted the call, but the Scheduler shows no new entry with that description."),
    };
    write_reply(
        &r,
        new_id,
        proof,
        json!({
            "program_on": new_id.map(|id| json!({ "id_device": Director::SCHEDULER_AGENT, "id_event": id })),
            "note": "The Scheduler keeps the entry at once. It fires nothing until a step is programmed on its event.",
        }),
    )
}

async fn modify_schedule(s: &Server, a: &Args) -> ToolResult {
    let xml = a.str("entry_xml")?;
    let sent = Element::parse(xml)
        .map_err(|e| AreaError::bad_request(format!("argument 'entry_xml' is not valid XML: {e}")))?;
    if sent.name != "entry" {
        return Err(AreaError::bad_request("argument 'entry_xml' must be the whole <entry>...</entry> element"));
    }
    let id = entry_id(&sent).filter(|id| *id > 0).ok_or_else(|| {
        AreaError::bad_request("The <entry> must keep its real <eventid> (from get_schedule); 0 or none would create a new entry.")
    })?;
    let d = director(s).await?;
    let before = entry_now(&d, id)
        .await?
        .ok_or_else(|| AreaError::not_found(format!("There is no schedule with eventid {id}.")))?;
    let r = d.modify_schedule(xml).await?.check()?;
    let proof = match entry_now(&d, id).await? {
        None => Proof::no(format!("Schedule {id} cannot be read back after the change.")),
        Some(now) => {
            let (want, got, was) = (entry_facts(&sent), entry_facts(&now), entry_facts(&before));
            // Only the fields the caller sent are compared.
            let differs: Vec<String> = want
                .iter()
                .zip(&got)
                .filter(|((p, w), (_, g))| sent.find(p).is_some() && w != g)
                .map(|((p, w), (_, g))| format!("{p}: asked '{w}', reads '{g}'"))
                .collect();
            if differs.is_empty() {
                Proof::yes(format!("Schedule {id} reads back with the values sent."))
            } else if got == was {
                Proof::no(format!("The Director accepted the call, but schedule {id} did not change ({}).", differs.join("; ")))
            } else {
                Proof::unknown(format!("Schedule {id} changed, but not everything reads back as sent: {}.", differs.join("; ")))
            }
        }
    };
    write_reply(&r, None, proof, json!({ "before": before.to_xml(), "note": "The Scheduler keeps the change at once." }))
}

async fn delete_schedule_preview(s: &Server, a: &Args) -> ToolResult {
    let id = a.i64("event_id")?;
    let e = entry_now(&director(s).await?, id)
        .await?
        .ok_or_else(|| AreaError::not_found(format!("There is no schedule with eventid {id}.")))?;
    Ok(Out::Text(format!(
        "This would delete schedule {id} '{}'. Programming on its event is left without a trigger.",
        e.child_text("description").unwrap_or("")
    )))
}

async fn delete_schedule(s: &Server, a: &Args) -> ToolResult {
    let id = a.i64("event_id")?;
    let d = director(s).await?;
    let before = entry_now(&d, id)
        .await?
        .ok_or_else(|| AreaError::not_found(format!("There is no schedule with eventid {id}.")))?;
    if let Some(mut v) = super::back::through(s, "agents", "schedule_delete", json!({ "event_id": id, "force": true })).await? {
        v["removed"] = json!(before.to_xml());
        return Ok(Out::Json(v));
    }
    let r = d.delete_schedule(id).await?.check()?;
    let proof = match entry_now(&d, id).await? {
        None => Proof::yes(format!("Schedule {id} is gone.")),
        Some(_) => Proof::no(format!("The Director accepted the call, but schedule {id} is still there.")),
    };
    write_reply(&r, None, proof, json!({ "removed": before.to_xml(), "note": "The Scheduler drops the entry at once." }))
}

// ---------------------------------------------------------------------------------------
// advanced lighting

async fn lighting_agent(s: &Server, a: &Args) -> AreaResult<i64> {
    if let Some(id) = a.opt_i64("agent_id")? {
        return Ok(id);
    }
    let items = s.ctx().items().await?;
    items
        .flat
        .iter()
        .find(|i| i.item_type.as_deref() == Some("9") && i.name == "Advanced Lighting")
        .and_then(|i| i.id.parse().ok())
        .ok_or_else(|| {
            AreaError::not_found(
                "This project has no agent named 'Advanced Lighting'. If it was renamed, pass its item id as agent_id (list_items with type agent shows the agents).",
            )
        })
}

fn scene_of(r: &Response) -> Option<Element> {
    if let Some(e) = r.root.iter("AdvScene").next() {
        return Some(e.clone());
    }
    let text = r.root.text_content();
    if text.contains("<AdvScene") {
        return Element::parse(text.trim()).ok().and_then(|e| e.iter("AdvScene").next().cloned());
    }
    None
}

async fn list_scenes(s: &Server, a: &Args) -> ToolResult {
    let (agent, xml) = (lighting_agent(s, a).await?, wants_xml(a)?);
    let r = director(s).await?.get_scene_list(agent).await?.check()?;
    if xml {
        return Ok(Out::Text(r.raw));
    }
    Ok(Out::Json(json!({ "agent_item_id": agent, "scenes": super::body_json(&r) })))
}

async fn get_scene(s: &Server, a: &Args) -> ToolResult {
    let (scene, agent, xml) = (a.i64("scene_id")?, lighting_agent(s, a).await?, wants_xml(a)?);
    let r = director(s).await?.get_scene(agent, scene).await?.check()?;
    if scene_of(&r).is_none() {
        return Err(AreaError::not_found(format!(
            "The Advanced Lighting agent (item {agent}) has no scene {scene}. list_scenes shows the scenes."
        )));
    }
    read_reply(r, xml)
}

async fn edit_scene(s: &Server, a: &Args) -> ToolResult {
    let xml = a.str("scene_xml")?;
    let sent = Element::parse(xml)
        .map_err(|e| AreaError::bad_request(format!("argument 'scene_xml' is not valid XML: {e}")))?;
    if sent.name != "AdvScene" {
        return Err(AreaError::bad_request("argument 'scene_xml' must be the whole <AdvScene>...</AdvScene> element"));
    }
    let scene = sent
        .child_text("scene_id")
        .and_then(|t| t.trim().parse::<i64>().ok())
        .ok_or_else(|| AreaError::bad_request("The <AdvScene> must carry its <scene_id>."))?;
    let agent = lighting_agent(s, a).await?;
    let d = director(s).await?;
    let before = scene_of(&d.get_scene(agent, scene).await?.check()?).ok_or_else(|| {
        AreaError::not_found(format!(
            "The Advanced Lighting agent (item {agent}) has no scene {scene}. This tool changes an existing scene."
        ))
    })?;
    let r = d.edit_scene(agent, xml).await?.check()?;
    let now = scene_of(&d.get_scene(agent, scene).await?.check()?);
    let proof = match now {
        None => Proof::no(format!("Scene {scene} cannot be read back after the write.")),
        Some(now) if canon(&now) == canon(&sent) => Proof::yes(format!("Scene {scene} reads back exactly as sent.")),
        Some(now) if canon(&now) == canon(&before) => Proof::no(format!(
            "The Director accepted the call, but scene {scene} did not change. This controller ignores a bare scene write; the Agents area of the native program (c4_areas, c4_call) edits scenes step by step."
        )),
        Some(_) => Proof::unknown(format!(
            "Scene {scene} changed, but does not read back exactly as sent. Read get_scene and compare the fields you changed."
        )),
    };
    let extra: Value = json!({ "before": before.to_xml(), "note": "The Advanced Lighting agent keeps the scene at once." });
    write_reply(&r, None, proof, extra)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_are_found_as_elements_or_as_escaped_text() {
        let plain = Response::parse(
            r#"<c4soap name="SendToDevice" result="1"><entries><entry><eventid>4</eventid><description>A</description></entry></entries></c4soap>"#.to_string(),
        )
        .unwrap();
        assert_eq!(entries_of(&plain).len(), 1);
        assert_eq!(entry_id(&entries_of(&plain)[0]), Some(4));
        let escaped = Response::parse(
            r#"<c4soap name="SendToDevice" result="1">&lt;entries&gt;&lt;entry&gt;&lt;eventid&gt;9&lt;/eventid&gt;&lt;/entry&gt;&lt;/entries&gt;</c4soap>"#.to_string(),
        )
        .unwrap();
        assert_eq!(entry_id(&entries_of(&escaped)[0]), Some(9));
        let none = Response::parse(r#"<c4soap name="SendToDevice" result="1"/>"#.to_string()).unwrap();
        assert!(entries_of(&none).is_empty());
    }

    #[test]
    fn entry_facts_read_the_fields_that_matter() {
        let e = Element::parse(&ScheduleEntry::new("Morning").to_xml()).unwrap();
        let facts = entry_facts(&e);
        assert!(facts.contains(&("description", "Morning".to_string())));
        assert!(facts.contains(&("start/offset_minutes", "720".to_string())));
        assert!(facts.contains(&("repeat/daymask", "127".to_string())));
    }
}
