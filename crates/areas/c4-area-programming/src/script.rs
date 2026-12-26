//! A script as a tree of lines, and the one way it is changed: say how it should look, and the
//! smallest set of Director calls that gets there is worked out, sent, and read back.
//!
//! What the Director does, seen on the sealed controller (Director 4.3.0, 2026-12-23):
//! - code item types: 1 command, 2 if, 3 while, 4 else, 5 comment (label only, no command),
//!   6 operator (only inside `<expression>`);
//! - And / Or: `<expression>` of an If or While holds operator, test, operator, test, ... The
//!   first test is the step itself. The operator is its label, `AND` or `OR`; AND binds tighter.
//!   Brackets as operators are stored but the script then ignores everything behind them, so
//!   brackets are multiplied out before they are sent;
//! - moving an If moves its Else along; removing an If removes its Else;
//! - removing a test from an expression also removes the Else of that If. So the Else is put
//!   aside (into the If) while that happens;
//! - ids start again at 1 once a script is empty, so an id is a hint, never proof.

use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::hash::{Hash, Hasher};

use c4_ctx::c4_core::xml::{esc, Element};
use c4_ctx::c4_core::{Director, Param};
use c4_ctx::{json, AreaError, AreaResult, Value};

pub const COMMAND: i64 = 1;
pub const IF: i64 = 2;
pub const WHILE: i64 = 3;
pub const ELSE: i64 = 4;
pub const COMMENT: i64 = 5;
pub const OPERATOR: i64 = 6;

/// One line of a script, with what stands inside it. An Else is the line after its If.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    pub id: i64,
    pub kind: i64,
    /// The item the line acts on.
    pub device: i64,
    /// The label as stored.
    pub display: String,
    /// What is inside `<cmdcond>`.
    pub xml: String,
    pub enabled: bool,
    pub creator: i64,
    /// And / Or: operator, test, operator, test, ...
    pub expr: Vec<Line>,
    pub steps: Vec<Line>,
}

/// One event with its script.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Script {
    pub device_id: i64,
    pub event_id: i64,
    pub steps: Vec<Line>,
    /// The whole event is switched off (Composer: Disable Event): the script is kept and does not run.
    pub off: bool,
}
impl Script {
    pub fn count_steps(&self) -> usize {
        self.steps.iter().map(Line::count).sum()
    }
}

impl Line {
    pub fn new(kind: i64, device: i64, display: impl Into<String>, xml: impl Into<String>) -> Line {
        Line { kind, device, display: display.into(), xml: xml.into(), enabled: true, ..Default::default() }
    }
    /// This line and everything in it.
    pub fn count(&self) -> usize {
        1 + self.steps.iter().map(Line::count).sum::<usize>()
    }
    /// Lines can stand inside it.
    pub fn holds(&self) -> bool {
        matches!(self.kind, IF | WHILE | ELSE)
    }
    pub fn is_test(&self) -> bool {
        matches!(self.kind, IF | WHILE)
    }
    /// This line or one inside it has the id.
    pub fn contains(&self, id: i64) -> bool {
        self.id == id || self.steps.iter().any(|s| s.contains(id))
    }
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Line)) {
        f(self);
        for s in &self.steps {
            s.walk(f);
        }
    }

    pub fn from_element(e: &Element) -> Line {
        let int = |n: &str| e.child_text(n).and_then(|t| t.trim().parse().ok()).unwrap_or(0);
        let list = |n: &str| e.child(n).map(|s| s.children_named("codeitem").map(Line::from_element).collect()).unwrap_or_default();
        Line {
            id: int("id"),
            kind: int("type"),
            device: int("device"),
            display: e.child_text("display").unwrap_or("").to_string(),
            xml: e.child("cmdcond").map(|c| c.inner_xml()).unwrap_or_default(),
            enabled: !matches!(e.child_text("enabled").map(str::trim), Some("False" | "false" | "0")),
            creator: int("creator"),
            expr: list("expression"),
            steps: list("subitems"),
        }
    }

    pub fn to_xml(&self) -> String {
        let list = |tag: &str, v: &[Line]| if v.is_empty() { String::new() } else { format!("<{tag}>{}</{tag}>", v.iter().map(Line::to_xml).collect::<String>()) };
        format!(
            "<codeitem><id>{}</id><device>{}</device><type>{}</type><display>{}</display><cmdcond>{}</cmdcond>{}{}<creator>{}</creator><creatorstate></creatorstate><enabled>{}</enabled></codeitem>",
            self.id, self.device, self.kind, esc(&self.display), self.xml, list("expression", &self.expr), list("subitems", &self.steps), self.creator, if self.enabled { "True" } else { "False" }
        )
    }

    /// A compact form that [`Line::from_json`] reads back; also what Undo and the history keep.
    pub fn to_json(&self) -> Value {
        let mut v = json!({ "id": self.id, "type": self.kind, "device": self.device, "display": self.display });
        if !self.xml.is_empty() { v["xml"] = json!(self.xml) }
        if !self.enabled { v["enabled"] = json!(false) }
        if self.creator != 0 { v["creator"] = json!(self.creator) }
        if !self.expr.is_empty() { v["expr"] = Value::Array(self.expr.iter().map(Line::to_json).collect()) }
        if !self.steps.is_empty() { v["steps"] = Value::Array(self.steps.iter().map(Line::to_json).collect()) }
        v
    }
    pub fn from_json(v: &Value) -> AreaResult<Line> {
        let int = |k: &str| v.get(k).and_then(Value::as_i64);
        let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let list = |k: &str| -> AreaResult<Vec<Line>> { v.get(k).and_then(Value::as_array).map(|a| a.iter().map(Line::from_json).collect()).unwrap_or(Ok(vec![])) };
        let kind = int("type").filter(|k| (COMMAND..=OPERATOR).contains(k)).ok_or_else(|| AreaError::bad_request("A line of the script has no \"type\" from 1 to 6."))?;
        Ok(Line {
            id: int("id").unwrap_or(0),
            kind,
            device: int("device").unwrap_or(0),
            display: text("display"),
            xml: text("xml"),
            enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            creator: int("creator").unwrap_or(0),
            expr: list("expr")?,
            steps: list("steps")?,
        })
    }
}

