//! Programming as a readable model: a port of `engine/program_model.py`.
//!
//! Input is a `GetAllCodeItems` reply (or one event's `GetCodeItems`, or the `<event_mgr>`
//! of an exported project): the shape is the same on OS 3 and OS 4.
//!
//! ```text
//! <event_mgr><event>
//!   <deviceid/> <eventid/>
//!   <codeitem>                  root: always type 1 and empty; the real steps are its subitems
//!     <id/> <device/>           device = the item the step acts on (0 on the root)
//!     <type>1</type>            1 action, 2 IF, 4 ELSE (an ELSE is a sibling of its IF)
//!     <display/>                the label, or  #!"template";VNAME="VNAME:dev,var"
//!     <cmdcond/>                <devicecommand> or <deviceconditional>
//!     <subitems><codeitem/>..</subitems>
//!     <enabled>True</enabled>
//! ```
//!
//! There is no AND/OR: branching is nested IFs only. A variable is referred to as
//! `VNAME:deviceid,variableid`; the device's name appears in a label as the word `NAME`.
//!
//! On OS 4 `GetItems` carries only the event *declarations* (name and description); the
//! steps are only in `GetAllCodeItems`. [`event_name_map`] reads the declarations so an
//! event can be shown with its description.

use crate::xml::Element;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

/// One `<param>` of a command or condition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepParam {
    /// Param name (`LEVEL`, `value`, ...).
    pub name: Option<String>,
    /// Declared type (`INTEGER`, `int`, `STRING`, ...).
    pub value_type: Option<String>,
    /// The value. A live variable comes back as `VNAME:dev,var`.
    pub value: String,
}

/// The action of a step (`<devicecommand>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepCommand {
    /// Driver command token (`SET_LEVEL`, `DELAY`, ...); `None` for a variable operation.
    pub command: Option<String>,
    /// Variable operator (`=`, `toggle`, ...) for a variable operation.
    pub op: Option<String>,
    /// `device`, `agent`, `variable` or empty.
    pub owner_type: Option<String>,
    /// The owner id (a variable id, a scene id, `-1`).
    pub owner: Option<String>,
    /// Params in order.
    pub params: Vec<StepParam>,
}

/// The test of an IF (`<deviceconditional>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepCondition {
    /// `variable` or empty.
    pub owner_type: Option<String>,
    /// The owner id.
    pub owner: Option<String>,
    /// A compare operator (`==`, `!=`, `<`) or a device-state token (`LOAD_ON`).
    pub op: Option<String>,
    /// Params in order.
    pub params: Vec<StepParam>,
}

/// One step of a script, with its nested steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    /// Code item id.
    pub id: Option<String>,
    /// The item the step acts on.
    pub device: Option<String>,
    /// Raw type number.
    pub step_type: i64,
    /// `action`, `if`, `else`, or `typeN`.
    pub kind: String,
    /// False when the step is switched off.
    pub enabled: bool,
    /// The label as stored (the template of a `#!"..."` display).
    pub label: String,
    /// `alias -> "dev,var"` for each `{alias}` placeholder of the label.
    pub var_refs: BTreeMap<String, String>,
    /// The action, when there is one.
    pub cmd: Option<StepCommand>,
    /// The condition, when there is one.
    pub cond: Option<StepCondition>,
    /// Nested steps (under an IF or ELSE).
    pub children: Vec<Step>,
}

/// One programmed event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProgramEvent {
    /// The device that owns the event.
    pub deviceid: Option<String>,
    /// The event id on that device.
    pub eventid: Option<String>,
    /// Top-level steps.
    pub steps: Vec<Step>,
    /// All steps, nested ones included.
    pub step_count: usize,
}

