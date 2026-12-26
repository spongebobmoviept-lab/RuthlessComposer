//! Readable programming and agents: a port of `engine/program_model.py`.
//!
//! - [`decode_events`] / [`render`]: a `GetAllCodeItems` reply (or a `.c4p` `event_mgr`) as
//!   events and nested steps, worded like Composer's programming view.
//! - [`decode_agents`] / [`render_agents`]: Advanced Lighting scenes, Scheduler entries,
//!   Timers and Intercom stations out of a full `GetItems` reply.
//! - [`read_c4p`]: an offline `.c4p` project file, read without a controller.
//!
//! The output of [`render`] and [`render_agents`] is the same text the Python engine prints
//! (checked against the lab fixtures in `tests/model_parity.rs`).

use c4_ctx::c4_core::{unescape, Element};
use c4_ctx::{json, AreaError, AreaResult, Value};
use regex::{NoExpand, Regex};
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("a valid pattern"))
}

fn name_word() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    re(&R, r"\bNAME\b")
}

/// One `<param>` of a command or a condition: name, type, value.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StepParam {
    /// Parameter name (`LEVEL`), if it has one.
    pub name: Option<String>,
    /// Its type word (`INTEGER`, `int`), if given.
    pub vtype: Option<String>,
    /// The value. A live variable is written `VNAME:<device>,<variable>`.
    pub value: String,
}

/// The command of an action step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StepCmd {
    /// Driver command token (`SET_LEVEL`), for a device command.
    pub command: Option<String>,
    /// Variable operator (`=`, `toggle`), for a variable step.
    pub op: Option<String>,
    /// `device`, `agent`, `variable` or empty.
    pub owner_type: Option<String>,
    /// Owner item or variable id.
    pub owner: Option<String>,
    /// Parameters.
    pub params: Vec<StepParam>,
}

/// The test of an IF step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StepCond {
    /// `variable` or empty.
    pub owner_type: Option<String>,
    /// Owner item or variable id.
    pub owner: Option<String>,
    /// Compare operator (`==`) or a device state token (`LOAD_ON`).
    pub op: Option<String>,
    /// Parameters.
    pub params: Vec<StepParam>,
}

/// One programming step with the steps nested under it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Step {
    /// Step id.
    pub id: Option<String>,
    /// The item the step acts on.
    pub device: Option<String>,
    /// 1 action, 2 if, 4 else.
    pub type_num: i64,
    /// `action`, `if`, `else` or `type<N>`.
    pub kind: String,
    /// Enabled flag.
    pub enabled: bool,
    /// The label Composer shows (a `#!"..."` template is unwrapped).
    pub label: String,
    /// `{VNAME}` placeholders of the label: alias and `device,variable`.
    pub var_refs: Vec<(String, String)>,
    /// The command, for an action.
    pub cmd: Option<StepCmd>,
    /// The test, for an IF.
    pub cond: Option<StepCond>,
    /// Nested steps.
    pub children: Vec<Step>,
}

/// The script of one event.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EventScript {
    /// Device that owns the event.
    pub deviceid: Option<String>,
    /// Event id on that device.
    pub eventid: Option<String>,
    /// Top-level steps.
    pub steps: Vec<Step>,
    /// Steps at any depth.
    pub step_count: usize,
}

fn params_json(params: &[StepParam]) -> Value {
    Value::Array(params.iter().map(|p| json!([p.name, p.vtype, p.value])).collect())
}

impl Step {
    /// The same JSON shape the Python engine gives.
    pub fn to_json(&self) -> Value {
        let refs: serde_json::Map<String, Value> = self.var_refs.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        json!({
            "id": self.id,
            "device": self.device,
            "type": self.type_num,
            "kind": self.kind,
            "enabled": self.enabled,
            "label": self.label,
            "var_refs": refs,
            "cmd": self.cmd.as_ref().map(|c| json!({
                "command": c.command, "op": c.op, "owner_type": c.owner_type, "owner": c.owner,
                "params": params_json(&c.params),
            })),
            "cond": self.cond.as_ref().map(|c| json!({
                "owner_type": c.owner_type, "owner": c.owner, "op": c.op,
                "params": params_json(&c.params),
            })),
            "children": self.children.iter().map(Step::to_json).collect::<Vec<_>>(),
        })
    }
}

impl EventScript {
    /// The same JSON shape the Python engine gives.
    pub fn to_json(&self) -> Value {
        json!({
            "deviceid": self.deviceid,
            "eventid": self.eventid,
            "steps": self.steps.iter().map(Step::to_json).collect::<Vec<_>>(),
            "step_count": self.step_count,
        })
    }
}

fn opt(s: Option<&str>) -> Option<String> {
    s.map(str::to_string)
}

