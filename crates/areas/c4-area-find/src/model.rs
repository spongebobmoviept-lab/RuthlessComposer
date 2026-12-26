//! The project as this area looks at it: every script with its sentences, and what each step
//! points at.
//!
//! A step points at things in the few shapes stored programming has (`coverage/OS4-PROGRAMMING.md`):
//! its target `<device>`, `owneridtype="variable" owneriditem="V"`, a nested or flat
//! `deviceid` + `variableid` pair, `SCENE_ID` of the lighting agent, `id` of the Timer and Macros
//! agents, and parameters whose name says device or room. [`visit`] knows them all, once, for
//! finding and for rewriting.

use c4_ctx::c4_core::decode::{self, ItemNode, Variable};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaResult, Ctx, Items, Value};
use serde::{Deserialize, Serialize};
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

/// Device id on Delay, Stop and Break steps.
pub const CONTROL: i64 = 100_000;
/// Device id that owns the project's own variables.
pub const VARIABLES: i64 = 100_001;

/// One line of a script, in the shape the programming area takes and gives (`lines` of its script
/// reply), so a changed script goes to its `restore` op as it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Line {
    /// Only a hint for the writer: ids start again when a script is empty.
    pub id: i64,
    /// 1 command, 2 if, 3 while, 4 else, 5 comment, 6 And / Or (only in `expr`).
    #[serde(rename = "type")]
    pub kind: i64,
    pub device: i64,
    pub display: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub xml: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(skip_serializing_if = "is_zero")]
    pub creator: i64,
    /// More tests of an If or While: And / Or, test, And / Or, test.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub expr: Vec<Line>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Line>,
}
fn yes() -> bool { true }
fn is_zero(n: &i64) -> bool { *n == 0 }
impl Line {
    pub fn from_element(e: &Element) -> Line {
        let int = |n: &str| e.child_text(n).and_then(num).unwrap_or(0);
        let list = |n: &str| e.child(n).map(|s| s.children_named("codeitem").map(Line::from_element).collect()).unwrap_or_default();
        Line {
            id: int("id"), kind: int("type"), device: int("device"), display: e.child_text("display").unwrap_or("").to_string(),
            xml: e.child("cmdcond").map(|c| c.inner_xml()).unwrap_or_default(),
            enabled: !matches!(e.child_text("enabled").map(str::trim), Some("False" | "false" | "0")),
            creator: int("creator"), expr: list("expression"), steps: list("subitems"),
        }
    }
    /// The name of the command it sends.
    pub fn command(&self) -> String { Element::parse(&self.xml).ok().and_then(|e| e.child_text("command").map(|t| t.trim().to_string())).unwrap_or_default() }
}
/// One event with its script.
#[derive(Clone, Debug, Default)]
pub struct CodeEvent { pub device_id: i64, pub event_id: i64, pub steps: Vec<Line> }
impl CodeEvent { pub fn count_steps(&self) -> usize { flat(&self.steps).len() } }
/// The steps in the empty shell the controller puts around them.
fn shells<'a>(at: impl Iterator<Item = &'a Element>) -> Vec<Line> { at.flat_map(|c| Line::from_element(c).steps).collect() }
fn code_events(root: &Element) -> Vec<CodeEvent> {
    let id = |e: &Element, n: &str| e.child_text(n).and_then(num).unwrap_or(0);
    root.iter("event").map(|e| CodeEvent { device_id: id(e, "deviceid"), event_id: id(e, "eventid"), steps: shells(e.children_named("codeitem")) }).collect()
}

/// The steps in the reply about one event.
pub fn code_steps(root: &Element) -> Vec<Line> { shells(root.find("codeitems").unwrap_or(root).children_named("codeitem")) }

/// Something a script can point at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ref {
    Item(i64),
    Var(i64, i64),
    Scene(i64),
    Timer(i64),
    Macro(i64),
    Schedule(i64),
    /// What scripts send and play, by its number in the agent's list.
    Push(i64),
    Email(i64),
    Announcement(i64),
}

/// The ids of the agents whose things have ids of their own.
#[derive(Clone, Copy, Debug, Default)]
pub struct Agents {
    pub lighting: Option<i64>,
    pub timer: Option<i64>,
    pub scheduler: Option<i64>,
    pub macros: Option<i64>,
    pub push: Option<i64>,
    pub email: Option<i64>,
    pub announcements: Option<i64>,
}