pub fn lines_json(lines: &[Line]) -> Value {
    Value::Array(lines.iter().map(Line::to_json).collect())
}
pub fn lines_from_json(v: &Value) -> AreaResult<Vec<Line>> {
    v.as_array().ok_or_else(|| AreaError::bad_request("\"script\" must be a list of lines."))?.iter().map(Line::from_json).collect()
}
/// The ids mean nothing any more (another script, another project).
pub fn without_ids(lines: &[Line]) -> Vec<Line> {
    lines.iter().map(|l| Line { id: 0, expr: without_ids(&l.expr), steps: without_ids(&l.steps), ..l.clone() }).collect()
}

/// The lines of one event: the empty shell around them is taken off.
pub fn of_reply(root: &Element) -> Vec<Line> {
    let top = root.find("codeitems").unwrap_or(root);
    top.children_named("codeitem").flat_map(unshell).collect()
}
/// Every event of a `GetAllCodeItems` reply.
pub fn all_of_reply(root: &Element) -> Vec<Script> {
    root.iter("event")
        .map(|ev| {
            let int = |n: &str| ev.child_text(n).and_then(|t| t.trim().parse().ok()).unwrap_or(0);
            Script { device_id: int("deviceid"), event_id: int("eventid"), steps: ev.children_named("codeitem").flat_map(unshell).collect(), off: shell_off(ev) }
        })
        .collect()
}
/// The event of a `GetCodeItems` reply is switched off: the empty shell around its lines (line 0) says so.
pub fn off_of_reply(root: &Element) -> bool { shell_off(root.find("codeitems").unwrap_or(root)) }
fn shell_off(around: &Element) -> bool {
    around.children_named("codeitem").map(Line::from_element).any(|l| l.id == 0 && l.kind <= COMMAND && l.xml.trim().is_empty() && l.display.trim().is_empty() && !l.enabled)
}
fn unshell(e: &Element) -> Vec<Line> {
    let l = Line::from_element(e);
    if l.id == 0 && l.kind <= COMMAND && l.xml.trim().is_empty() && l.display.trim().is_empty() { l.steps } else { vec![l] }
}
/// The lines in any piece of programming XML: one step, a list, an event, a whole export.
pub fn from_xml(text: &str) -> AreaResult<(Vec<Line>, Element)> {
    let mut t = text.trim().trim_start_matches('\u{feff}').trim();
    if let Some(i) = t.strip_prefix("<?xml").and_then(|r| r.find("?>")) { t = t[i + 7..].trim_start() }
    let root = Element::parse(&format!("<pasted>{t}</pasted>")).map_err(|_| AreaError::bad_request("This is not programming: the text cannot be read as XML."))?;
    fn collect(e: &Element, out: &mut Vec<Line>) {
        for c in &e.children { if c.name == "codeitem" { out.extend(unshell(c)) } else { collect(c, out) } }
    }
    let mut out = Vec::new();
    collect(&root, &mut out);
    if out.is_empty() { return Err(AreaError::bad_request("There are no script lines in this text.")) }
    Ok((out, root))
}

// ------------------------------------------------------------------------------ looking