/// The compact form of a command, used when a step has no label.
pub fn render_cmd(cmd: Option<&StepCmd>) -> String {
    let Some(cmd) = cmd else { return String::new() };
    let parts: Vec<String> = cmd
        .params
        .iter()
        .map(|p| match p.name.as_deref() {
            Some(n) if !n.is_empty() => format!("{n}={}", p.value),
            _ => p.value.clone(),
        })
        .collect();
    let p = if parts.is_empty() {
        String::new()
    } else {
        format!(" p={}", parts.join(","))
    };
    if let Some(tok) = cmd.command.as_deref().filter(|t| !t.is_empty()) {
        return format!("<cmd {tok}{p}>");
    }
    if let Some(op) = cmd.op.as_deref().filter(|t| !t.is_empty()) {
        return format!("<cmd var#{} {op}{p}>", cmd.owner.as_deref().unwrap_or("None"));
    }
    format!("<cmd ?{p}>")
}

/// The compact form of a condition, used when a step has no label.
pub fn render_cond(cond: Option<&StepCond>) -> String {
    let Some(cond) = cond else { return String::new() };
    let owner = cond.owner.as_deref().filter(|s| !s.is_empty()).unwrap_or("?");
    let op = cond.op.as_deref().filter(|s| !s.is_empty()).unwrap_or("?");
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

/// Split a `<display>` into the label and its `VNAME` references. The `#!"..."` form wraps
/// a template whose `{VNAME}` placeholders are filled from `VNAME="VNAME:dev,var"` pairs.
fn parse_display(disp: &str) -> (String, Vec<(String, String)>) {
    static REFS: OnceLock<Regex> = OnceLock::new();
    static TEMPLATE: OnceLock<Regex> = OnceLock::new();
    let mut refs: Vec<(String, String)> = Vec::new();
    for c in re(&REFS, r#"(\w+)="VNAME:(\d+,\d+)""#).captures_iter(disp) {
        let (k, v) = (c[1].to_string(), c[2].to_string());
        match refs.iter_mut().find(|(rk, _)| *rk == k) {
            Some(slot) => slot.1 = v,
            None => refs.push((k, v)),
        }
    }
    let label = if disp.starts_with("#!") {
        match re(&TEMPLATE, r#"(?s)^#!"(.*?)""#).captures(disp) {
            Some(c) => c[1].to_string(),
            None => disp.to_string(),
        }
    } else {
        disp.to_string()
    };
    (label, refs)
}

fn one_param(p: &Element) -> StepParam {
    let name = opt(p.attr("name").or_else(|| p.child_text("name")));
    match p.child("value") {
        Some(val) => {
            let value = match val.child("variable") {
                Some(var) => format!(
                    "VNAME:{},{}",
                    var.child_text("deviceid").unwrap_or("None"),
                    var.child_text("variableid").unwrap_or("None")
                ),
                None => val
                    .child("static")
                    .map(|s| s.text.clone())
                    .unwrap_or_else(|| val.text.clone()),
            };
            StepParam {
                name,
                vtype: opt(val.attr("type")),
                value: value.trim().to_string(),
            }
        }
        None => StepParam {
            name,
            vtype: opt(p.attr("type")),
            value: p.text.trim().to_string(),
        },
    }
}

fn params(el: &Element) -> Vec<StepParam> {
    let src = el.child("params").unwrap_or(el);
    src.children_named("param").map(one_param).collect()
}

/// Decode one `<codeitem>` and everything nested under it.
pub fn parse_codeitem(ci: &Element) -> Step {
    let type_num = ci
        .child_text("type")
        .and_then(|t| t.trim().parse::<i64>().ok())
        .unwrap_or(1);
    let (label, var_refs) = parse_display(ci.child_text("display").unwrap_or(""));
    let mut step = Step {
        id: opt(ci.child_text("id")),
        device: opt(ci.child_text("device")),
        type_num,
        kind: match type_num {
            1 => "action".to_string(),
            2 => "if".to_string(),
            4 => "else".to_string(),
            n => format!("type{n}"),
        },
        enabled: ci.child_text("enabled").unwrap_or("").trim() == "True",
        label,
        var_refs,
        cmd: None,
        cond: None,
        children: ci
            .child("subitems")
            .map(|s| s.children_named("codeitem").map(parse_codeitem).collect())
            .unwrap_or_default(),
    };
    if let Some(cc) = ci.child("cmdcond") {
        if let Some(dc) = cc.child("devicecommand") {
            step.cmd = Some(StepCmd {
                command: opt(dc.child_text("command")),
                op: opt(dc.attr("name")),
                owner_type: opt(dc.attr("owneridtype")),
                owner: opt(dc.attr("owneriditem")),
                params: params(dc),
            });
        }
        if let Some(cond) = cc.child("deviceconditional") {
            step.cond = Some(StepCond {
                owner_type: opt(cond.attr("owneridtype")),
                owner: opt(cond.attr("owneriditem")),
                op: opt(cond.attr("name").filter(|s| !s.is_empty()).or_else(|| cond.child_text("name"))),
                params: params(cond),
            });
        }
    }
    step
}

fn count(steps: &[Step]) -> usize {
    steps.iter().map(|s| 1 + count(&s.children)).sum()
}

/// Every event with a script. `root` is a `GetAllCodeItems` reply, an `<event_mgr>`, or any
/// element above one. Events without steps are left out unless `include_empty`.
pub fn decode_events(root: &Element, include_empty: bool) -> Vec<EventScript> {
    let mut out = Vec::new();
    for ev in root.find_all(".//event") {
        let Some(ci) = ev.child("codeitem") else { continue };
        let tree = parse_codeitem(ci);
        if !include_empty && tree.children.is_empty() && tree.label.trim().is_empty() {
            continue;
        }
        let step_count = count(&tree.children);
        out.push(EventScript {
            deviceid: opt(ev.child_text("deviceid")),
            eventid: opt(ev.child_text("eventid")),
            steps: tree.children,
            step_count,
        });
    }
    out
}

/// Names used to word a script: items by id, variables by `device,variable`, events by
/// (device id, event id).
#[derive(Debug, Clone, Default)]
pub struct Names {
    /// Item id to item name.
    pub items: HashMap<String, String>,
    /// `device,variable` to variable name.
    pub variables: HashMap<String, String>,
    /// (device id, event id) to the event's description (`When NAME is pressed`).
    pub events: HashMap<(String, String), String>,
}

/// The events as readable, nested text.
pub fn render(events: &[EventScript], names: &Names) -> String {
    let nm = |dev: Option<&str>| -> String {
        let dev = dev.unwrap_or("None");
        names.items.get(dev).cloned().unwrap_or_else(|| format!("dev#{dev}"))
    };
    fn line(node: &Step, depth: usize, out: &mut Vec<String>, names: &Names, nm: &dyn Fn(Option<&str>) -> String) {
        let ind = "    ".repeat(depth);
        let mut label = node.label.clone();
        for (alias, r) in &node.var_refs {
            let name = names.variables.get(r).cloned().unwrap_or_else(|| format!("${r}"));
            label = label.replace(&format!("{{{alias}}}"), &name);
        }
        let dev_name = nm(node.device.as_deref());
        label = name_word().replace_all(&label, NoExpand(&dev_name)).into_owned();
        match node.kind.as_str() {
            "if" => {
                if label.is_empty() {
                    label = render_cond(node.cond.as_ref());
                    if label.is_empty() {
                        label = render_cmd(node.cmd.as_ref());
                    }
                }
                out.push(format!("{ind}IF {label}:"));
            }
            "else" => out.push(format!("{ind}ELSE:")),
            _ => {
                if label.is_empty() {
                    label = render_cmd(node.cmd.as_ref());
                    if label.is_empty() {
                        label = render_cond(node.cond.as_ref());
                    }
                }
                out.push(format!(
                    "{ind}\u{2022} {label}{}",
                    if node.enabled { "" } else { "  [disabled]" }
                ));
            }
        }
        let child_depth = if node.kind == "if" || node.kind == "else" {
            depth + 1
        } else {
            depth
        };
        for ch in &node.children {
            line(ch, child_depth, out, names, nm);
        }
    }

    let mut out: Vec<String> = Vec::new();
    for e in events {
        let dev = e.deviceid.clone().unwrap_or_else(|| "None".to_string());
        let eid = e.eventid.clone().unwrap_or_else(|| "None".to_string());
        let evlabel = match names.events.get(&(dev.clone(), eid.clone())) {
            Some(desc) if !desc.is_empty() => {
                let d = name_word().replace_all(desc, NoExpand(&nm(Some(&dev)))).into_owned();
                format!("  \u{b7}  \"{d}\"")
            }
            _ => String::new(),
        };
        out.push(format!(
            "\n\u{2501} EVENT  device {} ({dev}){evlabel}  \u{b7}  eventid {eid}  \u{b7}  {} steps",
            nm(Some(&dev)),
            e.step_count
        ));
        for s in &e.steps {
            line(s, 1, &mut out, names, &nm);
        }
    }
    out.join("\n")
}

/// (device id, event id) to description, out of a `GetItems` reply. On OS 4 the steps live
/// in `GetAllCodeItems` but the event descriptions live only here.
///
/// Only an item's own `<events>` count. (The Python engine also reads the events of the
/// items nested under it, which gives a container the descriptions of its devices.)
pub fn event_name_map(items_root: &Element) -> HashMap<(String, String), String> {
    fn own_events<'a>(item: &'a Element, out: &mut Vec<&'a Element>) {
        for c in &item.children {
            match c.name.as_str() {
                "subitems" => {}
                "events" => out.extend(c.children_named("event")),
                _ => own_events(c, out),
            }
        }
    }
    let mut m = HashMap::new();
    for it in items_root.iter("item") {
        let Some(did) = it.child_text("id").map(str::trim).filter(|t| !t.is_empty()) else {
            continue;
        };
        let mut events = Vec::new();
        own_events(it, &mut events);
        for ev in events {
            let Some(eid) = ev.child_text("id").map(str::trim).filter(|t| !t.is_empty()) else {
                continue;
            };
            let desc = ev
                .child_text("description")
                .filter(|d| !d.trim().is_empty())
                .or_else(|| ev.child_text("name"))
                .unwrap_or("")
                .trim();
            if !desc.is_empty() {
                m.insert((did.to_string(), eid.to_string()), desc.to_string());
            }
        }
    }
    m
}