impl Agents {
    pub fn of(items: &Items) -> Agents {
        let id = |f: &str| items.all().into_iter().find(|n| n.driver_file.as_deref() == Some(f)).map(|n| n.id);
        Agents {
            lighting: id("control4_agent_adv_lighting.c4i"),
            timer: id("control4_agent_timer.c4i"),
            scheduler: id("control4_agent_scheduler.c4i"),
            macros: id("control4_agent_macros.c4i"),
            push: id("control4_agent_notification.c4i"),
            email: id("control4_agent_emailnotification.c4i"),
            announcements: id("control4_agent_announcements.c4i"),
        }
    }

    /// What an event belongs to besides its device. The numbers are those of the agents: a macro
    /// and a schedule entry use their own id (both confirmed by running one), a timer its id plus
    /// 100000 per kind of event, a lighting scene five ids each.
    pub fn owner(&self, device: i64, event: i64) -> Option<Ref> {
        let d = Some(device);
        if device == VARIABLES {
            Some(Ref::Var(VARIABLES, event))
        } else if d == self.lighting {
            Some(Ref::Scene(event / 5))
        } else if d == self.timer {
            Some(Ref::Timer(event % 100_000))
        } else if d == self.scheduler {
            Some(Ref::Schedule(event))
        } else if d == self.macros {
            Some(Ref::Macro(event))
        } else {
            None
        }
    }
}

fn num(s: &str) -> Option<i64> {
    s.trim().parse().ok()
}

/// The text of a `<param>`'s value, in either stored form.
fn param_text(p: &mut Element) -> Option<&mut String> {
    if p.child("value").is_some() {
        let v = p.children.iter_mut().find(|c| c.name == "value")?;
        if v.child("static").is_some() {
            return v.children.iter_mut().find(|c| c.name == "static").map(|s| &mut s.text);
        }
        return v.children.is_empty().then_some(&mut v.text);
    }
    Some(&mut p.text)
}

fn param_name(p: &Element) -> String {
    p.attr("name").or_else(|| p.child_text("name")).unwrap_or("").trim().to_ascii_lowercase()
}