pub fn find(lines: &[Line], id: i64) -> Option<&Line> {
    lines.iter().find_map(|l| if l.id == id { Some(l) } else { find(&l.steps, id) })
}
pub fn find_mut(lines: &mut [Line], id: i64) -> Option<&mut Line> {
    for l in lines {
        if l.id == id { return Some(l) }
        if let Some(f) = find_mut(&mut l.steps, id) { return Some(f) }
    }
    None
}
/// `(parent id (0: top level), index)` of a line.
pub fn locate(lines: &[Line], id: i64, parent: i64) -> Option<(i64, usize)> {
    lines.iter().enumerate().find_map(|(i, l)| if l.id == id { Some((parent, i)) } else { locate(&l.steps, id, l.id) })
}
/// The lines directly under a parent (0: the top level).
pub fn under(lines: &[Line], parent: i64) -> Option<&[Line]> {
    if parent == 0 { Some(lines) } else { find(lines, parent).map(|l| l.steps.as_slice()) }
}
fn under_mut(lines: &mut Vec<Line>, parent: i64) -> Option<&mut Vec<Line>> {
    if parent == 0 { Some(lines) } else { find_mut(lines, parent).map(|l| &mut l.steps) }
}
/// Take lines out, an If with its Else, outermost lines only, in script order.
pub fn take(lines: &mut Vec<Line>, ids: &HashSet<i64>) -> Vec<Line> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if ids.contains(&lines[i].id) {
            let l = lines.remove(i);
            let pair = l.kind == IF && lines.get(i).is_some_and(|n| n.kind == ELSE);
            out.push(l);
            if pair { out.push(lines.remove(i)) }
        } else {
            out.extend(take(&mut lines[i].steps, ids));
            i += 1;
        }
    }
    out
}
/// Put lines in at a place, after checking that lines may stand there.
pub fn insert(lines: &mut Vec<Line>, parent: i64, before: i64, new: Vec<Line>) -> AreaResult<()> {
    if parent != 0 {
        let p = find(lines, parent).ok_or_else(|| AreaError::not_found("The line to put it in is no longer in this script. Read the script again."))?;
        if !p.holds() { return Err(AreaError::bad_request("Lines can only stand inside an If, a While or an Else.")) }
    }
    let to = under_mut(lines, parent).expect("checked above");
    let at = if before == 0 { to.len() } else { to.iter().position(|l| l.id == before).ok_or_else(|| AreaError::not_found("The line to insert before is not at that place in the script. Read the script again."))? };
    let starts_with_else = new.first().is_some_and(|l| l.kind == ELSE);
    if at < to.len() && to[at].kind == ELSE && at > 0 && to[at - 1].kind == IF { return Err(AreaError::bad_request("Nothing can go between an If and its Else.")) }
    if starts_with_else {
        if at == 0 || to[at - 1].kind != IF { return Err(AreaError::bad_request("An Else goes right after an If.")) }
    }
    to.splice(at..at, new);
    Ok(())
}
/// The first line that breaks a rule of the Director, in plain words.
pub fn sound(lines: &[Line]) -> AreaResult<()> {
    for (i, l) in lines.iter().enumerate() {
        if l.kind == ELSE && (i == 0 || lines[i - 1].kind != IF) { return Err(AreaError::bad_request("An Else has to stand right after an If, and an If can only have one Else.")) }
        if l.kind == OPERATOR { return Err(AreaError::bad_request("And / Or can only stand between two conditions.")) }
        // And / Or on a While is stored but ignored when it runs (seen on 4.3.0): only an If may carry it.
        if l.kind == WHILE && !l.expr.is_empty() { return Err(AreaError::bad_request("A While tests one condition only, so it cannot hold And / Or. Make it an If, or keep one condition and put an If with a Break inside the While.")) }
        if !l.holds() && !l.steps.is_empty() { return Err(AreaError::bad_request("Lines can only stand inside an If, a While or an Else.")) }
        sound(&l.steps)?;
    }
    Ok(())
}

// ------------------------------------------------------------------------------ comparing

/// Payload text that is the same however the XML was written.
pub fn norm(xml: &str) -> String {
    if xml.trim().is_empty() { return String::new() }
    let s = match Element::parse(xml) { Ok(e) => e.to_xml(), Err(_) => xml.to_string() };
    s.chars().filter(|c| !c.is_whitespace()).collect::<String>().replace("<params/>", "").replace("<params></params>", "")
}
fn own_hash(l: &Line) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    (l.kind, l.device, l.display.trim(), norm(&l.xml)).hash(&mut h);
    for e in &l.expr { own_hash(e).hash(&mut h) }
    h.finish()
}
fn whole_hash(l: &Line) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    (own_hash(l), l.enabled).hash(&mut h);
    for s in &l.steps { whole_hash(s).hash(&mut h) }
    h.finish()
}
/// The same as long as the script does the same, whatever the ids are.
pub fn print(lines: &[Line]) -> String {
    let mut h = std::hash::DefaultHasher::new();
    for l in lines { whole_hash(l).hash(&mut h) }
    format!("{:016x}", h.finish())
}
pub fn same(a: &[Line], b: &[Line]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| own_hash(a) == own_hash(b) && a.enabled == b.enabled && same(&a.steps, &b.steps))
}

// ------------------------------------------------------------------------------ changing

/// The calls that change one event's script.
pub trait Wire: Sync {
    fn read(&self) -> impl Future<Output = AreaResult<Vec<Line>>> + Send;
    fn add(&self, l: &Line, parent: i64, before: i64) -> impl Future<Output = AreaResult<i64>> + Send;
    fn add_test(&self, l: &Line, first: i64) -> impl Future<Output = AreaResult<i64>> + Send;
    fn shift(&self, id: i64, parent: i64, before: i64) -> impl Future<Output = AreaResult<()>> + Send;
    fn remove(&self, id: i64) -> impl Future<Output = AreaResult<()>> + Send;
    fn update(&self, id: i64, l: &Line) -> impl Future<Output = AreaResult<()>> + Send;
    fn enable(&self, id: i64, on: bool) -> impl Future<Output = AreaResult<()>> + Send;
}

/// One event on a real Director.
pub struct Event<'a> { pub d: &'a Director, pub device: i64, pub event: i64 }
impl Event<'_> {
    async fn new_item(&self, method: &str, l: &Line, place: [(&str, i64); 2]) -> AreaResult<i64> {
        let r = self
            .d
            .call(
                method,
                &[
                    Param::number("iddevice", self.device),
                    Param::number("idevent", self.event),
                    Param::number(place[0].0, place[0].1),
                    Param::number(place[1].0, place[1].1),
                    Param::number("idcreator", l.creator),
                    Param::number("type", l.kind),
                    Param::number("idcmdconddevice", l.device),
                    Param::string("displayname", l.display.as_str()),
                    Param::raw("cmdcond", l.xml.as_str()),
                ],
            )
            .await?
            .check()?;
        r.ret_id().filter(|i| *i > 0).ok_or_else(|| AreaError::not_confirmed("The controller refused a line of the script."))
    }
}
impl Wire for Event<'_> {
    async fn read(&self) -> AreaResult<Vec<Line>> {
        Ok(of_reply(&self.d.get_event_code_items(self.device, self.event).await?.check()?.root))
    }
    async fn add(&self, l: &Line, parent: i64, before: i64) -> AreaResult<i64> {
        self.new_item("AddCodeItem", l, [("idparentcodeitem", parent), ("idbeforecodeitem", before)]).await
    }
    async fn add_test(&self, l: &Line, first: i64) -> AreaResult<i64> {
        self.new_item("AddCodeItemToExpression", l, [("idexpressioncodeitem", first), ("idbeforecodeitem", 0)]).await
    }
    async fn shift(&self, id: i64, parent: i64, before: i64) -> AreaResult<()> {
        self.d.move_code_item(self.device, self.event, id, parent, before).await?.check()?;
        Ok(())
    }
    async fn remove(&self, id: i64) -> AreaResult<()> {
        self.d.remove_code_item(self.device, self.event, id).await?.check()?;
        Ok(())
    }
    async fn update(&self, id: i64, l: &Line) -> AreaResult<()> {
        self.d.update_code_item(self.device, self.event, id, &l.xml, &l.display, l.device).await?.check()?;
        Ok(())
    }
    async fn enable(&self, id: i64, on: bool) -> AreaResult<()> {
        self.d.enable_code_item(self.device, self.event, id, on).await?.check()?;
        Ok(())
    }
}