/// Name of a step type.
pub fn type_name(t: i64) -> String {
    match t {
        1 => "action".to_string(),
        2 => "if".to_string(),
        4 => "else".to_string(),
        n => format!("type{n}"),
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Split a `<display>` into the human label and its variable references. The `#!"..."`
/// form wraps a template whose `{VNAME}` placeholders are filled from trailing
/// `VNAME="VNAME:dev,var"` pairs.
pub fn parse_display(disp: &str) -> (String, BTreeMap<String, String>) {
    let mut refs = BTreeMap::new();
    const KEY: &str = "=\"VNAME:";
    let mut from = 0;
    while let Some(i) = disp[from..].find(KEY).map(|i| i + from) {
        from = i + KEY.len();
        // The alias: the run of word characters right before the '='.
        let alias: String = {
            let rev: String = disp[..i].chars().rev().take_while(|c| is_word(*c)).collect();
            rev.chars().rev().collect()
        };
        let rest = &disp[i + KEY.len()..];
        let a: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let after_a = &rest[a.len()..];
        if alias.is_empty() || a.is_empty() || !after_a.starts_with(',') {
            continue;
        }
        let b: String = after_a[1..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if b.is_empty() || !after_a[1 + b.len()..].starts_with('"') {
            continue;
        }
        refs.insert(alias, format!("{a},{b}"));
    }
    let label = if let Some(rest) = disp.strip_prefix("#!") {
        match rest.strip_prefix('"').and_then(|r| r.find('"').map(|j| r[..j].to_string())) {
            Some(l) => l,
            None => disp.to_string(),
        }
    } else {
        disp.to_string()
    };
    (label, refs)
}

fn non_empty(s: Option<&str>) -> Option<&str> {
    s.filter(|v| !v.is_empty())
}

fn one_param(p: &Element) -> StepParam {
    let name = non_empty(p.attr("name")).or(p.child_text("name")).map(str::to_string);
    match p.child("value") {
        Some(val) => {
            let value = match val.child("variable") {
                Some(var) => format!(
                    "VNAME:{},{}",
                    var.child_text("deviceid").unwrap_or("None"),
                    var.child_text("variableid").unwrap_or("None")
                ),
                None => match val.child("static") {
                    Some(st) => st.text.clone(),
                    None => val.text.clone(),
                },
            };
            StepParam {
                name,
                value_type: val.attr("type").map(str::to_string),
                value: value.trim().to_string(),
            }
        }
        None => StepParam {
            name,
            value_type: p.attr("type").map(str::to_string),
            value: p.text.trim().to_string(),
        },
    }
}

fn params(el: &Element) -> Vec<StepParam> {
    let src = el.child("params").unwrap_or(el);
    src.children_named("param").map(one_param).collect()
}

/// Decode one `<codeitem>` and everything under it.
pub fn parse_codeitem(ci: &Element) -> Step {
    let t = ci
        .child_text("type")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let (label, var_refs) = parse_display(ci.child_text("display").unwrap_or(""));
    let cc = ci.child("cmdcond");
    let cmd = cc.and_then(|c| c.child("devicecommand")).map(|dc| StepCommand {
        command: dc.child_text("command").map(str::to_string),
        op: dc.attr("name").map(str::to_string),
        owner_type: dc.attr("owneridtype").map(str::to_string),
        owner: dc.attr("owneriditem").map(str::to_string),
        params: params(dc),
    });
    let cond = cc.and_then(|c| c.child("deviceconditional")).map(|c| StepCondition {
        owner_type: c.attr("owneridtype").map(str::to_string),
        owner: c.attr("owneriditem").map(str::to_string),
        op: non_empty(c.attr("name")).or(c.child_text("name")).map(str::to_string),
        params: params(c),
    });
    Step {
        id: ci.child_text("id").map(str::to_string),
        device: ci.child_text("device").map(str::to_string),
        step_type: t,
        kind: type_name(t),
        enabled: ci.child_text("enabled").unwrap_or("").trim() == "True",
        label,
        var_refs,
        cmd,
        cond,
        children: ci
            .find_all("subitems/codeitem")
            .into_iter()
            .map(parse_codeitem)
            .collect(),
    }
}

fn count(steps: &[Step]) -> usize {
    steps.iter().map(|s| 1 + count(&s.children)).sum()
}

/// Every programmed event under `root` (a `GetAllCodeItems` reply, an `<event_mgr>`, or
/// any ancestor of one). Events without steps are left out unless `include_empty`.
pub fn decode_events(root: &Element, include_empty: bool) -> Vec<ProgramEvent> {
    let mut events = Vec::new();
    for ev in root.find_all(".//event") {
        let Some(ci) = ev.child("codeitem") else { continue };
        let tree = parse_codeitem(ci);
        if !include_empty && tree.children.is_empty() && tree.label.trim().is_empty() {
            continue;
        }
        let step_count = count(&tree.children);
        events.push(ProgramEvent {
            deviceid: ev.child_text("deviceid").map(str::to_string),
            eventid: ev.child_text("eventid").map(str::to_string),
            steps: tree.children,
            step_count,
        });
    }
    events
}

/// The names a script is shown with.
#[derive(Debug, Clone, Default)]
pub struct Names {
    /// Item id -> name, for the `NAME` placeholder.
    pub devices: HashMap<String, String>,
    /// `"dev,var"` -> variable name, for `{VNAME}` placeholders.
    pub variables: HashMap<String, String>,
    /// `(device id, event id)` -> event description.
    pub events: HashMap<(String, String), String>,
}

impl Names {
    /// Names from a `GetItems` reply and (optionally) a `GetVariables` reply.
    pub fn from_replies(items_root: &Element, variables_root: Option<&Element>) -> Names {
        Names {
            devices: device_name_map(items_root),
            variables: variables_root.map(var_name_map).unwrap_or_default(),
            events: event_name_map(items_root),
        }
    }

    /// The shown name of an item (`dev#ID` when unknown).
    pub fn device(&self, id: &str) -> String {
        self.devices.get(id).cloned().unwrap_or_else(|| format!("dev#{id}"))
    }
}

/// Replace the whole word `NAME` (not `VNAME`, not `NAME2`) with `with`.
pub fn replace_name_token(s: &str, with: &str) -> String {
    const TOKEN: &str = "NAME";
    let mut out = String::with_capacity(s.len());
    let mut prev: Option<char> = None;
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let c = rest.chars().next().unwrap();
        if rest.starts_with(TOKEN)
            && !prev.is_some_and(is_word)
            && !rest[TOKEN.len()..].chars().next().is_some_and(is_word)
        {
            out.push_str(with);
            prev = Some('E');
            i += TOKEN.len();
        } else {
            out.push(c);
            prev = Some(c);
            i += c.len_utf8();
        }
    }
    out
}

/// Compact one-line form of a command, used when a step has no label.
pub fn render_cmd(cmd: Option<&StepCommand>) -> String {
    let Some(cmd) = cmd else { return String::new() };
    let parts: Vec<String> = cmd
        .params
        .iter()
        .map(|p| match non_empty(p.name.as_deref()) {
            Some(n) => format!("{n}={}", p.value),
            None => p.value.clone(),
        })
        .collect();
    let p = if parts.is_empty() {
        String::new()
    } else {
        format!(" p={}", parts.join(","))
    };
    if let Some(tok) = non_empty(cmd.command.as_deref()) {
        return format!("<cmd {tok}{p}>");
    }
    if let Some(op) = non_empty(cmd.op.as_deref()) {
        return format!("<cmd var#{} {op}{p}>", cmd.owner.as_deref().unwrap_or("None"));
    }
    format!("<cmd ?{p}>")
}

/// Compact one-line form of a condition, used when a step has no label.
pub fn render_cond(cond: Option<&StepCondition>) -> String {
    let Some(cond) = cond else { return String::new() };
    let owner = non_empty(cond.owner.as_deref()).unwrap_or("?");
    let op = non_empty(cond.op.as_deref()).unwrap_or("?");
    let vals: Vec<&str> = cond
        .params
        .iter()
        .map(|p| {
            if p.value.is_empty() {
                p.name.as_deref().unwrap_or("")
            } else {
                p.value.as_str()
            }
        })
        .filter(|v| !v.is_empty())
        .collect();
    let v = vals.join(" ");
    if v.is_empty() {
        format!("<cond {owner} {op}>")
    } else {
        format!("<cond {owner} {op} {v}>")
    }
}

/// The text of one step in plain words: its label with variable and device names filled
/// in, or a compact form of its command or condition when it has no label.
pub fn step_text(step: &Step, names: &Names) -> String {
    let mut label = step.label.clone();
    for (alias, r) in &step.var_refs {
        let name = names.variables.get(r).cloned().unwrap_or_else(|| format!("${r}"));
        label = label.replace(&format!("{{{alias}}}"), &name);
    }
    let label = replace_name_token(&label, &names.device(step.device.as_deref().unwrap_or("None")));
    if !label.is_empty() {
        return label;
    }
    if step.kind == "if" {
        let c = render_cond(step.cond.as_ref());
        if c.is_empty() {
            render_cmd(step.cmd.as_ref())
        } else {
            c
        }
    } else {
        let c = render_cmd(step.cmd.as_ref());
        if c.is_empty() {
            render_cond(step.cond.as_ref())
        } else {
            c
        }
    }
}

/// The header text of an event: its description with the device name filled in, when the
/// project declares one.
pub fn event_text(event: &ProgramEvent, names: &Names) -> Option<String> {
    let key = (event.deviceid.clone()?, event.eventid.clone()?);
    let desc = names.events.get(&key)?;
    Some(replace_name_token(desc, &names.device(&key.0)))
}

/// All events as indented text, identical to the Python `render`.
pub fn render(events: &[ProgramEvent], names: &Names) -> String {
    fn line(node: &Step, depth: usize, names: &Names, out: &mut Vec<String>) {
        let ind = "    ".repeat(depth);
        let label = step_text(node, names);
        match node.kind.as_str() {
            "if" => out.push(format!("{ind}IF {label}:")),
            "else" => out.push(format!("{ind}ELSE:")),
            _ => out.push(format!(
                "{ind}\u{2022} {label}{}",
                if node.enabled { "" } else { "  [disabled]" }
            )),
        }
        let child_depth = if matches!(node.kind.as_str(), "if" | "else") { depth + 1 } else { depth };
        for ch in &node.children {
            line(ch, child_depth, names, out);
        }
    }
    let mut out = Vec::new();
    for e in events {
        let dev = e.deviceid.as_deref().unwrap_or("None");
        let evlabel = match event_text(e, names) {
            Some(d) if !d.is_empty() => format!("  \u{b7}  \"{d}\""),
            _ => String::new(),
        };
        out.push(format!(
            "\n\u{2501} EVENT  device {} ({dev}){evlabel}  \u{b7}  eventid {}  \u{b7}  {} steps",
            names.device(dev),
            e.eventid.as_deref().unwrap_or("None"),
            e.step_count
        ));
        for s in &e.steps {
            line(s, 1, names, &mut out);
        }
    }
    out.join("\n")
}

/// `(device id, event id) -> description` from a `GetItems` reply (the event declarations
/// under `<item>/<events>/<event>`). Per-button and agent-made events are not always
/// declared, so not every event resolves.
pub fn event_name_map(items_root: &Element) -> HashMap<(String, String), String> {
    let mut m = HashMap::new();
    for it in items_root.iter("item") {
        let Some(did) = non_empty(it.child_text("id")) else { continue };
        for events in it.iter("events") {
            for ev in events.children_named("event") {
                let eid = ev.child_text("id").unwrap_or("");
                let desc = non_empty(ev.child_text("description"))
                    .or(ev.child_text("name"))
                    .unwrap_or("")
                    .trim();
                if !eid.is_empty() && !desc.is_empty() {
                    m.insert((did.to_string(), eid.to_string()), desc.to_string());
                }
            }
        }
    }
    m
}

/// One event a device declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeclaredEvent {
    /// The item that owns the event.
    pub device_id: String,
    /// Event id on that item.
    pub event_id: String,
    /// Short name.
    pub name: String,
    /// Description (may contain the `NAME` token).
    pub description: String,
}

/// Every event the project's items declare, in document order (what Composer lists under
/// "Device Events").
pub fn declared_events(items_root: &Element) -> Vec<DeclaredEvent> {
    let mut out = Vec::new();
    for it in items_root.iter("item") {
        let Some(did) = non_empty(it.child_text("id")) else { continue };
        // Only this item's own events, not those of items nested under it.
        let own: Vec<&Element> = it
            .children
            .iter()
            .flat_map(|c| {
                if c.name == "events" {
                    vec![c]
                } else if c.name == "subitems" {
                    vec![]
                } else {
                    c.iter("events").collect()
                }
            })
            .collect();
        for events in own {
            for ev in events.children_named("event") {
                let Some(eid) = non_empty(ev.child_text("id")) else { continue };
                out.push(DeclaredEvent {
                    device_id: did.to_string(),
                    event_id: eid.to_string(),
                    name: ev.child_text("name").unwrap_or("").trim().to_string(),
                    description: ev.child_text("description").unwrap_or("").trim().to_string(),
                });
            }
        }
    }
    out
}

/// `"deviceid,variableid" -> name` from a `GetVariables` reply.
pub fn var_name_map(variables_root: &Element) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for v in variables_root.iter("variable") {
        let dev = non_empty(v.attr("deviceid")).or(v.child_text("deviceid"));
        let vid = non_empty(v.attr("variableid"))
            .or(non_empty(v.attr("id")))
            .or(v.child_text("id"));
        let name = non_empty(v.attr("name")).or(v.child_text("name"));
        if let (Some(d), Some(i), Some(n)) = (non_empty(dev), non_empty(vid), non_empty(name)) {
            m.insert(format!("{d},{i}"), n.to_string());
        }
    }
    m
}