/// Walk one stored command or condition. `f` gets every reference and may answer another one,
/// which then takes its place.
pub fn visit(el: &mut Element, target: i64, agents: &Agents, f: &mut dyn FnMut(Ref) -> Option<Ref>) {
    let own = if Some(target) == agents.lighting {
        Some(Ref::Scene as fn(i64) -> Ref)
    } else if Some(target) == agents.timer {
        Some(Ref::Timer as fn(i64) -> Ref)
    } else if Some(target) == agents.macros {
        Some(Ref::Macro as fn(i64) -> Ref)
    } else {
        None
    };
    let set_id = |text: &mut String, r: Option<Ref>| {
        if let Some(Ref::Item(i) | Ref::Scene(i) | Ref::Timer(i) | Ref::Macro(i) | Ref::Schedule(i) | Ref::Push(i) | Ref::Announcement(i)) = r {
            *text = i.to_string();
        }
    };
    let kind = el.attr("owneridtype").unwrap_or("").to_string();
    if let Some(owner) = el.attrs.iter_mut().find(|a| a.0 == "owneriditem") {
        if let Some(id) = num(&owner.1) {
            match (kind.as_str(), own) {
                ("variable", _) => {
                    if let Some(Ref::Var(_, v)) = f(Ref::Var(target, id)) {
                        owner.1 = v.to_string();
                    }
                }
                ("agent", Some(make)) => set_id(&mut owner.1, f(make(id))),
                ("device", _) if id > 0 => set_id(&mut owner.1, f(Ref::Item(id))),
                _ => {}
            }
        }
    }
    // A message or an announcement is named by a value of the command. A line with an email holds the whole message: its
    // number stands inside, 0 when it was written in the line itself.
    if Some(target) == agents.email {
        let id = el.descendants().find(|x| x.name == "templateid").and_then(|x| num(&x.text))
            .or_else(|| el.descendants().filter(|x| x.text.contains("<templateid>")).find_map(|x| num(Element::parse(x.text.trim()).ok()?.child_text("templateid")?)));
        if let Some(id) = id.filter(|i| *i > 0) { f(Ref::Email(id)); }
    }
    let told = if Some(target) == agents.push { Some(("template_id", Ref::Push as fn(i64) -> Ref)) } else if Some(target) == agents.announcements { Some(("id", Ref::Announcement as fn(i64) -> Ref)) } else { None };
    let at = if el.child("params").is_some() { el.children.iter_mut().find(|c| c.name == "params").expect("checked") } else { el };
    // A flat pair: "the value of another variable".
    let find = |ps: &[Element], n: &str| ps.iter().position(|p| p.name == "param" && param_name(p) == n);
    let pair = find(&at.children, "deviceid").zip(find(&at.children, "variableid"));
    if let Some((a, b)) = pair {
        let d = param_text(&mut at.children[a]).and_then(|t| num(t));
        let v = param_text(&mut at.children[b]).and_then(|t| num(t));
        if let (Some(d), Some(v)) = (d, v) {
            if let Some(Ref::Var(d2, v2)) = f(Ref::Var(d, v)) {
                if let Some(t) = param_text(&mut at.children[a]) { *t = d2.to_string() }
                if let Some(t) = param_text(&mut at.children[b]) { *t = v2.to_string() }
            }
        }
    }
    for (i, p) in at.children.iter_mut().enumerate() {
        if p.name != "param" || pair.is_some_and(|(a, b)| i == a || i == b) {
            continue;
        }
        if let Some(var) = p.children.iter_mut().find(|c| c.name == "value").and_then(|v| v.children.iter_mut().find(|c| c.name == "variable")) {
            let (d, v) = (var.child_text("deviceid").and_then(num), var.child_text("variableid").and_then(num));
            if let (Some(d), Some(v)) = (d, v) {
                if let Some(Ref::Var(d2, v2)) = f(Ref::Var(d, v)) {
                    for c in &mut var.children {
                        match c.name.as_str() { "deviceid" => c.text = d2.to_string(), "variableid" => c.text = v2.to_string(), _ => {} }
                    }
                }
            }
            continue;
        }
        let name = param_name(p);
        let make: fn(i64) -> Ref = match own {
            Some(m) if name == "id" || name == "scene_id" => m,
            _ if told.is_some_and(|t| t.0 == name) => told.expect("checked").1,
            _ if name.contains("device") || name.contains("room") => Ref::Item,
            _ => continue,
        };
        if let Some(t) = param_text(p) {
            if let Some(id) = num(t).filter(|i| *i > 0) {
                set_id(t, f(make(id)));
            }
        }
    }
}

static VNAME: Lazy<Regex> = Lazy::new(|| Regex::new(r"VNAME:(\d+),(\d+)").unwrap());
static DNAME: Lazy<Regex> = Lazy::new(|| Regex::new(r"([RD]NAME):(\d+)").unwrap());
static SCENE: Lazy<Regex> = Lazy::new(|| Regex::new(r"SCENE_ID=(\d+)").unwrap());

/// Everything one step points at, its target first.
pub fn refs(s: &Line, agents: &Agents) -> Vec<Ref> {
    let mut out = Vec::new();
    // The target stored on an Else is only the project.
    if s.kind != 4 && s.device > 0 && s.device != CONTROL && s.device != VARIABLES {
        out.push(Ref::Item(s.device));
    }
    if let Ok(mut el) = Element::parse(&s.xml) {
        visit(&mut el, s.device, agents, &mut |r| {
            if !out.contains(&r) { out.push(r) }
            None
        });
    }
    for t in s.expr.iter().filter(|t| t.kind != 6) { for r in refs(t, agents) { if !out.contains(&r) { out.push(r) } } }
    out
}

