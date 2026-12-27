//! The shared reference-rewriter for captured programming.
//!
//! A plan made with `from_house`/`from_file` carries its programming (each event's script, line for
//! line) and a `programming names` block (every id a script uses, with the name it had). To write
//! that programming into ANOTHER project, every reference must be pointed at the target's OWN items.
//! This module does the low-level rewrite: given an EXPLICIT old-key -> new-key map the caller has
//! worked out by NAME against the target's real structure, it rewrites each `<codeitem>` and leaves
//! out (whole) any step whose reference could not be mapped.
//!
//! It deliberately does NOT decide the mapping itself and never keeps an old number: the caller must
//! account for every reference (see [`uses_of`]), so a step can never silently land on whatever item
//! happens to hold the old number in the target. Write-back works the mapping out from the target's
//! structure by name (in `c4-area-plan`, which can read a project as a house); Undo hands in the
//! exact old->new pairs it already knows. Both share this one rewriter so the two can't drift.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use c4_ctx::c4_core::Response;
use c4_ctx::c4_core::decode;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{AreaResult, Items, Value};

use crate::actions::{AgentData, Declared, Proj};
use crate::model::Names;
use crate::paste;
use crate::script::{self, Line};

/// A project to write programming INTO, built from a saved project's XML (a `.c4p`'s `project.xml`,
/// already parsed). No controller: items, their drivers and the project variables are read from the
/// file. This is the project the rewriter uses to render the remapped scripts; the caller resolves
/// the actual old->new mapping against the project's structure separately.
pub fn proj_from_project(root: &Element) -> Proj {
    let flat = decode::items_flat(root);
    let tree = decode::item_tree(root);
    let response = Response::parse("<c4soap></c4soap>".to_string()).expect("an empty c4soap parses");
    let items = Arc::new(Items { response, flat, tree, fetched_at: SystemTime::now() });
    let vars = decode::variables(root);
    let names = Names::new(&items, &vars, &[]);
    let decl = Arc::new(Declared::from_items(root));
    Proj {
        items,
        decl,
        vars: Arc::new(vars),
        agents: Arc::new(AgentData::default()),
        code: Arc::new(vec![]),
        names,
        setups: Default::default(),
        media: Default::default(),
        media_at: 0,
        volumes: Default::default(),
    }
}

/// Every reference a captured event's script uses, as keys (`item:<d>`, `var:<d>,<v>`,
/// `entry:<d>,<e>`). The caller resolves each to the target by name and passes the result to
/// [`rewrite_event`]. Also used to count how many distinct references an event has.
pub fn uses_of(script: &Value) -> AreaResult<Vec<String>> {
    Ok(paste::line_uses(&script::lines_from_json(script)?))
}

/// How many steps a captured script holds (a step is a command, a conditional, or a flow control;
/// the And/Or operators inside a condition are not steps).
pub fn step_count(script: &Value) -> AreaResult<usize> {
    Ok(script::lines_from_json(script)?.iter().map(Line::count).sum())
}

/// One step (or whole If) left out of a rewrite because a reference could not be mapped.
pub struct LeftStep {
    /// The step's own text (Composer's line), so a person can see exactly what was left out.
    pub text: String,
    /// The reference keys that could not be mapped (the caller turns these into plain-words reasons).
    pub keys: Vec<String>,
    /// How many steps this covers (an If left out takes everything inside it along).
    pub steps: usize,
}

/// The outcome of rewriting one event's script into the target.
pub struct Rewritten {
    /// The remapped script as numbered `<codeitem>` XML, ready to go inside an event's shell.
    pub codeitems_xml: String,
    /// How many steps survived (the rest used a reference that could not be mapped and were left out).
    pub written: usize,
    /// The steps left out, each with its text and the references that could not be mapped. An If is
    /// reported once and covers everything inside it; a half-mappable And/Or condition takes its
    /// whole If.
    pub left_out: Vec<LeftStep>,
}

/// Rewrite one captured event's script by an EXPLICIT old-key -> new-key map (`None` = leave the
/// step out). Every reference the script uses MUST be a key in `now`, or this errors — so no old
/// number can ever slip through unmapped. See the module note.
pub fn rewrite_event(p: &Proj, script: &Value, now: &BTreeMap<String, Option<String>>) -> AreaResult<Rewritten> {
    let lines = script::lines_from_json(script)?;
    let left_out = collect_left(&lines, now);
    let got = paste::rewrite_refs(p, lines, now).map_err(c4_ctx::AreaError::internal)?;
    let written = got.iter().map(Line::count).sum();
    let mut got = got;
    fn number(lines: &mut [Line], n: &mut i64) {
        for l in lines.iter_mut() {
            *n += 1;
            l.id = *n;
            number(&mut l.expr, n);
            number(&mut l.steps, n);
        }
    }
    number(&mut got, &mut 0);
    Ok(Rewritten { codeitems_xml: got.iter().map(Line::to_xml).collect(), written, left_out })
}