/// `device,variable` to name, out of a `GetVariables` reply.
pub fn var_name_map(variables_root: &Element) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for v in variables_root.find_all(".//variable") {
        let dev = v.attr("deviceid").or_else(|| v.child_text("deviceid"));
        let vid = v
            .attr("variableid")
            .or_else(|| v.attr("id"))
            .or_else(|| v.child_text("id"));
        let name = v.attr("name").or_else(|| v.child_text("name"));
        if let (Some(dev), Some(vid), Some(name)) = (dev, vid, name) {
            if !dev.is_empty() && !vid.is_empty() && !name.is_empty() {
                m.insert(format!("{dev},{vid}"), name.to_string());
            }
        }
    }
    m
}

// ---------------------------------------------------------------------------------------
// agents

/// Parse XML that is stored as the escaped text of another element. Never fails: anything
/// that is not well formed is `None`.
pub fn unescape_state(text: Option<&str>) -> Option<Element> {
    let text = text?;
    if text.trim().is_empty() {
        return None;
    }
    Element::parse(text).ok().or_else(|| Element::parse(&unescape(text)).ok())
}

/// The parsed `<state>` of an item, whether it is stored as escaped text or as elements.
fn state_of(item: &Element) -> Option<Element> {
    let st = item.child("state")?;
    match st.children.first() {
        Some(inner) if st.text.trim().is_empty() => Some(inner.clone()),
        _ => unescape_state(Some(&st.text)),
    }
}