/// The same step pointing somewhere else. `f` answers the new target of a reference, or `None` to
/// leave it. `names` are words of the label to exchange (a timer's name is stored as plain text).
pub fn retarget(s: &Line, agents: &Agents, f: &dyn Fn(Ref) -> Option<Ref>, names: &[(String, String)]) -> Line {
    let mut out = s.clone();
    if s.kind != 4 && s.device > 0 {
        if let Some(Ref::Item(i)) = f(Ref::Item(s.device)) { out.device = i }
    }
    let mut touched = false;
    if let Ok(mut el) = Element::parse(&s.xml) {
        visit(&mut el, s.device, agents, &mut |r| {
            let n = f(r);
            touched |= n.is_some_and(|n| n != r);
            n
        });
        if touched { out.xml = el.to_xml() }
    }
    let label = VNAME.replace_all(&s.display, |c: &regex::Captures| match f(Ref::Var(num(&c[1]).unwrap_or(0), num(&c[2]).unwrap_or(0))) {
        Some(Ref::Var(d, v)) => format!("VNAME:{d},{v}"),
        _ => c[0].to_string(),
    });
    let label = DNAME.replace_all(&label, |c: &regex::Captures| match f(Ref::Item(num(&c[2]).unwrap_or(0))) {
        Some(Ref::Item(i)) => format!("{}:{i}", &c[1]),
        _ => c[0].to_string(),
    });
    let mut label = if Some(s.device) == agents.lighting {
        SCENE.replace_all(&label, |c: &regex::Captures| match f(Ref::Scene(num(&c[1]).unwrap_or(0))) {
            Some(Ref::Scene(i)) => format!("SCENE_ID={i}"),
            _ => c[0].to_string(),
        }).into_owned()
    } else { label.into_owned() };
    if touched {
        for (a, b) in names { if !a.is_empty() { label = label.replace(a.as_str(), b) } }
    }
    out.display = label;
    out.expr = s.expr.iter().map(|c| if c.kind == 6 { c.clone() } else { retarget(c, agents, f, names) }).collect();
    out.steps = s.steps.iter().map(|c| retarget(c, agents, f, names)).collect();
    out
}

/// Every step of a script, the way it reads from top to bottom, with its depth.
pub fn flat(steps: &[Line]) -> Vec<(usize, &Line)> {
    fn walk<'a>(s: &'a [Line], d: usize, out: &mut Vec<(usize, &'a Line)>) {
        for x in s { out.push((d, x)); walk(&x.steps, d + 1, out) }
    }
    let mut out = Vec::new();
    walk(steps, 0, &mut out);
    out
}

/// One script: its event in words and one line for each step.
#[derive(Clone, Debug, Default)]
pub struct Script { pub title: String, pub lines: Vec<String> }

/// The things agents keep, by id.
#[derive(Clone, Debug, Default)]
pub struct Lists {
    pub scenes: Vec<Value>,
    pub timers: Vec<Value>,
    pub schedules: Vec<Value>,
    pub macros: Vec<(i64, String)>,
    pub pushes: Vec<(i64, String)>,
    pub emails: Vec<(i64, String)>,
    pub announcements: Vec<(i64, String)>,
    /// Lists that could not be read: a missing entry then means nothing.
    pub unknown: Vec<&'static str>,
}

pub struct World {
    pub items: Arc<Items>,
    pub vars: Arc<Vec<Variable>>,
    pub code: Arc<Vec<CodeEvent>>,
    pub scripts: HashMap<(i64, i64), Script>,
    pub lists: Arc<Lists>,
    pub agents: Agents,
}

pub async fn macros_of(ctx: &Ctx, agent: i64) -> AreaResult<Vec<(i64, String)>> { names_of(ctx, agent, ("GET_MACROS", "macro", "id")).await }
/// The numbers and names in the list of an agent. `ask`: the question, one entry of the answer, and where its number stands.
async fn names_of(ctx: &Ctx, agent: i64, ask: (&str, &str, &str)) -> AreaResult<Vec<(i64, String)>> {
    let r = ctx.director().await?.agent_request(agent, ask.0, &[]).await?.check()?;
    Ok(named(&r.root, ask.1, ask.2))
}
fn named(root: &Element, row: &str, id: &str) -> Vec<(i64, String)> {
    let get = |e: &Element, k: &str| e.child_text(k).or_else(|| e.attr(k)).map(|t| t.trim().to_string());
    root.iter(row).filter_map(|m| Some((num(&get(m, id)?)?, get(m, "name")?))).collect()
}
/// The questions for them, as the programming area asks them.
const MESSAGES: (&str, &str, &str) = ("GET_TEMPLATE_LIST", "template", "templateid");
const ANNOUNCEMENTS: (&str, &str, &str) = ("get_announcements", "announcement", "id");

