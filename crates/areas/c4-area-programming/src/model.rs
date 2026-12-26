//! The programming model: one decoded step, the names it needs, and the plain-English line
//! Composer shows for it. A port of `engine/program_model.py` (`parse_codeitem`, `render`),
//! with Composer's own naming (`Room->Device`, `Variables->Name`).

use std::collections::HashMap;

use c4_ctx::c4_core::decode::Variable;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, Items, Value};
use once_cell::sync::Lazy;
use regex::Regex;

use crate::script::{Line, OPERATOR};

/// Device id Composer stores on Delay, Stop and Break steps.
pub const PROGRAMMING_CONTROL: i64 = 100_000;
/// Device id that owns the project's own variables.
pub const VARIABLES_AGENT: i64 = 100_001;

static ALIAS: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(\w+)="(\w+):([^"]*)""#).unwrap());
static TEMPLATE: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?s)^#!"(.*?)"(;|$)"#).unwrap());
static NAME_TOKEN: Lazy<Regex> = Lazy::new(|| Regex::new(r"\bNAME\b").unwrap());
static BUTTON_TOKEN: Lazy<Regex> = Lazy::new(|| Regex::new(r"BTN_ID=(\d+)").unwrap());
static SCENE_TOKEN: Lazy<Regex> = Lazy::new(|| Regex::new(r"SCENE_ID=(\d+)").unwrap());

/// Everything needed to turn ids into the names Composer prints.
#[derive(Clone)]
pub struct Names {
    items: HashMap<i64, (String, i64, i64)>,
    vars: HashMap<(i64, i64), String>,
    /// Advanced Lighting scenes by id.
    pub scenes: HashMap<i64, String>,
    /// The buttons of keypads: `(number, name)`.
    pub buttons: HashMap<i64, Vec<(i64, String)>>,
    /// Id of the project item.
    pub root: i64,
}

/// A device with one part is one thing on screen, under the name of that part. Its driver keeps the name from its file,
/// also when the device is renamed: nobody would know it in a line that addresses the driver.
pub fn shown_name(n: &c4_ctx::c4_core::decode::ItemNode) -> &str {
    match &n.children[..] { [part] if n.item_type == 6 && part.item_type == 7 => &part.name, _ => &n.name }
}

impl Names {
    /// Build the lookup from the item tree, the variables and the lighting scenes.
    pub fn new(items: &Items, vars: &[Variable], scenes: &[(i64, String)]) -> Names {
        let mut map = HashMap::new();
        let mut root = 1;
        for n in items.all() {
            if n.item_type == 1 {
                root = n.id;
            }
            map.insert(n.id, (shown_name(n).to_string(), n.item_type, n.parent));
        }
        Names {
            items: map,
            vars: vars.iter().map(|v| ((v.device_id, v.variable_id), v.name.clone())).collect(),
            scenes: scenes.iter().cloned().collect(),
            root,
            buttons: HashMap::new(),
        }
    }

    /// The same from the parts of a project file: `(id, name, type, id of what it is in)`.
    pub fn from_parts(items: Vec<(i64, String, i64, i64)>, vars: Vec<((i64, i64), String)>, scenes: Vec<(i64, String)>) -> Names {
        let root = items.iter().find(|i| i.2 == 1).map_or(1, |i| i.0);
        // The same rule as in `shown_name`.
        let mut parts: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
        for (_, name, ty, up) in &items { parts.entry(*up).or_default().push((*ty, name.clone())) }
        let items = items.into_iter().map(|(id, name, ty, up)| (id, match parts.get(&id).map(|l| &l[..]) { Some([(7, part)]) if ty == 6 => part.clone(), _ => name }, ty, up));
        Names { items: items.map(|(id, name, ty, up)| (id, (name, ty, up))).collect(), vars: vars.into_iter().collect(), scenes: scenes.into_iter().collect(), buttons: HashMap::new(), root }
    }

    /// The bare name of an item.
    pub fn item_name(&self, id: i64) -> Option<&str> {
        self.items.get(&id).map(|t| t.0.as_str())
    }