/// The script on the controller, kept in step with every call that is sent.
#[derive(Default)]
struct Live { kids: HashMap<i64, Vec<i64>>, up: HashMap<i64, i64>, own: HashMap<i64, Line> }
impl Live {
    fn of(lines: &[Line]) -> Live {
        fn add(l: &mut Live, lines: &[Line], parent: i64) {
            for s in lines {
                l.kids.entry(parent).or_default().push(s.id);
                l.up.insert(s.id, parent);
                l.own.insert(s.id, Line { steps: vec![], ..s.clone() });
                add(l, &s.steps, s.id);
            }
        }
        let mut l = Live::default();
        add(&mut l, lines, 0);
        l
    }
    fn next(&self, id: i64) -> i64 {
        let Some(sib) = self.up.get(&id).and_then(|p| self.kids.get(p)) else { return 0 };
        sib.iter().position(|i| *i == id).and_then(|i| sib.get(i + 1)).copied().unwrap_or(0)
    }
    /// The Else of an If, when it has one.
    fn els(&self, id: i64) -> Option<i64> {
        let n = self.next(id);
        (self.own.get(&id)?.kind == IF && self.own.get(&n)?.kind == ELSE).then_some(n)
    }
    fn put(&mut self, id: i64, parent: i64, before: i64) {
        if let Some(p) = self.up.get(&id) { if let Some(k) = self.kids.get_mut(p) { k.retain(|i| *i != id) } }
        let k = self.kids.entry(parent).or_default();
        let at = k.iter().position(|i| *i == before).unwrap_or(k.len());
        k.insert(at, id);
        self.up.insert(id, parent);
    }
    fn drop(&mut self, id: i64) {
        if let Some(p) = self.up.remove(&id) { if let Some(k) = self.kids.get_mut(&p) { k.retain(|i| *i != id) } }
        for c in self.kids.remove(&id).unwrap_or_default() { self.drop(c) }
        self.own.remove(&id);
    }
}

/// A script in reading order, for comparing two of them.
struct Row { id: i64, kind: i64, own: u64, whole: u64, /** Rows of this line with everything in it. */ size: usize, /** The row of its Else. */ els: Option<usize> }
fn rows(lines: &[Line], out: &mut Vec<Row>) {
    let mut last_if = None;
    for l in lines {
        let at = out.len();
        if l.kind == ELSE && let Some(i) = last_if { let i: usize = i; out[i].els = Some(at) }
        last_if = (l.kind == IF).then_some(at);
        out.push(Row { id: l.id, kind: l.kind, own: own_hash(l), whole: whole_hash(l), size: 0, els: None });
        rows(&l.steps, out);
        out[at].size = out.len() - at;
    }
}
/// Give every wanted line the id of the line it is on the controller, or 0 when it is new.
/// First what did not change at all, then lines that say the same, then the ones with the same id.
fn identify(want: &mut [Line], live: &[Line]) {
    let (mut w, mut l) = (Vec::new(), Vec::new());
    rows(want, &mut w);
    rows(live, &mut l);
    let mut got: Vec<Option<usize>> = vec![None; w.len()];
    let mut taken = vec![false; l.len()];
    let by_id: HashMap<i64, usize> = l.iter().enumerate().map(|(j, r)| (r.id, j)).collect();
    let (mut by_whole, mut by_own): (HashMap<u64, Vec<usize>>, HashMap<u64, Vec<usize>>) = Default::default();
    for (j, r) in l.iter().enumerate() { by_whole.entry(r.whole).or_default().push(j); by_own.entry(r.own).or_default().push(j) }
    let empty = Vec::new();
    // A line that is still wanted under its own number is nobody else's: a second "delay 5 seconds" is a new one, also when
    // it stands before the first.
    let own_of: HashMap<i64, u64> = w.iter().filter(|r| r.id > 0 && r.kind != ELSE).map(|r| (r.id, r.own)).collect();
    let spoken: Vec<bool> = l.iter().map(|r| own_of.get(&r.id) == Some(&r.own)).collect();

    let mut i = 0;
    while i < w.len() {
        let r = &w[i];
        let free = |j: usize| l[j].whole == r.whole && l[j].size == r.size && !taken[j..j + r.size].iter().any(|t| *t);
        let hit = if r.kind == ELSE { None } else { by_id.get(&r.id).copied().filter(|j| free(*j)).or_else(|| by_whole.get(&r.whole).unwrap_or(&empty).iter().copied().find(|j| free(*j) && !spoken[*j..*j + r.size].iter().any(|s| *s))) };
        match hit {
            Some(j) => { for k in 0..w[i].size { got[i + k] = Some(j + k); taken[j + k] = true } i += w[i].size }
            None => i += 1,
        }
    }
    for i in 0..w.len() {
        if got[i].is_some() || w[i].kind == ELSE { continue }
        let hit = by_id.get(&w[i].id).copied().filter(|j| !taken[*j] && l[*j].own == w[i].own).or_else(|| by_own.get(&w[i].own).unwrap_or(&empty).iter().copied().find(|j| !taken[*j] && !spoken[*j]));
        if let Some(j) = hit { got[i] = Some(j); taken[j] = true }
    }
    for i in 0..w.len() {
        if got[i].is_some() || w[i].kind == ELSE { continue }
        if let Some(j) = by_id.get(&w[i].id).copied().filter(|j| !taken[*j] && l[*j].kind == w[i].kind) { got[i] = Some(j); taken[j] = true }
    }
    // An Else is the Else of its If, and nothing else.
    for i in 0..w.len() {
        if let (Some(j), Some(e)) = (got[i], w[i].els) && got[e].is_none() && let Some(le) = l[j].els && !taken[le] { got[e] = Some(le); taken[le] = true }
    }
    fn set(lines: &mut [Line], ids: &mut impl Iterator<Item = i64>) { for x in lines { x.id = ids.next().unwrap_or(0); set(&mut x.steps, ids) } }
    set(want, &mut got.into_iter().map(|g| g.map_or(0, |j| l[j].id)));
}