async fn lists(ctx: &Ctx, agents: Agents) -> AreaResult<Lists> {
    let mut out = Lists::default();
    let rows = |v: Value, k: &str| v[k].as_array().cloned().unwrap_or_default();
    if agents.lighting.is_some() {
        match c4_area_agents::dispatch("scenes", json!({}), ctx).await { Ok(v) => out.scenes = rows(v, "scenes"), Err(e) => { tracing::warn!("find: scenes: {}", e.message); out.unknown.push("scene") } }
    }
    if agents.timer.is_some() {
        match c4_area_agents::dispatch("timers", json!({}), ctx).await { Ok(v) => out.timers = rows(v, "timers"), Err(e) => { tracing::warn!("find: timers: {}", e.message); out.unknown.push("timer") } }
    }
    if agents.scheduler.is_some() {
        match c4_area_agents::dispatch("schedule", json!({}), ctx).await { Ok(v) => out.schedules = rows(v, "entries"), Err(e) => { tracing::warn!("find: schedule: {}", e.message); out.unknown.push("schedule") } }
    }
    if let Some(m) = agents.macros {
        match macros_of(ctx, m).await { Ok(v) => out.macros = v, Err(e) => { tracing::warn!("find: macros: {}", e.message); out.unknown.push("macro") } }
    }
    for (agent, ask, word) in [(agents.push, MESSAGES, "push"), (agents.email, MESSAGES, "email"), (agents.announcements, ANNOUNCEMENTS, "announcement")] {
        let Some(agent) = agent else { continue };
        let to = match word { "push" => &mut out.pushes, "email" => &mut out.emails, _ => &mut out.announcements };
        match names_of(ctx, agent, ask).await { Ok(v) => *to = v, Err(e) => { tracing::warn!("find: {word}: {}", e.message); out.unknown.push(word) } }
    }
    Ok(out)
}

/// Forget what was read: something was changed.
pub fn forget(ctx: &Ctx) {
    ctx.invalidate("programming:");
    ctx.invalidate("find:");
}

/// What is kept for a second serves the several questions one screen asks at once. As soon as
/// anything changed, here or by another program, it is read again.
fn fresh(ctx: &Ctx) {
    static SEEN: Lazy<std::sync::Mutex<String>> = Lazy::new(Default::default);
    let now = ctx.changes().marker();
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if *seen != now { ctx.invalidate("find:"); *seen = now }
}

/// Every script in the words of the programming area.
async fn sentences(ctx: &Ctx, items: &Items) -> AreaResult<HashMap<(i64, i64), Script>> {
    let all = c4_area_programming::dispatch("all", json!({}), ctx).await?;
    let mut scripts = HashMap::new();
    for e in all["events"].as_array().into_iter().flatten() {
        let text = |k: &str| e[k].as_str().unwrap_or("").to_string();
        let lines = e["lines"].as_array().into_iter().flatten().map(|l| l.as_str().unwrap_or("").trim_start().to_string()).collect();
        let (d, mut title) = (e["device"].as_i64().unwrap_or(0), text("title"));
        // "When command # is received" is said of every room; say which one.
        if let Some(n) = items.by_id(d).filter(|n| n.item_type != 9 && !title.contains(&n.name)) { title = format!("{}: {title}", n.name) }
        scripts.insert((d, e["event"].as_i64().unwrap_or(0)), Script { title, lines });
    }
    Ok(scripts)
}
/// The programming area has no words for these yet.
fn name_macros(scripts: &mut HashMap<(i64, i64), Script>, agents: Agents, macros: &[(i64, String)]) {
    let Some(m) = agents.macros else { return };
    for ((d, e), s) in scripts.iter_mut() { if let Some((_, n)) = macros.iter().find(|x| *d == m && x.0 == *e) { s.title = format!("When macro '{n}' is executed") } }
}
/// The scripts with their sentences and nothing else.
pub async fn titled(ctx: &Ctx) -> AreaResult<HashMap<(i64, i64), Script>> {
    let items = ctx.items().await?;
    let agents = Agents::of(&items);
    let mut scripts = sentences(ctx, &items).await?;
    // Asked only when a macro has a script at all.
    if let Some(m) = agents.macros.filter(|m| scripts.keys().any(|k| k.0 == *m)) { match macros_of(ctx, m).await { Ok(l) => name_macros(&mut scripts, agents, &l), Err(e) => tracing::warn!("find: macros: {}", e.message) } }
    Ok(scripts)
}