fn find_self_or_below<'a>(e: &'a Element, name: &'a str) -> Option<&'a Element> {
    e.iter(name).next()
}

fn text_or_attr(e: &Element, key: &str) -> Option<String> {
    e.attr(key).or_else(|| e.child_text(key)).map(str::to_string)
}

/// The agents of the project (items of type 9) as JSON: Advanced Lighting scenes, Scheduler
/// entries, Timers, Intercom stations. `items_root` must be a full `GetItems` reply (with
/// the `<state>` blobs; Composer's lighter filter drops them).
pub fn decode_agents(items_root: &Element) -> Vec<Value> {
    let mut out = Vec::new();
    for it in items_root.iter("item") {
        if it.child_text("type").map(str::trim) != Some("9") {
            continue;
        }
        let mut entry = json!({
            "id": it.child_text("id"),
            "name": it.child_text("name").unwrap_or("").trim(),
            "config": it.find_text(".//config_data_file").unwrap_or("").to_lowercase(),
            "kind": "Agent",
        });
        let st = state_of(it);
        let mut state_values: HashMap<String, Element> = HashMap::new();
        if let Some(svroot) = it.child("state_values") {
            for v in svroot.children_named("value") {
                if let (Some(nm), Some(p)) = (v.attr("name"), unescape_state(Some(&v.text))) {
                    state_values.insert(nm.to_string(), p);
                }
            }
        }
        // Advanced Lighting scenes
        if let Some(st) = st.as_ref().filter(|s| s.find(".//AdvScene").is_some()) {
            let scenes: Vec<Value> = st
                .find_all(".//AdvScene")
                .into_iter()
                .map(|s| {
                    let members: Vec<Value> = s
                        .find_all(".//AdvSceneMember")
                        .into_iter()
                        .map(|m| {
                            let el = m.find(".//element");
                            json!({
                                "device": m.attr("device_id").or_else(|| m.child_text("device_id")).or_else(|| m.child_text("deviceid")),
                                "level": el.and_then(|e| e.child_text("level")),
                                "rate": el.and_then(|e| e.child_text("levelRate")),
                            })
                        })
                        .collect();
                    json!({ "name": s.child_text("name"), "scene_id": s.child_text("scene_id"), "members": members })
                })
                .collect();
            entry["kind"] = json!("Advanced Lighting");
            entry["scenes"] = json!(scenes);
            out.push(entry);
            continue;
        }
        // Scheduler
        if let Some(sched) = state_values.get("entry_data").filter(|s| s.find(".//entry").is_some()) {
            let entries: Vec<Value> = sched
                .find_all(".//entry")
                .into_iter()
                .map(|e| {
                    let (start, rep) = (e.child("start"), e.child("repeat"));
                    json!({
                        "eventid": e.child_text("eventid"),
                        "desc": e.child_text("description"),
                        "enabled": e.child_text("enabled"),
                        "offset_type": start.and_then(|s| s.child_text("offset")),
                        "offset_minutes": start.and_then(|s| s.child_text("offset_minutes")),
                        "freq": rep.and_then(|r| r.child_text("frequency")),
                        "daymask": rep.and_then(|r| r.child_text("daymask")),
                    })
                })
                .collect();
            entry["kind"] = json!("Scheduler");
            entry["entries"] = json!(entries);
            out.push(entry);
            continue;
        }
        // Timer agent
        if let Some(st) = st.as_ref().filter(|s| s.find(".//timer").is_some()) {
            let timers: Vec<Value> = st
                .find_all(".//timer")
                .into_iter()
                .map(|t| {
                    json!({
                        "name": text_or_attr(t, "name"),
                        "id": t.attr("id"),
                        "ms": text_or_attr(t, "timeval"),
                        "repeating": t.attr("repeating"),
                    })
                })
                .collect();
            entry["kind"] = json!("Timer");
            entry["timers"] = json!(timers);
            out.push(entry);
            continue;
        }
        // Intercom
        if let Some(ia) = st.as_ref().and_then(|s| find_self_or_below(s, "intercom_agent")) {
            let stations: Vec<Value> = ia
                .find_all(".//device")
                .into_iter()
                .map(|d| {
                    json!(d
                        .child_text("room")
                        .filter(|r| !r.is_empty())
                        .or_else(|| d.child_text("deviceId")))
                })
                .collect();
            entry["kind"] = json!("Communication/Intercom");
            entry["stations"] = json!(stations);
            out.push(entry);
            continue;
        }
        out.push(entry);
    }
    out
}