/// Positions of a longest run that is already in order: those lines need not move.
fn in_order(at: &[Option<usize>]) -> HashSet<usize> {
    let mut best: Vec<(usize, Option<usize>)> = vec![(0, None); at.len()];
    let mut tails: Vec<usize> = Vec::new();
    for (i, a) in at.iter().enumerate() {
        let Some(a) = a else { continue };
        let k = tails.partition_point(|&t| at[t].unwrap() < *a);
        best[i] = (k + 1, k.checked_sub(1).map(|p| tails[p]));
        if k == tails.len() { tails.push(i) } else { tails[k] = i }
    }
    let mut out = HashSet::new();
    let mut cur = tails.last().copied();
    while let Some(i) = cur { out.insert(i); cur = best[i].1 }
    out
}

/// Send what is needed to make the script look like `want`. Fills in the ids of new lines.
async fn sync<W: Wire>(w: &W, live_lines: &[Line], want: &mut [Line]) -> AreaResult<()> {
    identify(want, live_lines);
    let mut live = Live::of(live_lines);
    let mut keep = HashSet::new();
    for l in want.iter() { l.walk(&mut |l| { if l.id > 0 { keep.insert(l.id); } }) }

    let mut todo: VecDeque<(i64, &mut [Line])> = VecDeque::from([(0, want)]);
    while let Some((parent, lines)) = todo.pop_front() {
        // Which ones stand here already, and in which order.
        let here: HashMap<i64, usize> = live.kids.get(&parent).map(|k| k.iter().enumerate().map(|(i, id)| (*id, i)).collect()).unwrap_or_default();
        let at: Vec<Option<usize>> = lines.iter().map(|l| if l.kind == ELSE { None } else { here.get(&l.id).copied() }).collect();
        let stays = in_order(&at);
        for i in 0..lines.len() {
            let is_else = lines[i].kind == ELSE;
            if is_else && i > 0 {
                if lines[i].id == 0 {
                    let first = lines[i - 1].id;
                    let before = live.next(first);
                    lines[i].id = w.add(&lines[i], parent, before).await?;
                    live.own.insert(lines[i].id, Line { steps: vec![], enabled: true, ..lines[i].clone() });
                    live.put(lines[i].id, parent, before);
                }
            } else if !stays.contains(&i) {
                let before = (i + 1..lines.len()).find(|k| stays.contains(k)).map(|k| lines[k].id).unwrap_or(0);
                if lines[i].id == 0 {
                    lines[i].id = w.add(&lines[i], parent, before).await?;
                    live.own.insert(lines[i].id, Line { steps: vec![], expr: vec![], enabled: true, ..lines[i].clone() });
                    live.put(lines[i].id, parent, before);
                } else {
                    let els = live.els(lines[i].id);
                    w.shift(lines[i].id, parent, before).await?;
                    live.put(lines[i].id, parent, before);
                    if let Some(e) = els { live.put(e, parent, live.next(lines[i].id)) }
                }
            }
            let l = &lines[i];
            let was = live.own.get(&l.id).cloned().unwrap_or_default();
            if was.device != l.device || was.display.trim() != l.display.trim() || norm(&was.xml) != norm(&l.xml) { w.update(l.id, l).await? }
            tests(w, &mut live, l, &was.expr).await?;
            if was.enabled != l.enabled { w.enable(l.id, l.enabled).await? }
        }
        for l in lines.iter_mut() { if !l.steps.is_empty() { todo.push_back((l.id, &mut l.steps)) } }
    }

    // What is left over goes, from the outside in: what is inside goes with it.
    let mut gone: Vec<i64> = Vec::new();
    let mut look = vec![0];
    while let Some(p) = look.pop() {
        for id in live.kids.get(&p).cloned().unwrap_or_default() { if keep.contains(&id) || !live_line(live_lines, id) { look.push(id) } else { gone.push(id) } }
    }
    // The Else before its If.
    gone.sort_by_key(|id| live.own.get(id).map(|l| l.kind) != Some(ELSE));
    for id in gone {
        // A line with And / Or keeps its <expression> code items when the line itself is removed (seen on
        // 4.3.0: a bare RemoveCodeItem leaves them, and the script no longer reads back). Take the tests off
        // first, innermost last as when an expression shrinks; their operators and any Else go along with them.
        if let Some(src) = find(live_lines, id) {
            for t in src.expr.iter().rev().filter(|t| t.kind != OPERATOR) { w.remove(t.id).await?; }
        }
        w.remove(id).await?;
        live.drop(id);
    }
    Ok(())
}
fn live_line(lines: &[Line], id: i64) -> bool { find(lines, id).is_some() }

