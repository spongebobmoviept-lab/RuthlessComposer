//! The shared old-id -> new-id remap engine for captured programming.
//!
//! A plan that was made with `from_house`/`from_file` carries its programming under `programming`
//! (each event's script, line for line) and a `programming names` block (every id the scripts use,
//! with the name it had in the house it came from). This module takes that captured programming and
//! works out what each id becomes in ANOTHER project, matching by NAME — a device by its name and
//! driver, a project variable by its name, a lighting scene by its name — exactly the way
//! `programming/paste` moves a script between projects. It is the piece the write-back op and the
//! Undo "put the house back" step both drive.
//!
//! THE HONESTY RULE. Every captured step is accounted for: it is either written (each id it uses was
//! matched with confidence) or it is put in `not_mapped` with a plain-words reason, and never both,
//! never neither. A step is left out — not guessed — when an id it uses has no sure match in the
//! target, when a part number is not in the matched device, and above all when it uses a driver's
//! own variable, whose number cannot be trusted across projects (the mapping-safety rule). The
//! caller shows `not_mapped` to the person; nothing is silently remapped and nothing is silently
//! dropped. `captured_steps == written_steps + not_mapped_steps` holds for every call.

use std::sync::Arc;
use std::time::SystemTime;

use c4_ctx::c4_core::decode;
use c4_ctx::c4_core::Response;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{AreaResult, Items, Value, json};

use crate::actions::{AgentData, Declared, Proj};
use crate::model::Names;
use crate::paste;
use crate::script::{self, Line};

/// One captured event, with its script remapped into the target project (the steps that could not
/// be mapped have been taken out and listed in [`Remap::not_mapped`]).
pub struct MappedEvent {
    /// The owner the event belongs to, as a NEW id in the target (its old id remapped by name).
    pub device: i64,
    /// The event number (a driver's event numbers are the same in every project, so it is kept).
    pub event: i64,
    /// The whole event was switched off (Composer: Disable Event).
    pub off: bool,
    /// How many steps of this event were written.
    pub written: usize,
    /// The script, ids stripped, every reference pointing at the target's own items.
    pub(crate) lines: Vec<Line>,
}

impl MappedEvent {
    /// The remapped script as the Director's `<codeitem>` XML, each codeitem numbered so it has its
    /// own id. This is what a writer puts inside the event's shell in a project's `event_mgr`.
    pub fn script_xml(&self) -> String {
        let mut lines = self.lines.clone();
        let mut n = 0;
        fn number(lines: &mut [Line], n: &mut i64) {
            for l in lines.iter_mut() {
                *n += 1;
                l.id = *n;
                number(&mut l.expr, n);
                number(&mut l.steps, n);
            }
        }
        number(&mut lines, &mut n);
        lines.iter().map(Line::to_xml).collect()
    }
}

/// Something a captured step used that could not be mapped into the target, so the step was left out.
pub struct NotMapped {
    /// Where it is: the event it was in, as a sentence.
    pub at: String,
    /// What was missing, and why it is left rather than guessed, in plain words.
    pub reason: String,
    /// How many steps were left out for this reason.
    pub steps: usize,
}

/// The result of remapping a plan's captured programming into a target project.
pub struct Remap {
    /// The events, each with its script remapped (mappable steps only).
    pub events: Vec<MappedEvent>,
    /// Every step that could not be mapped, with the reason it was left out.
    pub not_mapped: Vec<NotMapped>,
    /// How many of the ids the scripts use were matched by name in the target.
    pub names_mapped: usize,
    /// Total steps written across all events.
    pub written_steps: usize,
    /// Total steps in the captured programming (written + left out).
    pub captured_steps: usize,
}

/// Build a `Proj` for programming to be mapped INTO, from a saved project's XML (a `.c4p`'s
/// `project.xml`, already parsed). No controller: the devices, their drivers, the project
/// variables and the lighting scenes are read straight from the file. Agent entry lists a file
/// does not spell out (timers, macros) stay empty, so a script that uses one of those is reported
/// as not-mapped rather than pointed at a guess.
pub fn proj_from_project(root: &Element) -> Proj {
    let flat = decode::items_flat(root);
    let tree = decode::item_tree(root);
    // A placeholder reply: the remap path reads the decoded items and names, never this field.
    let response = Response::parse("<c4soap></c4soap>".to_string()).expect("an empty c4soap parses");
    let items = Arc::new(Items { response, flat, tree, fetched_at: SystemTime::now() });
    let vars = decode::variables(root);
    let scenes = lighting_scenes(root);
    let agents = AgentData { scenes, ..AgentData::default() };
    let names = Names::new(&items, &vars, &agents.scenes);
    let decl = Arc::new(Declared::from_items(root));
    Proj {
        items,
        decl,
        vars: Arc::new(vars),
        agents: Arc::new(agents),
        code: Arc::new(vec![]),
        names,
        setups: Default::default(),
        media: Default::default(),
        media_at: 0,
        volumes: Default::default(),
    }
}