fn py(v: &Value) -> String {
    match v {
        Value::Null => "None".to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The agents as readable text. `names`: item id to item name.
pub fn render_agents(agents: &[Value], names: &HashMap<String, String>) -> String {
    let empty: Vec<Value> = Vec::new();
    let list = |a: &Value, key: &str| a.get(key).and_then(Value::as_array).cloned().unwrap_or_else(|| empty.clone());
    let mut out: Vec<String> = Vec::new();
    for a in agents {
        out.push(format!(
            "\n\u{2501} {}: {} (item {})",
            a["kind"].as_str().unwrap_or("Agent"),
            py(&a["name"]),
            py(&a["id"])
        ));
        for s in list(a, "scenes") {
            let members = s["members"].as_array().cloned().unwrap_or_default();
            out.push(format!(
                "   Scene \"{}\" (id {}): {} lights",
                py(&s["name"]),
                py(&s["scene_id"]),
                members.len()
            ));
            for m in members.iter().take(12) {
                let dev = py(&m["device"]);
                let dn = names.get(&dev).cloned().unwrap_or_else(|| format!("device {dev}"));
                let rate = m["rate"].as_str().filter(|r| !r.is_empty());
                let r = rate.map(|r| format!(", {r}ms fade")).unwrap_or_default();
                out.push(format!("       - {dn} -> {}%{r}", py(&m["level"])));
            }
            if members.len() > 12 {
                out.push(format!("       ... and {} more", members.len() - 12));
            }
        }
        for e in list(a, "entries") {
            let ot = match e["offset_type"].as_str() {
                Some("0") => "clock time".to_string(),
                Some("1") => "sunrise".to_string(),
                Some("2") => "sunset".to_string(),
                _ => py(&e["offset_type"]),
            };
            let offtxt = match e["offset_minutes"].as_str() {
                Some(off) if !off.is_empty() && off != "0" => format!(" {off}min offset"),
                _ => String::new(),
            };
            let fr = match e["freq"].as_str() {
                Some("0") => "once".to_string(),
                Some("1") => "daily".to_string(),
                Some("2") => "weekly".to_string(),
                Some("3") => "monthly".to_string(),
                Some("4") => "yearly".to_string(),
                _ => py(&e["freq"]),
            };
            let en = if e["enabled"].as_str() == Some("True") { "" } else { " [disabled]" };
            out.push(format!(
                "   Schedule {}: {} \u{2014} at {ot}{offtxt}, {fr}{en}",
                py(&e["eventid"]),
                py(&e["desc"])
            ));
        }
        for t in list(a, "timers") {
            let rep = if t["repeating"].as_str() == Some("True") { " repeating" } else { "" };
            out.push(format!("   Timer \"{}\": {}ms{rep}", py(&t["name"]), py(&t["ms"])));
        }
        let stations: Vec<String> = list(a, "stations")
            .iter()
            .filter_map(|x| x.as_str().filter(|s| !s.is_empty()).map(str::to_string))
            .collect();
        if !stations.is_empty() {
            out.push(format!("   Intercom stations: {}", stations.join(", ")));
        }
    }
    out.join("\n")
}

// ---------------------------------------------------------------------------------------
// offline .c4p

/// Scene and timer definitions out of the agent `<state>` blocks of a `.c4p` project.
/// Loose on purpose: a block that cannot be read is listed under `other`.
pub fn surface_agents(root: &Element) -> Value {
    let (mut scenes, mut timers, mut other) = (Vec::new(), Vec::new(), Vec::new());
    for st in root.iter("state") {
        let el = match st.children.first() {
            Some(inner) if st.text.trim().is_empty() => Some(inner.clone()),
            _ => unescape_state(Some(&st.text)),
        };
        let Some(el) = el else { continue };
        let tag = el.name.to_lowercase();
        let mut summary = json!({
            "root_tag": el.name,
            "name": el.child_text("name").or_else(|| el.attr("name")),
            "children": el.children.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
        });
        if tag.contains("scene") || el.find(".//scene").is_some() {
            let members: Vec<Value> = el
                .descendants()
                .filter(|m| matches!(m.name.to_lowercase().as_str(), "element" | "member" | "device" | "light" | "item"))
                .map(|m| {
                    if m.attrs.is_empty() {
                        json!({ "text": m.text.trim() })
                    } else {
                        Value::Object(m.attrs.iter().map(|(k, v)| (k.clone(), json!(v))).collect())
                    }
                })
                .collect();
            summary["members"] = json!(members);
            scenes.push(summary);
        } else if tag.contains("timer") || tag.contains("schedul") {
            timers.push(summary);
        } else {
            other.push(summary);
        }
    }
    json!({ "scenes": scenes, "timers": timers, "other": other })
}

/// Largest `project.xml` that is unpacked from a `.c4p` (the archive is untrusted).
const MAX_PROJECT_XML: u64 = 512 * 1024 * 1024;

/// Read an offline `.c4p` project (a ZIP) without a controller: its events and steps and
/// what its agent state holds. The archive is untrusted: the one member `project.xml` is
/// read by name into memory, nothing is unpacked to disk and nothing in it is run.
pub fn read_c4p(path: &std::path::Path) -> AreaResult<Value> {
    let file = std::fs::File::open(path)
        .map_err(|e| AreaError::not_found(format!("Cannot open {}: {e}", path.display())))?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| AreaError::bad_request(format!("{} is not a .c4p project (not a ZIP file): {e}", path.display())))?;
    let member = zip
        .file_names()
        .filter_map(Result::ok)
        .find(|n| {
            n.replace('\\', "/")
                .rsplit('/')
                .next()
                .is_some_and(|base| base.eq_ignore_ascii_case("project.xml"))
        })
        .map(|n| n.into_owned())
        .ok_or_else(|| AreaError::bad_request("There is no project.xml inside this .c4p file."))?;
    let mut data = Vec::new();
    {
        let entry = zip
            .by_name(&member)
            .map_err(|e| AreaError::bad_request(format!("Cannot read project.xml from the .c4p file: {e}")))?;
        if entry.size() > MAX_PROJECT_XML {
            return Err(AreaError::bad_request("The project.xml inside this .c4p file is too large to read."));
        }
        entry
            .take(MAX_PROJECT_XML)
            .read_to_end(&mut data)
            .map_err(|e| AreaError::bad_request(format!("Cannot unpack project.xml: {e}")))?;
    }
    let text = String::from_utf8_lossy(&data);
    let root = Element::parse(&text)
        .map_err(|e| AreaError::bad_request(format!("project.xml in this .c4p file is not valid XML: {e}")))?;
    let events = decode_events(root.find(".//event_mgr").unwrap_or(&root), false);
    let step_count: usize = events.iter().map(|e| e.step_count).sum();
    Ok(json!({
        "source": path.display().to_string(),
        "events": events.iter().map(EventScript::to_json).collect::<Vec<_>>(),
        "step_count": step_count,
        "agents": surface_agents(&root),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = r##"<c4soap name="GetAllCodeItems" result="1"><event_mgr>
      <event><deviceid>40</deviceid><eventid>2</eventid>
        <codeitem><id>0</id><device>0</device><type>1</type><display></display><subitems>
          <codeitem><id>7</id><device>41</device><type>2</type>
            <display>#!"If {VNAME} is 2";VNAME="VNAME:100001,5"</display>
            <cmdcond><deviceconditional owneridtype="variable" owneriditem="5" name="=="><param name="value" type="int">2</param></deviceconditional></cmdcond>
            <subitems>
              <codeitem><id>8</id><device>41</device><type>1</type><display>Turn NAME on</display>
                <cmdcond><devicecommand owneridtype="" owneriditem="-1"><command>ON</command><params/></devicecommand></cmdcond>
                <subitems/><enabled>True</enabled></codeitem>
              <codeitem><id>9</id><device>41</device><type>1</type><display></display>
                <cmdcond><devicecommand owneridtype="" owneriditem="-1"><command>SET_LEVEL</command><params>
                  <param><name>LEVEL</name><value type="INTEGER"><static>60</static></value></param>
                  <param><name>MSG</name><value type="STRING"><variable><deviceid>100001</deviceid><variableid>5</variableid></variable></value></param>
                </params></devicecommand></cmdcond>
                <subitems/><enabled>False</enabled></codeitem>
            </subitems><enabled>True</enabled></codeitem>
          <codeitem><id>10</id><device>0</device><type>4</type><display>Else</display><subitems>
            <codeitem><id>11</id><device>100001</device><type>1</type><display></display>
              <cmdcond><devicecommand owneridtype="variable" owneriditem="5" name="="><param name="value" type="int">1</param></devicecommand></cmdcond>
              <subitems/><enabled>True</enabled></codeitem>
          </subitems><enabled>True</enabled></codeitem>
        </subitems><enabled>True</enabled></codeitem>
      </event>
      <event><deviceid>40</deviceid><eventid>3</eventid>
        <codeitem><id>0</id><device>0</device><type>1</type><display></display><subitems/></codeitem>
      </event>
    </event_mgr></c4soap>"##;

    fn names() -> Names {
        let mut n = Names::default();
        n.items.insert("40".into(), "Hall Keypad".into());
        n.items.insert("41".into(), "Hall Light".into());
        n.variables.insert("100001,5".into(), "Mode".into());
        n.events
            .insert(("40".into(), "2".into()), "When NAME button is pressed".into());
        n
    }

    #[test]
    fn decodes_and_renders_like_the_python_engine() {
        let root = Element::parse(CODE).unwrap();
        let events = decode_events(&root, false);
        assert_eq!(events.len(), 1, "the empty event is left out");
        assert_eq!(events[0].step_count, 5);
        assert_eq!(decode_events(&root, true).len(), 2);
        let text = render(&events, &names());
        let want = "\n\u{2501} EVENT  device Hall Keypad (40)  \u{b7}  \"When Hall Keypad button is pressed\"  \u{b7}  eventid 2  \u{b7}  5 steps\n    \
                    IF If Mode is 2:\n        \
                    \u{2022} Turn Hall Light on\n        \
                    \u{2022} <cmd SET_LEVEL p=LEVEL=60,MSG=VNAME:100001,5>  [disabled]\n    \
                    ELSE:\n        \
                    \u{2022} <cmd var#5 = p=value=1>";
        assert_eq!(text, want);
    }

    #[test]
    fn json_shape_matches_python() {
        let root = Element::parse(CODE).unwrap();
        let j = decode_events(&root, false)[0].to_json();
        assert_eq!(j["deviceid"], "40");
        let iff = &j["steps"][0];
        assert_eq!(iff["kind"], "if");
        assert_eq!(iff["var_refs"]["VNAME"], "100001,5");
        assert_eq!(iff["cond"]["op"], "==");
        assert_eq!(iff["cond"]["params"][0], json!(["value", "int", "2"]));
        assert_eq!(iff["children"][1]["cmd"]["command"], "SET_LEVEL");
        assert_eq!(iff["children"][1]["enabled"], false);
    }

    #[test]
    fn unlabelled_condition_and_missing_names() {
        let cond = StepCond {
            owner: Some("-1".into()),
            op: Some("LOAD_ON".into()),
            ..StepCond::default()
        };
        assert_eq!(render_cond(Some(&cond)), "<cond -1 LOAD_ON>");
        assert_eq!(render_cmd(None), "");
        let root = Element::parse(CODE).unwrap();
        let text = render(&decode_events(&root, false), &Names::default());
        assert!(text.contains("device dev#40 (40)"));
        assert!(text.contains("IF If $100001,5 is 2:"));
        assert!(text.contains("Turn dev#41 on"));
    }

    const ITEMS: &str = r#"<c4soap name="GetItems" result="1"><systemitems>
      <item><id>1</id><name>Project</name><type>1</type><subitems>
        <item><id>100002</id><name>Advanced Lighting</name><type>9</type>
          <itemdata><config_data_file>Control4_Agent_AdvancedLighting.c4i</config_data_file></itemdata>
          <state>&lt;scenes&gt;&lt;AdvScene&gt;&lt;name&gt;Evening&lt;/name&gt;&lt;scene_id&gt;3&lt;/scene_id&gt;&lt;all_members&gt;&lt;AdvSceneMember device_id="41"&gt;&lt;element&gt;&lt;level&gt;40&lt;/level&gt;&lt;levelRate&gt;2000&lt;/levelRate&gt;&lt;/element&gt;&lt;/AdvSceneMember&gt;&lt;/all_members&gt;&lt;/AdvScene&gt;&lt;/scenes&gt;</state>
        </item>
        <item><id>100100</id><name>Scheduler</name><type>9</type>
          <state_values><value name="entry_data">&lt;entries&gt;&lt;entry&gt;&lt;eventid&gt;12&lt;/eventid&gt;&lt;description&gt;Porch on&lt;/description&gt;&lt;enabled&gt;False&lt;/enabled&gt;&lt;start&gt;&lt;offset&gt;2&lt;/offset&gt;&lt;offset_minutes&gt;-15&lt;/offset_minutes&gt;&lt;/start&gt;&lt;repeat&gt;&lt;frequency&gt;1&lt;/frequency&gt;&lt;daymask&gt;127&lt;/daymask&gt;&lt;/repeat&gt;&lt;/entry&gt;&lt;/entries&gt;</value></state_values>
        </item>
        <item><id>100003</id><name>Timer</name><type>9</type>
          <state><timers><timer name="Fan off" id="1" timeval="600000" repeating="True"/></timers></state>
        </item>
        <item><id>100004</id><name>Other</name><type>9</type></item>
        <item><id>41</id><name>Hall Light</name><type>7</type></item>
      </subitems></item></systemitems></c4soap>"#;

    #[test]
    fn agents_decode_and_render() {
        let root = Element::parse(ITEMS).unwrap();
        let agents = decode_agents(&root);
        assert_eq!(agents.len(), 4);
        assert_eq!(agents[0]["kind"], "Advanced Lighting");
        assert_eq!(agents[0]["config"], "control4_agent_advancedlighting.c4i");
        assert_eq!(agents[0]["scenes"][0]["members"][0]["level"], "40");
        assert_eq!(agents[1]["kind"], "Scheduler");
        assert_eq!(agents[2]["kind"], "Timer");
        assert_eq!(agents[3]["kind"], "Agent");
        let mut names = HashMap::new();
        names.insert("41".to_string(), "Hall Light".to_string());
        let text = render_agents(&agents, &names);
        assert!(text.contains("\u{2501} Advanced Lighting: Advanced Lighting (item 100002)"));
        assert!(text.contains("   Scene \"Evening\" (id 3): 1 lights"));
        assert!(text.contains("       - Hall Light -> 40%, 2000ms fade"));
        assert!(text.contains("   Schedule 12: Porch on \u{2014} at sunset -15min offset, daily [disabled]"));
        assert!(text.contains("   Timer \"Fan off\": 600000ms repeating"));
    }

    #[test]
    fn reads_a_c4p_archive_by_member_name_only() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("demo.c4p");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("Folder/Project.XML", o).unwrap();
        let inner = CODE.replace("<c4soap name=\"GetAllCodeItems\" result=\"1\">", "<project>").replace("</c4soap>", "<state>&lt;timer_agent&gt;&lt;name&gt;T&lt;/name&gt;&lt;/timer_agent&gt;</state></project>");
        z.write_all(inner.as_bytes()).unwrap();
        z.finish().unwrap();
        let res = read_c4p(&path).unwrap();
        assert_eq!(res["step_count"], 5);
        assert_eq!(res["events"][0]["eventid"], "2");
        assert_eq!(res["agents"]["timers"][0]["root_tag"], "timer_agent");

        let not_zip = dir.path().join("bad.c4p");
        std::fs::write(&not_zip, b"hello").unwrap();
        assert_eq!(read_c4p(&not_zip).unwrap_err().code, "bad_request");
        assert_eq!(read_c4p(&dir.path().join("missing.c4p")).unwrap_err().code, "not_found");
    }
}