/// The And / Or part of one If or While.
async fn tests<W: Wire>(w: &W, live: &mut Live, l: &Line, was: &[Line]) -> AreaResult<()> {
    for (a, b) in was.iter().zip(&l.expr) {
        if own_hash(a) != own_hash(b) {
            if a.kind != b.kind { return Err(AreaError::bad_request("And / Or can only stand between two conditions.")) }
            w.update(a.id, b).await?;
        }
    }
    for t in l.expr.iter().skip(was.len()) { w.add_test(t, l.id).await?; }
    if was.len() > l.expr.len() {
        // Removing a test takes the Else along: put it aside first.
        let els = live.els(l.id);
        let parent = live.up.get(&l.id).copied().unwrap_or(0);
        if let Some(e) = els { w.shift(e, l.id, 0).await?; }
        let mut result = Ok(());
        for t in was[l.expr.len()..].iter().rev().filter(|t| t.kind != OPERATOR) { result = w.remove(t.id).await; if result.is_err() { break } }
        if let Some(e) = els { let after = live.next(e); w.shift(e, parent, after).await?; }
        result?;
    }
    Ok(())
}

/// What a change came to.
pub struct Applied { pub now: Vec<Line>, /** The outermost new lines. */ pub added: Vec<i64> }

/// Make the script on the controller look like `want` and prove it by reading it back. When it
/// does not work out, what was done is taken back.
pub async fn apply<W: Wire>(w: &W, cur: &[Line], want: &[Line]) -> AreaResult<Applied> {
    sound(want)?;
    let mut goal = want.to_vec();
    let mut now = cur.to_vec();
    let mut failed = None;
    for _ in 0..2 {
        if let Err(e) = sync(w, &now, &mut goal).await { failed = Some(e) }
        now = w.read().await?;
        if same(&now, want) {
            let old: HashSet<i64> = { let mut s = HashSet::new(); for l in cur { l.walk(&mut |l| { s.insert(l.id); }) } s };
            let mut added = vec![];
            fn outer(lines: &[Line], old: &HashSet<i64>, out: &mut Vec<i64>) { for l in lines { if old.contains(&l.id) { outer(&l.steps, old, out) } else { out.push(l.id) } } }
            outer(&now, &old, &mut added);
            return Ok(Applied { now, added });
        }
        if failed.is_some() { break }
    }
    let left = if same(&now, cur) { "Nothing was changed." } else {
        let mut back = cur.to_vec();
        let _ = sync(w, &now, &mut back).await;
        if w.read().await.is_ok_and(|n| same(&n, cur)) { "What was already done has been taken back." } else { "Part of it may have been done: look at the script before you go on." }
    };
    Err(match failed {
        Some(e) => AreaError { message: format!("{} {left}", e.message), ..e },
        None => AreaError::not_confirmed(format!("The controller answered, but the script does not read back as asked. {left}")),
    })
}