impl World {
    /// Kept for a second as well: every letter that is typed into the search asks for all of it.
    pub async fn load(ctx: &Ctx) -> AreaResult<Arc<World>> {
        fresh(ctx);
        ctx.cached("find:world", Duration::from_secs(1), || Box::pin(World::read(ctx))).await
    }
    async fn read(ctx: &Ctx) -> AreaResult<World> {
        let items = ctx.items().await?;
        let agents = Agents::of(&items);
        // The programming area writes the sentences; the stored steps are read here.
        let mut scripts = sentences(ctx, &items).await?;
        let code = ctx.cached("find:code", Duration::from_secs(1), || async {
            Ok(code_events(&ctx.director().await?.get_code_items().await?.check()?.root))
        }).await?;
        let vars = ctx.cached("find:vars", Duration::from_secs(1), || async {
            Ok(decode::variables(&ctx.director().await?.get_variables(false).await?.check()?.root))
        }).await?;
        let lists = ctx.cached("find:lists", Duration::from_secs(1), || lists(ctx, agents)).await?;
        name_macros(&mut scripts, agents, &lists.macros);
        Ok(World { items, vars, code, scripts, lists, agents })
    }

    pub fn title(&self, device: i64, event: i64) -> String {
        self.scripts.get(&(device, event)).map(|s| s.title.clone()).unwrap_or_else(|| match self.agents.owner(device, event) {
            Some(Ref::Macro(_)) => format!("When macro '{}' is executed", self.name(Ref::Macro(event))),
            Some(r @ Ref::Var(..)) => format!("When {} changes", self.name(r)),
            _ => format!("Event {event} of {}", self.name(Ref::Item(device))),
        })
    }

    /// The sentence of one step of one script.
    pub fn line(&self, e: &CodeEvent, index: usize, s: &Line) -> String {
        self.scripts.get(&(e.device_id, e.event_id)).filter(|x| x.lines.len() == e.count_steps()).and_then(|x| x.lines.get(index)).cloned().unwrap_or_else(|| s.display.clone())
    }

    pub fn room(&self, id: i64) -> Option<&ItemNode> {
        self.items.path(id).into_iter().rev().find(|n| n.item_type == 8)
    }

    /// The name people know it by: `Kitchen->Lights`.
    pub fn name(&self, r: Ref) -> String {
        let of = |l: &[Value], key: &str, id: i64| l.iter().find(|v| v[key].as_i64() == Some(id)).and_then(|v| v["name"].as_str()).map(str::to_string);
        match r {
            Ref::Item(CONTROL) => "Programming Control".into(),
            Ref::Item(VARIABLES) => "Variables".into(),
            Ref::Item(id) => match self.items.by_id(id) {
                None => format!("Missing device {id}"),
                Some(n) if n.item_type == 8 => n.name.clone(),
                Some(n) => { let own = c4_area_programming::shown_name(n); match self.room(id) { Some(r) if r.id != id => format!("{}->{own}", r.name), _ => own.to_string() } }
            },
            Ref::Var(d, v) => format!("{}->{}", self.name(Ref::Item(d)), self.vars.iter().find(|x| x.device_id == d && x.variable_id == v).map_or_else(|| format!("missing variable {v}"), |x| x.name.clone())),
            Ref::Scene(i) => of(&self.lists.scenes, "scene_id", i).unwrap_or_else(|| format!("Missing scene {i}")),
            Ref::Timer(i) => of(&self.lists.timers, "id", i).unwrap_or_else(|| format!("Missing timer {i}")),
            Ref::Schedule(i) => of(&self.lists.schedules, "event_id", i).unwrap_or_else(|| format!("Missing schedule entry {i}")),
            Ref::Macro(i) => self.lists.macros.iter().find(|m| m.0 == i).map_or_else(|| format!("Missing macro {i}"), |m| m.1.clone()),
            Ref::Push(i) => self.lists.pushes.iter().find(|m| m.0 == i).map_or_else(|| format!("Missing push notification {i}"), |m| m.1.clone()),
            Ref::Email(i) => self.lists.emails.iter().find(|m| m.0 == i).map_or_else(|| format!("Missing email {i}"), |m| m.1.clone()),
            Ref::Announcement(i) => self.lists.announcements.iter().find(|m| m.0 == i).map_or_else(|| format!("Missing announcement {i}"), |m| m.1.clone()),
        }
    }