/// Which references of a line (its own, or any inside its And/Or condition) cannot be mapped.
fn dropped_keys(l: &Line, now: &BTreeMap<String, Option<String>>) -> Vec<String> {
    let mut keys = vec![];
    for k in paste::ref_keys(l) {
        if now.get(&k) == Some(&None) { keys.push(k) }
    }
    for e in &l.expr {
        for k in paste::ref_keys(e) {
            if now.get(&k) == Some(&None) { keys.push(k) }
        }
    }
    keys
}

/// Walk the script and report each drop-ROOT: the top-most step left out (an If reported once,
/// covering everything nested inside it), never a nested step whose parent is already left out.
fn collect_left(lines: &[Line], now: &BTreeMap<String, Option<String>>) -> Vec<LeftStep> {
    fn walk(lines: &[Line], now: &BTreeMap<String, Option<String>>, under_dropped: bool, out: &mut Vec<LeftStep>) {
        for l in lines {
            let keys = dropped_keys(l, now);
            let drops = !keys.is_empty();
            if drops && !under_dropped {
                out.push(LeftStep { text: if l.display.trim().is_empty() { "a step".into() } else { l.display.clone() }, keys, steps: l.count() });
            }
            walk(&l.steps, now, under_dropped || drops, out);
        }
    }
    let mut out = vec![];
    walk(lines, now, false, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::house;
    use c4_ctx::json;

    fn line(p: &Proj, a: Value) -> Line {
        let b = crate::build_from(p, &a).unwrap();
        Line::new(b.kind, b.device, b.display, b.xml)
    }
    // A script from command specs, with real step ids (a captured script always has them; id 0 is the
    // event shell, which the rewriter never drops).
    fn script_of(p: &Proj, specs: &[Value]) -> Value {
        let mut lines: Vec<Line> = specs.iter().map(|a| line(p, a.clone())).collect();
        for (n, l) in lines.iter_mut().enumerate() { l.id = n as i64 + 1; }
        script::lines_json(&lines)
    }

    // The key a single ON command on a device uses (its controllable part), data-driven so the
    // test never hard-codes a part number.
    fn one_key(p: &Proj, device: i64) -> String {
        let script = script_of(p, &[json!({ "device": device, "key": "cmd:ON" })]);
        uses_of(&script).unwrap().into_iter().next().expect("the command uses one reference")
    }

    #[test]
    fn a_reference_left_out_takes_its_step_and_keeps_the_rest() {
        let a = house(0);
        let keep = one_key(&a, 20); // Kitchen Lights
        let drop = one_key(&a, 40); // Hall Lights
        let script = script_of(&a, &[
            json!({ "device": 20, "key": "cmd:ON" }),
            json!({ "device": 40, "key": "cmd:ON" }),
        ]);
        let mut now = BTreeMap::new();
        for k in uses_of(&script).unwrap() { now.insert(k.clone(), if k == drop { None } else { Some(k) }); }
        let out = rewrite_event(&a, &script, &now).unwrap();
        assert_eq!(out.written, 1, "the dropped step is left out, the other kept");
        assert_eq!(out.left_out.len(), 1, "the left-out step is reported with its text");
        let keep_id = keep.trim_start_matches("item:");
        let drop_id = drop.trim_start_matches("item:");
        assert!(out.codeitems_xml.contains(&format!("<device>{keep_id}</device>")), "the kept step points at {keep_id}: {}", out.codeitems_xml);
        assert!(!out.codeitems_xml.contains(&format!("<device>{drop_id}</device>")), "the left-out step is gone: {}", out.codeitems_xml);
    }

    #[test]
    fn an_unresolved_reference_is_an_error_never_a_kept_number() {
        let a = house(0);
        let script = script_of(&a, &[json!({ "device": 20, "key": "cmd:ON" })]);
        // Pass an EMPTY map: the reference is not accounted for, so it must error — never keep the old number.
        assert!(rewrite_event(&a, &script, &BTreeMap::new()).is_err(), "an unmapped reference must be refused, not kept");
    }

    #[test]
    fn a_reference_is_rewritten_to_the_given_target() {
        let a = house(0);
        let from = one_key(&a, 20);
        let to = one_key(&a, 40);
        let script = script_of(&a, &[json!({ "device": 20, "key": "cmd:ON" })]);
        let mut now = BTreeMap::new();
        for k in uses_of(&script).unwrap() { now.insert(k.clone(), Some(if k == from { to.clone() } else { k })); }
        let out = rewrite_event(&a, &script, &now).unwrap();
        assert_eq!(out.written, 1);
        let to_id = to.trim_start_matches("item:");
        let from_id = from.trim_start_matches("item:");
        assert!(out.codeitems_xml.contains(&format!("<device>{to_id}</device>")), "rewritten to the given target {to_id}: {}", out.codeitems_xml);
        assert!(!out.codeitems_xml.contains(&format!("<device>{from_id}</device>")), "no old number kept: {}", out.codeitems_xml);
    }
}