/// Item id -> name from a `GetItems` reply.
pub fn device_name_map(items_root: &Element) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for it in items_root.iter("item") {
        if let (Some(id), Some(name)) = (non_empty(it.child_text("id")), it.child_text("name")) {
            if it.child("type").is_some() {
                m.insert(id.to_string(), name.to_string());
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_forms() {
        let (l, r) = parse_display("Turn NAME on");
        assert_eq!((l.as_str(), r.len()), ("Turn NAME on", 0));
        let (l, r) = parse_display("#!\"Set {VNAME} to {VNAME2}\";VNAME=\"VNAME:100001,1005\";VNAME2=\"VNAME:31,1001\"");
        assert_eq!(l, "Set {VNAME} to {VNAME2}");
        assert_eq!(r.get("VNAME").map(String::as_str), Some("100001,1005"));
        assert_eq!(r.get("VNAME2").map(String::as_str), Some("31,1001"));
        // Not a reference: no closing quote after the digits.
        assert!(parse_display("X=\"VNAME:1,2x\"").1.is_empty());
    }

    #[test]
    fn name_token_is_a_whole_word() {
        assert_eq!(replace_name_token("When NAME turns on", "Lamp"), "When Lamp turns on");
        assert_eq!(replace_name_token("VNAME NAME2 _NAME NAME.", "L"), "VNAME NAME2 _NAME L.");
        assert_eq!(replace_name_token("NAME", "Été"), "Été");
        assert_eq!(replace_name_token("NAMENAME NAME", "L"), "NAMENAME L");
    }
}