#[cfg(test)]
pub mod fake {
    //! The Director as seen on the sealed controller, quirks included.
    use super::*;
    use std::sync::Mutex;
    #[derive(Default)]
    pub struct Fake { pub lines: Mutex<Vec<Line>>, next: Mutex<i64>, pub calls: Mutex<Vec<String>>, pub deaf: Mutex<bool> }
    impl Fake {
        pub fn with(lines: Vec<Line>) -> Fake {
            let mut top = 0;
            for l in &lines { l.walk(&mut |l| { top = top.max(l.id); for e in &l.expr { top = top.max(e.id) } }) }
            Fake { lines: Mutex::new(lines), next: Mutex::new(top), ..Default::default() }
        }
        fn id(&self) -> i64 { let mut n = self.next.lock().unwrap(); *n += 1; *n }
        fn say(&self, s: String) { self.calls.lock().unwrap().push(s) }
    }
    fn cut(lines: &mut Vec<Line>, id: i64) -> Option<Vec<Line>> {
        let (p, i) = locate(lines, id, 0)?;
        let v = under_mut(lines, p)?;
        let l = v.remove(i);
        let pair = l.kind == IF && v.get(i).is_some_and(|n| n.kind == ELSE);
        Some(if pair { vec![l, v.remove(i)] } else { vec![l] })
    }
    impl Wire for Fake {
        async fn read(&self) -> AreaResult<Vec<Line>> { Ok(self.lines.lock().unwrap().clone()) }
        async fn add(&self, l: &Line, parent: i64, before: i64) -> AreaResult<i64> {
            self.say(format!("add {}", l.display));
            if *self.deaf.lock().unwrap() { return Ok(self.id()) }
            let id = self.id();
            let mut all = self.lines.lock().unwrap();
            let v = under_mut(&mut all, parent).ok_or_else(|| AreaError::internal("no parent"))?;
            let at = if before == 0 { v.len() } else { v.iter().position(|x| x.id == before).ok_or_else(|| AreaError::internal("no before"))? };
            if l.kind == ELSE && (at == 0 || v[at - 1].kind != IF || v.get(at).is_some_and(|n| n.kind == ELSE)) { return Err(AreaError::internal("else without if")) }
            v.insert(at, Line { id, enabled: true, expr: vec![], steps: vec![], ..l.clone() });
            Ok(id)
        }
        async fn add_test(&self, l: &Line, first: i64) -> AreaResult<i64> {
            self.say(format!("test {}", l.display));
            let id = self.id();
            find_mut(&mut self.lines.lock().unwrap(), first).ok_or_else(|| AreaError::internal("no if"))?.expr.push(Line { id, enabled: true, ..l.clone() });
            Ok(id)
        }
        async fn shift(&self, id: i64, parent: i64, before: i64) -> AreaResult<()> {
            self.say(format!("move {id} {parent} {before}"));
            let mut all = self.lines.lock().unwrap();
            if find(&all, id).is_some_and(|l| parent != 0 && l.contains(parent)) { return Err(AreaError::internal("into itself")) }
            let l = cut(&mut all, id).ok_or_else(|| AreaError::internal("no line"))?;
            let v = under_mut(&mut all, parent).ok_or_else(|| AreaError::internal("no parent"))?;
            let at = if before == 0 { v.len() } else { v.iter().position(|x| x.id == before).ok_or_else(|| AreaError::internal("no before"))? };
            v.splice(at..at, l);
            Ok(())
        }
        async fn remove(&self, id: i64) -> AreaResult<()> {
            self.say(format!("remove {id}"));
            let mut all = self.lines.lock().unwrap();
            // 4.3.0: a line that still carries an <expression> is not cleared by RemoveCodeItem; its tests
            // have to be taken off first. Model that so the read-back fails if we forget.
            if find(&all, id).is_some_and(|l| !l.expr.is_empty()) { return Ok(()) }
            if cut(&mut all, id).is_some() { return Ok(()) }
            // A test of an expression: its operator goes too, and so does the Else (seen live).
            fn drop(v: &mut Vec<Line>, id: i64) {
                for i in 0..v.len() {
                    if let Some(k) = v[i].expr.iter().position(|e| e.id == id) {
                        v[i].expr.drain(k.saturating_sub(1)..=k);
                        if v.get(i + 1).is_some_and(|n| n.kind == ELSE) { v.remove(i + 1); }
                        return;
                    }
                    drop(&mut v[i].steps, id);
                }
            }
            drop(&mut all, id);
            Ok(())
        }
        async fn update(&self, id: i64, l: &Line) -> AreaResult<()> {
            self.say(format!("update {id}"));
            fn set(v: &mut [Line], id: i64, l: &Line) { for x in v { if x.id == id { (x.device, x.display, x.xml) = (l.device, l.display.clone(), l.xml.clone()) } set(&mut x.expr, id, l); set(&mut x.steps, id, l) } }
            set(&mut self.lines.lock().unwrap(), id, l);
            Ok(())
        }
        async fn enable(&self, id: i64, on: bool) -> AreaResult<()> { self.say(format!("enable {id} {on}")); if let Some(l) = find_mut(&mut self.lines.lock().unwrap(), id) { l.enabled = on } Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::Fake;
    use super::*;

    fn cmd(id: i64) -> Line { Line { id, ..Line::new(COMMAND, 5, format!("c{id}"), format!("<devicecommand><command>C{id}</command></devicecommand>")) } }
    fn iff(id: i64, steps: Vec<Line>) -> Line { Line { id, steps, ..Line::new(IF, 5, format!("If {id}"), "<deviceconditional/>") } }
    fn els(id: i64, steps: Vec<Line>) -> Line { Line { id, steps, ..Line::new(ELSE, 1, "Else", "") } }
    fn op(id: i64, s: &str) -> Line { Line { id, ..Line::new(OPERATOR, 0, s, "") } }
    async fn to(cur: Vec<Line>, want: Vec<Line>) -> (Applied, Vec<String>) {
        let f = Fake::with(cur.clone());
        let a = apply(&f, &cur, &want).await.unwrap_or_else(|e| panic!("{} {:?}", e.message, f.calls.lock().unwrap()));
        assert!(same(&a.now, &want));
        let c = f.calls.lock().unwrap().clone();
        (a, c)
    }

    /// The same words a second time, before the first: the new line is the new one, so what is typed next goes behind it.
    #[tokio::test]
    async fn a_second_line_of_the_same_words_is_the_new_one() {
        let same_as = |n: i64| Line { id: 0, ..cmd(n) };
        let (a, calls) = to(vec![iff(1, vec![cmd(2)]), cmd(3)], vec![iff(1, vec![cmd(2), same_as(3)]), cmd(3)]).await;
        assert_eq!((a.added.clone(), a.now[0].steps[1].id, a.now[1].id, calls.len()), (vec![4], 4, 3, 1), "{calls:?}");
        let (a, _) = to(vec![cmd(1)], vec![same_as(1), cmd(1)]).await;
        assert_eq!((a.added, a.now[1].id), (vec![2], 1));
    }
    #[tokio::test]
    async fn a_long_script_moves_one_line_with_one_call() {
        let cur: Vec<Line> = (1..=200).map(cmd).collect();
        let mut want = cur.clone();
        let l = want.remove(0); want.push(l);
        let (_, calls) = to(cur.clone(), want).await;
        assert_eq!(calls, ["move 1 0 0"]);
        let mut want = cur.clone();
        want.remove(50);
        assert_eq!(to(cur, want).await.1, ["remove 51"]);
    }
    #[tokio::test]
    async fn an_if_travels_with_its_else() {
        let cur = vec![iff(1, vec![cmd(2)]), els(3, vec![cmd(4)]), cmd(5), iff(6, vec![])];
        let want = vec![cmd(5), Line { steps: vec![iff(1, vec![cmd(2)]), els(3, vec![cmd(4)])], ..iff(6, vec![]) }];
        assert_eq!(to(cur, want).await.1.len(), 1);
    }
    #[tokio::test]
    async fn inside_out() {
        // The inner If becomes the outer one.
        let cur = vec![iff(1, vec![iff(2, vec![cmd(3)])])];
        to(cur, vec![iff(2, vec![iff(1, vec![cmd(3)])])]).await;
    }
    #[tokio::test]
    async fn fewer_tests_keep_the_else() {
        let mut first = iff(1, vec![cmd(2)]);
        first.expr = vec![op(8, "OR"), iff(9, vec![])];
        let cur = vec![first, els(3, vec![cmd(4)]), cmd(5)];
        let mut want = cur.clone();
        want[0].expr.clear();
        let (a, calls) = to(cur, want.clone()).await;
        assert_eq!(a.now[1].id, 3, "{calls:?}");
        assert!(!calls.iter().any(|c| c.starts_with("add")), "{calls:?}");
        want[0].expr = vec![op(0, "AND"), iff(0, vec![]), op(0, "OR"), iff(0, vec![])];
        to(a.now, want).await;
    }
    #[tokio::test]
    async fn a_line_with_and_or_is_removed_expression_first() {
        // 4.3.0 leaves an <expression> behind when its line is removed in one call, so the tests come off first.
        let mut it = iff(1, vec![cmd(2)]);
        it.expr = vec![op(3, "OR"), iff(4, vec![])];
        let cur = vec![it, els(5, vec![cmd(6)]), cmd(7)];
        // Remove the compound If; its Else goes with it.
        let (a, calls) = to(cur.clone(), vec![cmd(7)]).await;
        assert!(a.now.len() == 1 && a.now[0].id == 7, "{calls:?}");
        let test_before_line = calls.iter().position(|c| c == "remove 4").zip(calls.iter().position(|c| c == "remove 1")).is_some_and(|(t, l)| t < l);
        assert!(test_before_line, "the expression test is removed before its line: {calls:?}");
        // Clearing the whole script works the same way.
        assert!(to(cur, vec![]).await.0.now.is_empty());
    }
    #[tokio::test]
    async fn new_and_old_ids_do_not_mix() {
        // Undo of "delete everything": the ids of the old script are used again by others.
        let old = vec![iff(1, vec![cmd(2), Line { enabled: false, ..cmd(3) }]), els(4, vec![cmd(5)])];
        let other = vec![Line { id: 1, ..cmd(77) }, Line { id: 2, ..cmd(78) }];
        to(other, old.clone()).await;
        to(vec![], old.clone()).await;
        assert!(to(old, vec![]).await.0.now.is_empty());
    }
    #[tokio::test]
    async fn any_script_becomes_any_other() {
        // A small random generator without a crate: many shapes, same lines, both ways.
        let mut seed = 7u64;
        let mut rnd = move |n: u64| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) % n };
        fn make(rnd: &mut dyn FnMut(u64) -> u64, id: &mut i64, depth: usize) -> Vec<Line> {
            let mut v = vec![];
            for _ in 0..rnd(5) {
                *id += 1;
                let me = *id;
                match rnd(4) {
                    0 if depth < 3 => {
                        let mut l = iff(me, make(rnd, id, depth + 1)); l.display = format!("If {}", rnd(4));
                        if rnd(3) == 0 { *id += 2; l.expr = vec![op(*id - 1, if rnd(2) == 0 { "AND" } else { "OR" }), Line { display: format!("t{}", rnd(3)), ..iff(*id, vec![]) }] }
                        v.push(l);
                        if rnd(2) == 0 { *id += 1; let e = *id; v.push(els(e, make(rnd, id, depth + 1))) }
                    }
                    _ => { let k = rnd(9) as i64; v.push(Line { id: me, enabled: rnd(5) != 0, ..cmd(k) }) }
                }
            }
            v
        }
        for _ in 0..400 {
            let (mut a, mut b) = (0, 0);
            let (x, y) = (make(&mut rnd, &mut a, 0), make(&mut rnd, &mut b, 0));
            to(x, y).await;
        }
    }
    #[tokio::test]
    async fn what_is_not_stored_is_not_called_done() {
        let f = Fake::with(vec![cmd(1)]);
        *f.deaf.lock().unwrap() = true;
        let e = apply(&f, &[cmd(1)], &[cmd(1), Line { id: 0, ..cmd(2) }]).await.err().unwrap();
        assert!(e.message.contains("does not read back") && e.message.contains("Nothing was changed"), "{}", e.message);
    }
    #[test]
    fn xml_in_and_out() {
        let l = vec![Line { expr: vec![op(3, "AND"), iff(4, vec![])], ..iff(1, vec![cmd(2), Line { id: 5, ..Line::new(COMMENT, 0, "a & b <c>", "") }]) }];
        let xml = format!("<?xml version=\"1.0\"?><codeitems>{}</codeitems>", l[0].to_xml());
        assert_eq!(from_xml(&xml).unwrap().0, l);
        assert_eq!(lines_from_json(&lines_json(&l)).unwrap(), l);
        assert!(from_xml("hello").is_err() && from_xml("<a/>").is_err());
        let shell = format!("<event><deviceid>1</deviceid><codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond/><subitems>{}</subitems></codeitem></event>", l[0].to_xml());
        assert_eq!(from_xml(&shell).unwrap().0, l);
    }
}