    /// The room an item sits in, if any.
    pub fn room_of(&self, id: i64) -> Option<i64> {
        let mut cur = id;
        for _ in 0..12 {
            let (_, ty, parent) = self.items.get(&cur)?;
            if *ty == 8 {
                return Some(cur);
            }
            cur = *parent;
        }
        None
    }

    /// Composer's name for a device in a script: `Room->Device`, or the bare name for a
    /// room, an agent or the project.
    pub fn device_path(&self, id: i64) -> String {
        if id == PROGRAMMING_CONTROL {
            return "Programming Control".into();
        }
        if id == VARIABLES_AGENT {
            return "Variables".into();
        }
        match self.items.get(&id) {
            None => format!("Device {id}"),
            Some((name, ty, _)) => {
                if *ty == 8 {
                    return name.clone();
                }
                match self.room_of(id).and_then(|r| self.item_name(r)) {
                    Some(room) => format!("{room}->{name}"),
                    None => name.clone(),
                }
            }
        }
    }

    /// Composer's name for a variable: `Variables->Name` or `Room->Device->Name`.
    pub fn var_path(&self, device: i64, variable: i64) -> String {
        let name = self
            .vars
            .get(&(device, variable))
            .cloned()
            .unwrap_or_else(|| format!("variable {variable}"));
        format!("{}->{}", self.device_path(device), name)
    }
}

/// One `<param>` of a stored command or condition, in any of its three wire forms.
pub struct StepParam {
    pub name: String,
    pub ty: String,
    pub value: String,
    /// Set when the value is read from a variable at run time.
    pub variable: Option<(i64, i64)>,
}

fn one_param(p: &Element) -> StepParam {
    let name = p
        .attr("name")
        .map(str::to_string)
        .or_else(|| p.child_text("name").map(|t| t.trim().to_string()))
        .unwrap_or_default();
    if let Some(val) = p.child("value") {
        let ty = val.attr("type").unwrap_or("").to_string();
        if let Some(var) = val.child("variable") {
            let dev = var.child_text("deviceid").and_then(|t| t.trim().parse().ok()).unwrap_or(0);
            let id = var.child_text("variableid").and_then(|t| t.trim().parse().ok()).unwrap_or(0);
            return StepParam { name, ty, value: String::new(), variable: Some((dev, id)) };
        }
        let value = match val.child("static") {
            Some(s) if s.children.is_empty() => s.text.trim().to_string(),
            Some(s) => s.inner_xml(),
            None => val.text.trim().to_string(),
        };
        return StepParam { name, ty, value, variable: None };
    }
    StepParam {
        name,
        ty: p.attr("type").unwrap_or("").to_string(),
        value: p.text.trim().to_string(),
        variable: None,
    }
}

/// The decoded `<devicecommand>` or `<deviceconditional>` of a step.
pub struct CmdCond {
    /// `devicecommand` or `deviceconditional`.
    pub tag: String,
    /// `<command>` token, or the `<name>` of a device condition.
    pub name: String,
    /// The operator of a variable step (`=`, `+`, `==`, ...), from the `name` attribute.
    pub op: String,
    pub owner_type: String,
    pub owner: String,
    /// `<conditional>EQUAL</conditional>` of a compare condition.
    pub logic: String,
    pub params: Vec<StepParam>,
}

/// Decode what is inside `<cmdcond>`. `None` for an empty one (Else, the root shell).
pub fn parse_cmdcond(xml: &str) -> Option<CmdCond> {
    if xml.trim().is_empty() {
        return None;
    }
    let el = Element::parse(xml).ok()?;
    if el.name != "devicecommand" && el.name != "deviceconditional" {
        return None;
    }
    let src = el.child("params").unwrap_or(&el);
    let name = if el.name == "devicecommand" {
        el.child_text("command").unwrap_or("")
    } else {
        el.child_text("name").unwrap_or("")
    };
    Some(CmdCond {
        tag: el.name.clone(),
        name: name.trim().to_string(),
        op: el.attr("name").unwrap_or("").to_string(),
        owner_type: el.attr("owneridtype").unwrap_or("").to_string(),
        owner: el.attr("owneriditem").unwrap_or("").to_string(),
        logic: el.child_text("conditional").unwrap_or("").trim().to_string(),
        params: src.children_named("param").map(one_param).collect(),
    })
}