/// The lighting scenes (id, name) a saved project holds, from the Advanced Lighting agent's stored
/// state. Best effort: an unexpected shape just yields fewer scenes, and the scripts that use the
/// missing ones are reported as not-mapped.
fn lighting_scenes(root: &Element) -> Vec<(i64, String)> {
    let mut out = vec![];
    for item in root.iter("item").filter(|i| i.child_text("type").map(str::trim) == Some("9")) {
        let is_lighting = i_file(item) == "control4_agent_adv_lighting.c4i";
        if !is_lighting {
            continue;
        }
        for s in item.iter("AdvScene") {
            if let (Some(id), Some(name)) = (
                s.child_text("id").or_else(|| s.attr("id")).and_then(|t| t.trim().parse().ok()),
                s.child_text("name").or_else(|| s.attr("name")).map(|t| t.trim().to_string()),
            ) {
                if !name.is_empty() {
                    out.push((id, name));
                }
            }
        }
    }
    out
}
fn i_file(item: &Element) -> String {
    item.child("itemdata")
        .and_then(|d| d.child_text("config_data_file"))
        .map(|t| t.trim().to_string())
        .unwrap_or_default()
}

/// Remap a plan's captured programming into `target`.
///
/// - `names`: the plan's `programming names` block (key -> object, as `from_house` writes it).
/// - `programs`: the plan's `programming` array (each `{ on, device, event, script, off? }`).
///
/// See the module note for the honesty rule this upholds.
pub fn remap(target: &Proj, names: &Value, programs: &[Value]) -> AreaResult<Remap> {
    let mut out = Remap { events: vec![], not_mapped: vec![], names_mapped: 0, written_steps: 0, captured_steps: 0 };
    let mut mapped_keys = std::collections::BTreeSet::new();
    for ev in programs {
        let on = ev.get("on").and_then(Value::as_str).unwrap_or("an event").to_string();
        let device = ev.get("device").and_then(Value::as_i64).unwrap_or(0);
        let event = ev.get("event").and_then(Value::as_i64).unwrap_or(0);
        let off = ev.get("off").and_then(Value::as_bool).unwrap_or(false);
        let script = ev.get("script").cloned().unwrap_or(Value::Array(vec![]));
        let lines = script::lines_from_json(&script)?;
        let captured = lines.iter().map(Line::count).sum::<usize>();
        out.captured_steps += captured;

        // The event's own owner must be found by name too, or there is nowhere to put the script.
        let xml = paste::names_xml(names, &lines);

        // First pass: what does not fit the target? Build a "leave it out" map for each, so the
        // second pass drops exactly those steps instead of refusing the whole event.
        let first = paste::plan(target, "__captured__", &xml, &Value::Null)?;
        let owner = owner_new(target, names, device);
        if owner.is_none() {
            out.not_mapped.push(NotMapped {
                at: on.clone(),
                reason: format!("the event's owner (\"{}\") is not in this project, so its script has nowhere to go", owner_name(names, device, &on)),
                steps: captured,
            });
            continue;
        }
        let mut leave = serde_json::Map::new();
        for m in &first.missing {
            let key = m.get("key").and_then(Value::as_str).unwrap_or("").to_string();
            leave.insert(key.clone(), json!("-"));
            out.not_mapped.push(NotMapped {
                at: on.clone(),
                reason: reason_for(m, names),
                steps: 0, // filled below from the real drop count
            });
        }
        let planned = if leave.is_empty() {
            first
        } else {
            paste::plan(target, "__captured__", &xml, &Value::Object(leave.clone()))?
        };
        // Count what each use maps to, for names_mapped and for the owner.
        for (k, _) in names.as_object().into_iter().flatten() {
            if !leave.contains_key(k) {
                mapped_keys.insert(k.clone());
            }
        }
        let got = paste::apply(target, planned);
        let written = got.iter().map(Line::count).sum::<usize>();
        let dropped = captured.saturating_sub(written);
        // Attribute the dropped steps to the reasons we recorded for this event.
        if !leave.is_empty() {
            let recorded = out.not_mapped.len();
            let mine = leave.len().max(1);
            // Spread the dropped-step count across this event's reasons (they share the same event).
            let base = dropped / mine;
            let extra = dropped % mine;
            for (i, nm) in out.not_mapped[recorded - leave.len()..recorded].iter_mut().enumerate() {
                nm.steps = base + usize::from(i < extra);
            }
        }
        out.written_steps += written;
        out.events.push(MappedEvent { device: owner.unwrap(), event, off, lines: got, written });
    }
    out.names_mapped = mapped_keys.len();
    debug_assert_eq!(
        out.captured_steps,
        out.written_steps + out.not_mapped.iter().map(|n| n.steps).sum::<usize>(),
        "every captured step must be written or listed, never both, never neither"
    );
    Ok(out)
}