    /// It is still in the project. `None`: the list it would be in could not be read.
    pub fn exists(&self, r: Ref) -> Option<bool> {
        let known = |k: &str| !self.lists.unknown.contains(&k);
        let has = |l: &[Value], key: &str, id: i64| l.iter().any(|v| v[key].as_i64() == Some(id));
        match r {
            Ref::Item(CONTROL | VARIABLES) => Some(true),
            Ref::Item(i) => Some(self.items.by_id(i).is_some()),
            Ref::Var(d, v) => Some(self.vars.iter().any(|x| x.device_id == d && x.variable_id == v)),
            Ref::Scene(i) => known("scene").then(|| has(&self.lists.scenes, "scene_id", i)),
            Ref::Timer(i) => known("timer").then(|| has(&self.lists.timers, "id", i)),
            Ref::Schedule(i) => known("schedule").then(|| has(&self.lists.schedules, "event_id", i)),
            Ref::Macro(i) => known("macro").then(|| self.lists.macros.iter().any(|m| m.0 == i)),
            Ref::Push(i) => known("push").then(|| self.lists.pushes.iter().any(|m| m.0 == i)),
            // A line holds the whole email: it is still sent when the one it came from is gone.
            Ref::Email(i) => (known("email") && self.lists.emails.iter().any(|m| m.0 == i)).then_some(true),
            Ref::Announcement(i) => known("announcement").then(|| self.lists.announcements.iter().any(|m| m.0 == i)),
        }
    }

    /// The items one row of the project tree stands for: a driver and all its proxies. The one that
    /// was asked for comes first.
    pub fn parts(&self, id: i64) -> Vec<i64> {
        let Some(n) = self.items.by_id(id) else { return vec![id] };
        let driver = if n.item_type == 7 { self.items.by_id(n.parent).filter(|p| p.item_type == 6) } else { Some(n).filter(|n| n.item_type == 6) };
        let Some(driver) = driver else { return vec![id] };
        let mut out = vec![id];
        for i in std::iter::once(driver.id).chain(driver.children.iter().filter(|c| c.item_type == 7).map(|c| c.id)) { if i != id { out.push(i) } }
        out
    }

    /// Everything under an item, itself first (a room with its devices).
    pub fn inside(&self, id: i64) -> Vec<i64> {
        self.items.by_id(id).map_or_else(|| vec![id], |n| n.walk().into_iter().map(|c| c.id).collect())
    }