/// `action`, `if`, `while` or `else`.
pub fn kind_name(kind: i64) -> &'static str {
    match kind {
        1 => "action",
        2 => "if",
        3 => "while",
        4 => "else",
        5 => "comment",
        6 => "operator",
        _ => "other",
    }
}

/// Composer's words between a variable and what it is compared with, and how a person says it. Longest first.
const PLAIN: [(&str, &str); 6] = [("GREATER THAN OR EQUAL TO", "is at least"), ("LESS THAN OR EQUAL TO", "is at most"), ("NOT EQUAL TO", "is not"), ("GREATER THAN", "is above"), ("LESS THAN", "is below"), ("EQUAL TO", "is")];

/// The sentence for a stored label: fills `{VNAME}` variable names, `NAME` (the target
/// device) and `SCENE_ID=n` (the lighting scene's name).
pub fn render_display(display: &str, device: i64, names: &Names) -> String {
    let mut label = display.to_string();
    if let Some(m) = TEMPLATE.captures(display) {
        label = m.get(1).map(|g| g.as_str().to_string()).unwrap_or_default();
        // Before the names are filled in: a name or a text can hold these words too.
        if let Some((his, ours)) = PLAIN.iter().map(|w| (format!("}} {} ", w.0), format!("}} {} ", w.1))).find(|w| label.contains(&w.0)) { label = label.replacen(&his, &ours, 1) }
        for a in ALIAS.captures_iter(display) {
            let alias = &a[1];
            let kind = &a[2];
            let arg = &a[3];
            let ids: Vec<i64> = arg.split(',').filter_map(|t| t.trim().parse().ok()).collect();
            let text = match (kind, ids.as_slice()) {
                ("VNAME" | "VAR", [d, v]) => names.var_path(*d, *v),
                ("RNAME" | "DNAME" | "DEV", [r]) => names.device_path(*r),
                _ => arg.to_string(),
            };
            label = label.replace(&format!("{{{alias}}}"), &text);
        }
        label = label.replace("\\{", "{").replace("\\}", "}").replace("\\\\", "\\");
    }
    if NAME_TOKEN.is_match(&label) {
        let dev = names.device_path(device);
        label = NAME_TOKEN.replace_all(&label, regex::NoExpand(&dev)).into_owned();
    }
    if label.contains("SCENE_ID=") {
        label = SCENE_TOKEN
            .replace_all(&label, |c: &regex::Captures| {
                let id: i64 = c[1].parse().unwrap_or(-1);
                names.scenes.get(&id).cloned().unwrap_or_else(|| format!("scene {id}"))
            })
            .into_owned();
    }
    if label.contains("BTN_ID=") {
        label = BUTTON_TOKEN.replace_all(&label, |c: &regex::Captures| {
            let n: i64 = c[1].parse().unwrap_or(-1);
            names.buttons.get(&device).and_then(|l| l.iter().find(|b| b.0 == n)).map_or_else(|| format!("button {n}"), |b| b.1.clone())
        }).into_owned();
    }
    label.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A line for a step that has no stored label (the Python `render_cmd` / `render_cond`).
fn fallback_text(cc: &CmdCond, names: &Names) -> String {
    let params: Vec<String> = cc
        .params
        .iter()
        .map(|p| {
            let v = match p.variable {
                Some((d, v)) => names.var_path(d, v),
                None => p.value.clone(),
            };
            if p.name.is_empty() {
                v
            } else {
                format!("{}={}", p.name, v)
            }
        })
        .collect();
    let tail = if params.is_empty() { String::new() } else { format!(" ({})", params.join(", ")) };
    if cc.owner_type == "variable" {
        return format!("variable {} {}{}", cc.owner, cc.op, tail);
    }
    format!("{}{}", if cc.name.is_empty() { "?" } else { &cc.name }, tail)
}

fn cc_json(cc: &CmdCond, names: &Names) -> Value {
    json!({
        "name": cc.name,
        "op": cc.op,
        "owner_type": cc.owner_type,
        "owner": cc.owner,
        "logic": cc.logic,
        "params": cc.params.iter().map(|p| json!({
            "name": p.name,
            "type": p.ty,
            "value": p.value,
            "variable": p.variable.map(|(d, v)| json!({ "device": d, "id": v, "name": names.var_path(d, v) })),
        })).collect::<Vec<_>>(),
    })
}

/// The stored label without its leading "If " or "While ".
pub fn bare(display: &str) -> String {
    let d = display.trim();
    for p in ["If ", "While "] {
        if let Some(r) = d.strip_prefix(p) {
            return r.to_string();
        }
        if let Some(r) = d.strip_prefix("#!\"").and_then(|r| r.strip_prefix(p)) {
            return format!("#!\"{r}");
        }
    }
    d.to_string()
}
/// The stored label with "If " or "While " in front, whatever stood there before.
pub fn with_word(display: &str, word: &str) -> String {
    let d = bare(display);
    match d.strip_prefix("#!\"") {
        Some(r) => format!("#!\"{word} {r}"),
        None => format!("{word} {d}"),
    }
}

/// A condition with its brackets. The Director stores tests joined by AND and OR without
/// brackets, AND first; this is the same condition the way a person would write it.
#[derive(Debug, Clone, PartialEq)]
pub enum Cond {
    One(Line),
    All(Vec<Cond>),
    Any(Vec<Cond>),
}
impl Cond {
    /// The condition of a stored If or While.
    pub fn of(l: &Line) -> Cond {
        let first = Line { kind: 2, device: l.device, display: bare(&l.display), xml: l.xml.clone(), enabled: true, ..Default::default() };
        let mut terms = vec![vec![first]];
        let mut or = false;
        for t in &l.expr {
            if t.kind == OPERATOR {
                or = t.display.trim().eq_ignore_ascii_case("or");
            } else {
                let t = Line { id: 0, display: bare(&t.display), expr: vec![], steps: vec![], ..t.clone() };
                if or { terms.push(vec![t]) } else { terms.last_mut().unwrap().push(t) }
            }
        }
        Cond::from_terms(terms)
    }
    fn from_terms(terms: Vec<Vec<Line>>) -> Cond {
        let key = |l: &Line| (l.device, crate::script::norm(&l.xml));
        let one = |v: Vec<Cond>, all: bool| if v.len() == 1 { v.into_iter().next().unwrap() } else if all { Cond::All(v) } else { Cond::Any(v) };
        let ones = |t: Vec<Line>, all: bool| one(t.into_iter().map(Cond::One).collect(), all);
        if terms.len() == 1 {
            return ones(terms.into_iter().next().unwrap(), true);
        }
        if terms.iter().all(|t| t.len() == 1) {
            return ones(terms.into_iter().flatten().collect(), false);
        }
        // Every choice of one test per bracket: that is (A or B) and (C or D), multiplied out.
        let n = terms[0].len();
        if terms.iter().all(|t| t.len() == n) {
            let mut cols: Vec<Vec<Line>> = vec![vec![]; n];
            for t in &terms {
                for (c, l) in cols.iter_mut().zip(t) {
                    if !c.iter().any(|x| key(x) == key(l)) { c.push(l.clone()) }
                }
            }
            let mut seen: Vec<Vec<_>> = terms.iter().map(|t| t.iter().map(key).collect()).collect();
            seen.sort();
            seen.dedup();
            if cols.iter().map(Vec::len).product::<usize>() == terms.len() && seen.len() == terms.len() {
                return one(cols.into_iter().map(|c| ones(c, false)).collect(), true);
            }
        }
        // Tests that stand in every group: A and (B or (C and D)).
        let common: Vec<Line> = terms[0].iter().filter(|l| terms.iter().all(|t| t.iter().any(|x| key(x) == key(l)))).cloned().collect();
        if !common.is_empty() {
            let rest: Vec<Vec<Line>> = terms.iter().map(|t| t.iter().filter(|x| !common.iter().any(|c| key(c) == key(x))).cloned().collect()).collect();
            if rest.iter().all(|r| !r.is_empty()) {
                let mut v: Vec<Cond> = common.into_iter().map(Cond::One).collect();
                v.push(Cond::Any(rest.into_iter().map(|r| ones(r, true)).collect()));
                return Cond::All(v);
            }
        }
        Cond::Any(terms.into_iter().map(|t| ones(t, true)).collect())
    }
    /// Multiplied out: groups joined by OR, tests in a group joined by AND.
    pub fn terms(&self) -> Vec<Vec<Line>> {
        match self {
            Cond::One(l) => vec![vec![l.clone()]],
            Cond::Any(v) => v.iter().flat_map(Cond::terms).collect(),
            Cond::All(v) => v.iter().fold(vec![vec![]], |acc: Vec<Vec<Line>>, c| {
                let t = c.terms();
                if acc.len() * t.len() > 64 { return vec![vec![]; 65] }
                acc.iter().flat_map(|a| t.iter().map(|b| a.iter().chain(b).cloned().collect())).collect()
            }),
        }
    }
    /// The If or While that tests this. `None` when it would need more than 64 groups.
    pub fn line(&self, kind: i64) -> Option<Line> {
        let terms = self.terms();
        if terms.len() > 64 || terms.iter().any(Vec::is_empty) { return None }
        let mut out: Option<Line> = None;
        for (g, t) in terms.into_iter().enumerate() {
            for (i, l) in t.into_iter().enumerate() {
                match &mut out {
                    None => out = Some(Line::new(kind, l.device, with_word(&l.display, if kind == 3 { "While" } else { "If" }), l.xml)),
                    Some(o) => {
                        o.expr.push(Line::new(OPERATOR, 0, if i == 0 && g > 0 { "OR" } else { "AND" }, ""));
                        o.expr.push(Line { kind: 2, display: bare(&l.display), ..l });
                    }
                }
            }
        }
        out
    }
    /// Its tests in reading order.
    pub fn leaves(&self) -> Vec<&Line> {
        match self { Cond::One(l) => vec![l], Cond::All(v) | Cond::Any(v) => v.iter().flat_map(Cond::leaves).collect() }
    }
    pub fn leaves_mut(&mut self) -> Vec<&mut Line> {
        match self { Cond::One(l) => vec![l], Cond::All(v) | Cond::Any(v) => v.iter_mut().flat_map(Cond::leaves_mut).collect() }
    }
    /// Without brackets that say nothing: (a and b) and c is a and b and c.
    pub fn flat(self) -> Cond {
        match self {
            Cond::One(_) => self,
            Cond::All(v) => Cond::All(v.into_iter().flat_map(|c| match c.flat() { Cond::All(i) => i, c => vec![c] }).collect()),
            Cond::Any(v) => Cond::Any(v.into_iter().flat_map(|c| match c.flat() { Cond::Any(i) => i, c => vec![c] }).collect()),
        }
    }
    pub fn text(&self, names: &Names) -> String {
        let part = |c: &Cond| match c { Cond::One(_) => c.text(names), _ => format!("({})", c.text(names)) };
        match self {
            Cond::One(l) => test_text(l, names),
            Cond::All(v) => v.iter().map(part).collect::<Vec<_>>().join(" and "),
            Cond::Any(v) => v.iter().map(part).collect::<Vec<_>>().join(" or "),
        }
    }
}
fn test_text(l: &Line, names: &Names) -> String {
    match render_display(&bare(&l.display), l.device, names) {
        t if t.is_empty() => parse_cmdcond(&l.xml).map(|c| fallback_text(&c, names)).unwrap_or_else(|| "(empty condition)".into()),
        t => t,
    }
}

/// The plain-English line of one step.
pub fn step_text(s: &Line, names: &Names) -> String {
    let word = if s.kind == 3 { "While" } else { "If" };
    match s.kind {
        4 => return "Else".into(),
        5 => return s.display.clone(),
        2 | 3 if !s.expr.is_empty() => return format!("{word} {}", Cond::of(s).text(names)),
        _ => {}
    }
    let mut text = render_display(&s.display, s.device, names);
    if text.is_empty() {
        text = match (parse_cmdcond(&s.xml), s.kind) {
            (Some(c), 2 | 3) => format!("{word} {}", fallback_text(&c, names)),
            (Some(c), _) => fallback_text(&c, names),
            (None, _) => "(empty line)".into(),
        };
    }
    text
}

/// One step as the UI and the MCP layer get it, without what is nested in it.
pub fn step_json(s: &Line, names: &Names) -> Value {
    let cc = parse_cmdcond(&s.xml);
    json!({
        "id": s.id,
        "type": s.kind,
        "kind": kind_name(s.kind),
        "device": s.device,
        "device_name": names.device_path(s.device),
        "text": step_text(s, names),
        "display": s.display,
        "enabled": s.enabled,
        "creator": s.creator,
        "command": cc.as_ref().filter(|c| c.tag == "devicecommand").map(|c| cc_json(c, names)),
        "condition": cc.as_ref().filter(|c| c.tag == "deviceconditional").map(|c| cc_json(c, names)),
        "xml": s.xml,
    })
}

/// The script as indented text, the way `program_model.render` prints it.
pub fn script_text(steps: &[Line], names: &Names, depth: usize, out: &mut Vec<String>) {
    for s in steps {
        let off = if s.enabled { "" } else { "  [disabled]" };
        let mark = if s.kind == 5 { "# " } else { "" };
        out.push(format!("{}{mark}{}{}", "    ".repeat(depth), step_text(s, names), off));
        script_text(&s.steps, names, depth + 1, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(n: &str) -> Cond { Cond::One(Line::new(2, 1, n, format!("<deviceconditional name=\"{n}\"/>"))) }
    /// Renaming a device renames its part, the driver above it keeps the name from its file. With several parts it stays what it is.
    #[test]
    fn a_renamed_device_has_its_new_name_everywhere() {
        let it = |id: i64, name: &str, ty: i64, up: i64| (id, name.to_string(), ty, up);
        let n = Names::from_parts(vec![it(1, "House", 1, 0), it(5, "Guest Room", 8, 1), it(20, "Pretend Color Light", 6, 5), it(21, "Mood Light", 7, 20), it(30, "Receiver X", 6, 5), it(31, "Receiver", 7, 30), it(32, "Tuner", 7, 30)], vec![], vec![]);
        for (id, path) in [(20, "Guest Room->Mood Light"), (21, "Guest Room->Mood Light"), (30, "Guest Room->Receiver X"), (31, "Guest Room->Receiver"), (5, "Guest Room")] { assert_eq!(n.device_path(id), path) }
    }
    #[test]
    fn brackets_are_multiplied_out_and_found_again() {
        let names = Names { items: HashMap::new(), vars: HashMap::new(), scenes: HashMap::new(), buttons: HashMap::new(), root: 1 };
        for (c, text, n) in [
            (Cond::All(vec![t("a"), Cond::Any(vec![t("b"), t("c")])]), "a and (b or c)", 7),
            (Cond::Any(vec![Cond::All(vec![t("a"), t("b")]), t("c")]), "(a and b) or c", 5),
            (Cond::All(vec![Cond::Any(vec![t("a"), t("b")]), Cond::Any(vec![t("c"), t("d")])]), "(a or b) and (c or d)", 15),
            (Cond::All(vec![t("a"), Cond::Any(vec![t("b"), Cond::All(vec![t("c"), t("d")])])]), "a and (b or (c and d))", 9),
            (t("a"), "a", 1),
        ] {
            let l = c.line(2).unwrap();
            assert_eq!(Cond::of(&l), c, "{text}");
            assert_eq!(c.text(&names), text);
            assert_eq!(l.expr.len(), n - 1, "{text}");
        }
        assert_eq!(with_word("#!\"If {VNAME} is True\";VNAME=\"VNAME:1,2\"", "While"), "#!\"While {VNAME} is True\";VNAME=\"VNAME:1,2\"");
        let many = Cond::All((0..9).map(|i| Cond::Any(vec![t(&format!("x{i}")), t(&format!("y{i}"))])).collect());
        assert!(many.line(2).is_none());
    }
}