/// The new owner id for a captured event, found by the owner's name in the target. Returns the
/// same id when it is already there (same project — Undo), or a device of the same name in a
/// different one; `None` when the target has no such owner.
fn owner_new(target: &Proj, names: &Value, device: i64) -> Option<i64> {
    if target.items.by_id(device).is_some() || device == crate::model::VARIABLES_AGENT {
        return Some(device);
    }
    let want = names
        .get(format!("item:{device}"))
        .and_then(|v| v.get("name"))
        .and_then(Value::as_str)?;
    target
        .items
        .all()
        .into_iter()
        .find(|n| matches!(n.item_type, 6..=9) && target.names.device_path(n.id) == want)
        .map(|n| n.id)
}
fn owner_name(names: &Value, device: i64, on: &str) -> String {
    names
        .get(format!("item:{device}"))
        .and_then(|v| v.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| on.to_string())
}

/// A plain-words reason a reference was left rather than guessed.
fn reason_for(missing: &Value, names: &Value) -> String {
    let key = missing.get("key").and_then(Value::as_str).unwrap_or("");
    let name = missing.get("name").and_then(Value::as_str).unwrap_or("something");
    let entry = names.get(key);
    let is = |flag: &str| entry.and_then(|e| e.get(flag)).and_then(Value::as_bool) == Some(true);
    if key.starts_with("var:") && is("driver_variable") {
        format!("a driver's own variable on \"{}\" — its number is set by the driver and cannot be trusted in this project, so the step is left for a person to redo", entry.and_then(|e| e.get("of")).and_then(Value::as_str).unwrap_or(name))
    } else if is("unresolved") {
        format!("\"{name}\" was not named in the backup it came from, so there is nothing to match it by here")
    } else if key.starts_with("entry:") {
        format!("the timer/scene/macro \"{name}\" is not in this project")
    } else if key.starts_with("var:") {
        format!("the variable \"{name}\" is not in this project")
    } else {
        format!("\"{name}\" is not in this project")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::house;

    /// A plan's captured programming for one event, in the shape `from_house` writes, built from
    /// real lines so the names block is honest.
    fn captured(on: &str, device: i64, event: i64, lines: &[Line], names: Value) -> (Value, Value) {
        (json!({ "on": on, "device": device, "event": event, "script": script::lines_json(lines) }), names)
    }

    fn line(p: &Proj, a: Value) -> Line {
        let b = crate::build_from(p, &a).unwrap();
        Line::new(b.kind, b.device, b.display, b.xml)
    }

    /// Build the `programming names` block for an event exactly the way `from_house` does: wrap the
    /// lines in an `<event>`, enumerate what they use with the crate's own `script_uses`, and name
    /// each id from the SOURCE house `a`. `scenes` names lighting-scene entries.
    fn names_of(a: &Proj, owner: i64, lines: &[Line], scenes: &[(i64, i64, &str)]) -> Value {
        let xml = format!(
            "<event><deviceid>{owner}</deviceid><eventid>1</eventid>{}</event>",
            lines.iter().map(Line::to_xml).collect::<String>()
        );
        let el = Element::parse(&xml).unwrap();
        let driver = |d: i64| a.items.by_id(d).and_then(|n| n.driver_file.clone()).unwrap_or_default();
        let mut m = serde_json::Map::new();
        for (key, kind, d, i) in crate::paste::script_uses(&[&el]) {
            let v = match kind {
                "item" => json!({ "name": a.names.device_path(d), "driver": driver(d) }),
                "var" if d == 100_001 => json!({ "name": a.names.var_path(d, i), "project_variable": true }),
                "var" => json!({ "of": a.names.device_path(d), "driver_variable": true }),
                "entry" => match scenes.iter().find(|(dd, ii, _)| *dd == d && *ii == i) {
                    Some((_, _, n)) => json!({ "name": n.to_string() }),
                    None => json!({ "unresolved": true, "agent_entry": true }),
                },
                _ => json!({ "unresolved": true }),
            };
            m.insert(key, v);
        }
        m.entry(format!("item:{owner}")).or_insert_with(|| {
            json!({ "name": a.names.device_path(owner), "driver": driver(owner), "agent_owner": true })
        });
        Value::Object(m)
    }

    #[test]
    fn captured_programming_maps_into_a_project_with_other_ids() {
        // Source house at shift 0, target the same house at shift 500 (every id + 500).
        let (a, b) = (house(0), house(500));
        // A script on the Kitchen room (id 10) that turns a light on and runs a scene.
        let lines = vec![
            line(&a, json!({ "device": 20, "key": "cmd:ON" })),
            line(&a, json!({ "device": 73, "key": "scene.ACTIVATE_SCENE", "values": { "scene": 3 } })),
        ];
        let names = names_of(&a, 10, &lines, &[(73, 3, "Evening")]);
        let (ev, names) = captured("Kitchen on", 10, 1, &lines, names);
        let r = remap(&b, &names, &[ev]).unwrap();
        assert!(r.not_mapped.is_empty(), "nothing should be unmapped: {:?}", r.not_mapped.iter().map(|n| &n.reason).collect::<Vec<_>>());
        assert_eq!(r.events.len(), 1);
        let e = &r.events[0];
        assert_eq!(e.device, 510, "owner Kitchen (10) remaps to 510 in the shifted house");
        assert_eq!(e.written, 2);
        // Every reference now points at the target's own ids (all source ids + 500).
        let mut refs = vec![];
        for l in &e.lines { l.walk(&mut |l| if l.device != 0 { refs.push(l.device) }) }
        assert!(refs.iter().all(|d| *d >= 500), "a reference still points at a source id: {refs:?}");
        // Honesty invariant.
        assert_eq!(r.captured_steps, r.written_steps + r.not_mapped.iter().map(|n| n.steps).sum::<usize>());
        assert_eq!(r.captured_steps, 2);
    }

    #[test]
    fn a_driver_variable_is_listed_never_guessed() {
        // Mapping-safety: a driver's own variable (LIGHT_LEVEL on device 21, readonly) has no
        // trustworthy number across projects, so the step that reads it must be left and listed.
        let (a, b) = (house(0), house(500));
        let lines = vec![line(&a, json!({ "device": 21, "variable": 1000, "key": "var.is", "values": { "op": ">", "value": 50 } }))];
        let names = names_of(&a, 10, &lines, &[]);
        assert!(names.get("var:21,1000").is_some(), "the driver variable should be among the names: {names}");
        let (ev, names) = captured("a check", 10, 2, &lines, names);
        let r = remap(&b, &names, &[ev]).unwrap();
        assert_eq!(r.written_steps, 0, "the driver-variable step must not be written");
        assert_eq!(r.not_mapped.len(), 1);
        assert!(r.not_mapped[0].reason.contains("driver"), "reason: {}", r.not_mapped[0].reason);
        assert_eq!(r.not_mapped[0].steps, 1);
        // Honesty invariant: the one captured step is listed, not lost.
        assert_eq!(r.captured_steps, 1);
        assert_eq!(r.written_steps + r.not_mapped.iter().map(|n| n.steps).sum::<usize>(), 1);
    }

    #[test]
    fn an_owner_missing_from_the_target_lists_the_whole_event() {
        let a = house(0);
        let lines = vec![line(&a, json!({ "device": 20, "key": "cmd:ON" }))];
        // Owner 999 does not exist in the target and is not named -> whole event listed.
        let mut names = names_of(&a, 20, &lines, &[]).as_object().unwrap().clone();
        names.insert("item:999".into(), json!({ "unresolved": true, "agent_owner": true }));
        let (ev, names) = captured("ghost owner", 999, 1, &lines, Value::Object(names));
        let r = remap(&a, &names, &[ev]).unwrap();
        assert!(r.events.is_empty());
        assert_eq!(r.not_mapped.len(), 1);
        assert_eq!(r.not_mapped[0].steps, 1);
        assert_eq!(r.captured_steps, 1);
        assert_eq!(r.written_steps, 0);
    }

    #[test]
    fn same_project_round_trip_writes_every_step() {
        // Undo's case: source and target are the same project, so every id is found as itself.
        let a = house(0);
        let lines = vec![
            line(&a, json!({ "device": 20, "key": "cmd:ON" })),
            line(&a, json!({ "device": 40, "key": "cmd:OFF" })),
        ];
        let names = names_of(&a, 10, &lines, &[]);
        let (ev, names) = captured("round trip", 10, 1, &lines, names);
        let r = remap(&a, &names, &[ev]).unwrap();
        assert!(r.not_mapped.is_empty(), "{:?}", r.not_mapped.iter().map(|n| &n.reason).collect::<Vec<_>>());
        assert_eq!(r.written_steps, 2);
        assert_eq!(r.events[0].device, 10);
        assert_eq!(r.captured_steps, r.written_steps);
    }
}