    /// Does `r` mean one of these? A variable of a device counts as the device.
    pub fn hits(r: Ref, want: Ref, ids: &HashSet<i64>) -> bool {
        match (want, r) {
            (Ref::Item(_), Ref::Item(i)) => ids.contains(&i),
            (Ref::Item(_), Ref::Var(d, _)) => ids.contains(&d) && d != VARIABLES,
            (a, b) => a == b,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn step(device: i64, display: &str, xml: &str) -> Line { Line { id: 1, device, kind: 1, display: display.into(), xml: xml.into(), enabled: true, ..Default::default() } }
    const A: Agents = Agents { lighting: Some(3), timer: Some(100120), scheduler: Some(100100), macros: Some(609), push: Some(41), email: Some(42), announcements: Some(43) };

    #[test]
    fn finds_every_kind_of_reference() {
        let set = step(40, "#!\"Set {VNAME} to the value of {SRC_VNAME}\";VNAME=\"VNAME:40,1011\";SRC_VNAME=\"VNAME:41,7\"",
            "<devicecommand owneridtype=\"variable\" owneriditem=\"1011\" name=\"=\"><param name=\"variable\" type=\"int\"/><param name=\"deviceid\" type=\"int\">41</param><param name=\"variableid\" type=\"int\">7</param></devicecommand>");
        assert_eq!(refs(&set, &A), [Ref::Item(40), Ref::Var(40, 1011), Ref::Var(41, 7)]);
        let scene = step(3, "Activate Lighting Scene \"SCENE_ID=7\"", "<devicecommand owneridtype=\"agent\" owneriditem=\"7\"><command>ACTIVATE_SCENE</command><params><param><name>SCENE_ID</name><value type=\"INTEGER\"><static>7</static></value></param></params></devicecommand>");
        assert_eq!(refs(&scene, &A), [Ref::Item(3), Ref::Scene(7)]);
        let say = step(50, "Say it", "<devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>SPEAK</command><params><param><name>TEXT</name><value type=\"STRING\"><variable><deviceid>60</deviceid><variableid>2</variableid></variable></value></param></params></devicecommand>");
        assert_eq!(refs(&say, &A), [Ref::Item(50), Ref::Var(60, 2)]);
        let room = step(19, "Select the TV as the video source in NAME", "<devicecommand><command>SELECT_VIDEO_DEVICE</command><params><param><name>deviceid</name><value type=\"INT\"><static>39</static></value></param></params></devicecommand>");
        assert_eq!(refs(&room, &A), [Ref::Item(19), Ref::Item(39)]);
        let mut other = step(1, "Else", ""); other.kind = 4;
        assert!(refs(&other, &A).is_empty(), "an Else points at nothing");
    }

    /// Messages and announcements were never found by their name nor listed as unused.
    #[test]
    fn a_line_says_which_message_it_sends() {
        let push = step(41, "", "<devicecommand owneridtype=\"agent\" owneriditem=\"1\"><command>SEND_NOTIFICATION</command><params><param><name>TEMPLATE_ID</name><value type=\"INTEGER\"><static>5</static></value></param></params></devicecommand>");
        assert_eq!(refs(&push, &A), [Ref::Item(41), Ref::Push(5)]);
        let play = step(43, "", "<devicecommand owneridtype=\"agent\" owneriditem=\"8\"><command>execute_announcement</command><params><param><name>id</name><value type=\"INT\"><static>8</static></value></param></params></devicecommand>");
        assert_eq!(refs(&play, &A), [Ref::Item(43), Ref::Announcement(8)]);
        let mail = |id: i64| step(42, "", &format!("<devicecommand owneridtype=\"agent\" owneriditem=\"1\"><command>SEND_EMAIL</command><params><param><name>EMAIL_XML</name><value type=\"XML\"><static><template><templateid>{id}</templateid><name></name><email><to>a@example.com</to></email></template></static></value></param></params></devicecommand>"));
        assert_eq!(refs(&mail(7), &A), [Ref::Item(42), Ref::Email(7)]);
        assert_eq!(refs(&mail(0), &A), [Ref::Item(42)], "written in the line itself");
        let list = Element::parse("<templates><template><templateid>5</templateid><name>Door open </name></template></templates>").unwrap();
        assert_eq!(named(&list, "template", "templateid"), [(5, "Door open".to_string())]);
    }

    #[test]
    fn rewrites_ids_and_labels_and_nothing_else() {
        let s = step(40, "#!\"{VNAME} = 5\";VNAME=\"VNAME:40,1011\"", "<devicecommand owneridtype=\"variable\" owneriditem=\"1011\" name=\"=\"><param name=\"value\" type=\"int\">40</param></devicecommand>");
        let f = |r: Ref| match r { Ref::Item(40) => Some(Ref::Item(80)), Ref::Var(40, 1011) => Some(Ref::Var(80, 1099)), _ => None };
        let n = retarget(&s, &A, &f, &[]);
        assert_eq!((n.device, n.display.as_str()), (80, "#!\"{VNAME} = 5\";VNAME=\"VNAME:80,1099\""));
        assert!(n.xml.contains("owneriditem=\"1099\"") && n.xml.contains(">40<"), "the value 40 is not the device 40: {}", n.xml);
        let t = step(609, "Run macro 'Goodnight'", "<devicecommand owneridtype=\"agent\" owneriditem=\"1\"><command>EXECUTE_MACRO</command><params><param><name>id</name><value type=\"INTEGER\"><static>1</static></value></param></params></devicecommand>");
        let n = retarget(&t, &A, &|r| (r == Ref::Macro(1)).then_some(Ref::Macro(4)), &[("'Goodnight'".into(), "'Night'".into())]);
        assert_eq!(n.display, "Run macro 'Night'");
        assert!(n.xml.contains("owneriditem=\"4\"") && n.xml.contains("<static>4</static>"));
    }

    #[test]
    fn events_of_agents_belong_to_their_things() {
        assert_eq!(A.owner(100120, 200002), Some(Ref::Timer(2)));
        assert_eq!(A.owner(3, 36), Some(Ref::Scene(7)));
        assert_eq!(A.owner(609, 2), Some(Ref::Macro(2)));
        assert_eq!(A.owner(100001, 221), Some(Ref::Var(100001, 221)));
        assert_eq!(A.owner(31, 5000), None);
    }
}
