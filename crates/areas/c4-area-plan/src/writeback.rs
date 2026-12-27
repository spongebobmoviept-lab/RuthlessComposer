//! Write a plan's captured programming INTO a saved Control4 project (`.c4p`) on disk.
//!
//! The inverse of `from_file`'s capture. Every reference in every script is pointed at the TARGET
//! project's OWN items, matched BY NAME against the target read as a house (so the same naming is
//! used on both sides). It never keeps a source number: a reference that cannot be matched with
//! confidence leaves its step out and is listed. The result is written to a NEW file and only put
//! in place after it has been read back and checked — so a wrong or half-written result is never
//! kept, and the original is never touched. No controller is involved.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

use crate::drivers::Drivers;
use crate::house::{self, House};

/// `write_programming`: take the programming a source plan holds and write it into a copy of a
/// target `.c4p`, every reference remapped to the target's own items by name.
pub async fn write_programming(ctx: &Ctx, a: &Args) -> AreaResult {
    if !a.bool_or("confirm", false)? {
        return Err(AreaError::bad_request("This writes programming into a copy of a project file. Set confirm: true to do it."));
    }
    let plan = crate::load::plan_of(ctx, a)?;
    let names = plan.get("programming names").cloned().unwrap_or(Value::Null);
    let programs: Vec<Value> = plan.get("programming").and_then(Value::as_array).cloned().unwrap_or_default();
    if programs.is_empty() {
        return Err(AreaError::bad_request("This plan carries no programming to write. Make it with from_house or from_file from a house that has programming."));
    }
    let into = PathBuf::from(a.str("into")?.trim());
    let out = match a.opt_str("out")?.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(s) => PathBuf::from(s),
        None => default_out(&into),
    };
    let overwrite = a.bool_or("overwrite", false)?;
    let source_file = a.opt_str("source_file")?.map(|s| PathBuf::from(s.trim()));

    // Data-loss guard: compare RESOLVED paths, not text, so "SAME.C4P" / "../in/same.c4p" can't open
    // the original for writing while it is being read. The write also goes to a temp file first.
    if same_file(&into, &out) {
        return Err(AreaError::bad_request("out must be a different file from into: the original project is never written over."));
    }
    if out.exists() && !overwrite {
        return Err(AreaError::bad_request(format!("{} already exists. Set overwrite: true to replace it.", out.display())));
    }

    let names2 = names.clone();
    let summary = tokio::task::spawn_blocking(move || -> Result<Value, String> {
        run(&into, &out, &names2, &programs, source_file.as_deref(), overwrite)
    })
    .await
    .map_err(|e| AreaError::internal(e.to_string()))?
    .map_err(AreaError::bad_request)?;
    Ok(summary)
}

fn default_out(into: &Path) -> PathBuf {
    let stem = into.file_stem().and_then(|s| s.to_str()).unwrap_or("project");
    let ext = into.extension().and_then(|s| s.to_str()).unwrap_or("c4p");
    into.with_file_name(format!("{stem}-with-programming.{ext}"))
}

/// Same file on disk, by resolved path (case and `..` folded away), even when `out` does not exist yet.
fn same_file(into: &Path, out: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).ok();
    let out_resolved = canon(out).or_else(|| {
        let parent = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
        Some(canon(parent)?.join(out.file_name()?))
    });
    match (canon(into), out_resolved) {
        (Some(a), Some(b)) => a == b,
        _ => into == out,
    }
}

// ----------------------------------------------------------------------------- the work

struct Report {
    written: usize,
    captured: usize,
    events: usize,
    names_mapped: usize,
    not_mapped: Vec<Value>,
    replaced: Vec<String>,
    left_target_alone: Vec<String>,
}

fn run(into: &Path, out: &Path, names: &Value, programs: &[Value], source_file: Option<&Path>, _overwrite: bool) -> Result<Value, String> {
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let xml = crate::extract_c4p(into, tmp.path())?;
    let root = Element::parse(&xml).map_err(|e| format!("The target project could not be read: {e}"))?;
    let dir = tmp.path().to_path_buf();
    let dr = Drivers::new(move |f| Some(dir.join(f)).filter(|p| p.is_file()));
    let target = house::House::read(&root, &dr);
    let proj = c4_area_programming::remap::proj_from_project(&root);
    let lut = Lut::build(&target);

    // Driver files, for the driver-variable safety check (only if the source file is given too).
    let target_drivers = read_drivers(tmp.path());
    let (src_tmp, source_drivers) = match source_file {
        Some(sf) => {
            let st = tempfile::tempdir().map_err(|e| e.to_string())?;
            let _ = crate::extract_c4p(sf, st.path());
            let drv = read_drivers(st.path());
            (Some(st), Some(drv))
        }
        None => (None, None),
    };
    let _ = &src_tmp;

    let mut rep = Report { written: 0, captured: 0, events: 0, names_mapped: 0, not_mapped: vec![], replaced: vec![], left_target_alone: vec![] };
    let mut mapped_keys = std::collections::BTreeSet::new();
    let mut all_keys = std::collections::BTreeSet::new();
    let mut to_write: Vec<Wrote> = vec![];

    for ev in programs {
        let on = ev.get("on").and_then(Value::as_str).unwrap_or("an event").to_string();
        let device = ev.get("device").and_then(Value::as_i64).unwrap_or(0);
        let event = ev.get("event").and_then(Value::as_i64).unwrap_or(0);
        let off = ev.get("off").and_then(Value::as_bool).unwrap_or(false);
        let script = ev.get("script").cloned().unwrap_or(Value::Array(vec![]));
        let captured = c4_area_programming::remap::step_count(&script).map_err(|e| e.message)?;
        rep.captured += captured;

        // The event's owner, by name (never a number fallback). Variables is the same agent everywhere.
        let owner = if device == 100_001 { Some(100_001) } else { lut.owner(device, names) };
        let Some(owner) = owner else {
            rep.not_mapped.push(json!({ "at": on, "reason": format!("the event's owner (\"{}\") is not in this project, so its script has nowhere to go", lut.owner_name(device, names, &on)), "steps": captured }));
            continue;
        };
        // The event number. For a variable-triggered event it is the variable's id, which must be
        // re-found by name; for a normal device it is a driver event number and stays.
        let event_new = if device == 100_001 {
            match ev.get("trigger").and_then(|t| t.get("variable")).and_then(Value::as_str) {
                Some(var) => match lut.project_var(var) {
                    Some(id) => id,
                    None => { rep.not_mapped.push(json!({ "at": on, "reason": format!("the variable \"{var}\" this event watches is not in this project"), "steps": captured })); continue; }
                },
                None => { rep.not_mapped.push(json!({ "at": on, "reason": "this event is triggered by something (a schedule, a timer or a variable) the file does not let us re-find by name here", "steps": captured })); continue; }
            }
        } else {
            event
        };

        // Resolve every reference the script uses — or leave its step out. Never keep an old number.
        let keys = c4_area_programming::remap::uses_of(&script).map_err(|e| e.message)?;
        let mut now: BTreeMap<String, Option<String>> = BTreeMap::new();
        for k in &keys {
            all_keys.insert(k.clone());
            match lut.resolve(k, names, source_drivers.as_ref(), &target_drivers) {
                Ok(tk) => { now.insert(k.clone(), Some(tk)); mapped_keys.insert(k.clone()); }
                Err(_) => { now.insert(k.clone(), None); }
            }
        }
        let rw = c4_area_programming::remap::rewrite_event(&proj, &script, &now).map_err(|e| e.message)?;
        for ls in &rw.left_out {
            let reason = ls.keys.first().map(|k| lut.reason(k, names)).unwrap_or_else(|| "a reference could not be matched".into());
            rep.not_mapped.push(json!({ "at": on, "step": ls.text, "reason": reason, "steps": ls.steps }));
        }
        rep.written += rw.written;

        if rw.written == 0 {
            // Nothing of this event survived. Do NOT empty the target's own programming for it.
            if target_has_programming(&root, owner, event_new) {
                rep.left_target_alone.push(on.clone());
            }
            continue;
        }
        if target_has_programming(&root, owner, event_new) {
            rep.replaced.push(on.clone());
        }
        rep.events += 1;
        to_write.push(Wrote { owner, event: event_new, off, xml: rw.codeitems_xml, src_device: device, src_event: event });
    }
    rep.names_mapped = mapped_keys.len();

    // Build the new project and write it to a TEMP file, then verify, then move into place.
    let new_xml = splice(&root, &to_write);
    let part = out.with_extension(format!("{}.part", out.extension().and_then(|e| e.to_str()).unwrap_or("c4p")));
    let _ = std::fs::remove_file(&part);
    rewrite_c4p(into, &part, &new_xml)?;

    // VERIFY by reading the written file back: numbers -> names, compared with the source. This can
    // fail — if any step did not land on the item with the same name as in the source, the result is
    // thrown away and nothing is published. It returns the steps actually found in the written file.
    let read_back = match verify(&part, names, programs, &to_write) {
        Ok(n) => n,
        Err(bad) => {
            let _ = std::fs::remove_file(&part);
            return Err(format!("The written programming did not read back correctly, so nothing was saved: {bad}"));
        }
    };
    // Atomic publish.
    std::fs::rename(&part, out).map_err(|e| format!("The result could not be put in place: {e}"))?;

    // Honest, and able to be false: every captured step is accounted for only if the file really holds
    // the steps we meant to write (read back) AND the rest are listed as not mapped.
    let left = rep.not_mapped.iter().map(|n| n["steps"].as_u64().unwrap_or(0) as usize).sum::<usize>();
    let all = read_back == rep.written && rep.captured == read_back + left;
    Ok(json!({
        "result_path": out.display().to_string(),
        "written": rep.written,
        "captured": rep.captured,
        "events": rep.events,
        "names_mapped": rep.names_mapped,
        "names_total": all_keys.len(),
        "not_mapped": rep.not_mapped,
        "replaced_target_programming": rep.replaced,
        "left_target_programming_alone": rep.left_target_alone,
        "all_accounted": all,
        "verified": true,
    }))
}

// ----------------------------------------------------------------------------- target lookups

/// Everything in the target needed to find a captured reference again by name.
struct Lut {
    /// (arrow name "Room->Device", device driver file) -> device indices. More than one = ambiguous.
    devs: HashMap<(String, String), Vec<usize>>,
    /// device index -> (device item id, its part item ids by part number).
    dev_ids: Vec<(i64, Vec<Option<i64>>)>,
    /// "Variables->Name" -> variable id.
    vars: HashMap<String, i64>,
    /// scene name -> scene id.
    scenes: HashMap<String, i64>,
    /// room name -> room id (rooms can own events and be acted on).
    rooms: HashMap<String, Vec<i64>>,
    lighting: i64,
}
impl Lut {
    fn build(h: &House) -> Lut {
        let mut devs: HashMap<(String, String), Vec<usize>> = HashMap::new();
        let mut dev_ids = vec![];
        for (n, d) in h.devs.iter().enumerate() {
            let room = h.rooms.get(d.room).map(|r| r.name.as_str()).unwrap_or("");
            devs.entry((format!("{room}->{}", d.name), d.file.clone())).or_default().push(n);
            dev_ids.push((d.id.trim().parse().unwrap_or(0), d.parts.iter().map(|p| p.as_ref().and_then(|s| s.trim().parse().ok())).collect()));
        }
        let vars = h.vars.iter().filter_map(|(id, v)| Some((format!("Variables->{}", v.get("name")?.as_str()?), id.trim().parse().ok()?))).collect();
        let scenes = h.scenes.iter().filter_map(|s| Some((s.name.clone(), s.id.trim().parse().ok()?))).collect();
        let mut rooms: HashMap<String, Vec<i64>> = HashMap::new();
        for r in &h.rooms { if let Ok(id) = r.id.trim().parse() { rooms.entry(r.name.clone()).or_default().push(id); } }
        Lut { devs, dev_ids, vars, scenes, rooms, lighting: h.lighting.trim().parse().unwrap_or(0) }
    }

    /// A room by name (an event owner or a step's target). `None` if absent or the name is ambiguous.
    fn room(&self, name: &str) -> Option<i64> {
        match self.rooms.get(name).map(|v| &v[..]) { Some([id]) => Some(*id), _ => None }
    }

    fn device(&self, name: &str, driver: &str) -> Result<usize, String> {
        match self.devs.get(&(name.to_string(), driver.to_string())).map(|v| &v[..]) {
            Some([n]) => Ok(*n),
            Some([]) | None => Err(format!("\"{name}\" is not in this project")),
            Some(_) => Err(format!("\"{name}\" matches more than one device here, so it cannot be placed with confidence")),
        }
    }

    /// The owner device of an event, by name. `None` with no confident match (never a number fallback).
    fn owner(&self, device: i64, names: &Value) -> Option<i64> {
        let info = names.get(format!("item:{device}"))?;
        let name = info.get("name").and_then(Value::as_str)?;
        if info.get("room").and_then(Value::as_bool) == Some(true) {
            return self.room(name);
        }
        let driver = info.get("driver").and_then(Value::as_str).unwrap_or("");
        let n = self.device(name, driver).ok()?;
        // A script's owner is the device itself (part 0) or a part; use the part if the capture names one.
        match info.get("part").and_then(Value::as_u64) {
            Some(p) => self.dev_ids[n].1.get(p as usize - 1).copied().flatten(),
            None => Some(self.dev_ids[n].0),
        }
    }
    fn owner_name(&self, device: i64, names: &Value, on: &str) -> String {
        names.get(format!("item:{device}")).and_then(|v| v.get("name")).and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| on.to_string())
    }

    fn project_var(&self, name: &str) -> Option<i64> {
        self.vars.get(&format!("Variables->{name}")).copied()
    }

    /// Resolve one reference key to the target key it becomes, by name. `Err` = leave the step out.
    fn resolve(&self, key: &str, names: &Value, source_drivers: Option<&HashMap<String, Vec<u8>>>, target_drivers: &HashMap<String, Vec<u8>>) -> Result<String, String> {
        let info = names.get(key).cloned().unwrap_or(Value::Null);
        let is = |f: &str| info.get(f).and_then(Value::as_bool) == Some(true);
        if key.starts_with("item:") {
            if is("unresolved") {
                return Err(self.reason(key, names));
            }
            let name = info.get("name").and_then(Value::as_str).ok_or_else(|| self.reason(key, names))?;
            if is("room") {
                let id = self.room(name).ok_or_else(|| format!("the room \"{name}\" is not in this project (or more than one has that name)"))?;
                return Ok(format!("item:{id}"));
            }
            let driver = info.get("driver").and_then(Value::as_str).unwrap_or("");
            let n = self.device(name, driver)?;
            match info.get("part").and_then(Value::as_u64) {
                Some(p) => {
                    let id = self.dev_ids[n].1.get(p as usize - 1).copied().flatten().ok_or_else(|| format!("\"{name}\" has no part {p} in this project"))?;
                    Ok(format!("item:{id}"))
                }
                None => Ok(format!("item:{}", self.dev_ids[n].0)),
            }
        } else if key.starts_with("var:") {
            if is("project_variable") {
                let name = info.get("name").and_then(Value::as_str).ok_or_else(|| self.reason(key, names))?;
                let bare = name.strip_prefix("Variables->").unwrap_or(name);
                let id = self.project_var(bare).ok_or_else(|| format!("the variable \"{bare}\" is not in this project"))?;
                Ok(format!("var:100001,{id}"))
            } else if is("driver_variable") {
                self.driver_variable(key, &info, source_drivers, target_drivers)
            } else {
                Err(self.reason(key, names))
            }
        } else if key.starts_with("entry:") {
            // A lighting scene by name. Timers and macros are not re-found from the file.
            if is("agent_entry") || info.get("name").is_none() {
                return Err("a timer or macro this step uses cannot be re-found by name from the file".into());
            }
            let name = info.get("name").and_then(Value::as_str).unwrap_or("");
            let id = self.scenes.get(name).ok_or_else(|| format!("the scene \"{name}\" is not in this project"))?;
            Ok(format!("entry:{},{id}", self.lighting))
        } else {
            Err(format!("{key} is of a kind that cannot be mapped"))
        }
    }

    /// A driver's own variable: its number means something only when the driver is byte-for-byte the
    /// same in both projects. Then map the device by name and keep the number; otherwise leave it out.
    fn driver_variable(&self, key: &str, info: &Value, source_drivers: Option<&HashMap<String, Vec<u8>>>, target_drivers: &HashMap<String, Vec<u8>>) -> Result<String, String> {
        let of = info.get("of").and_then(Value::as_str).ok_or("a driver's own variable with no device named")?;
        // The var key is var:<device>,<number>; keep the number, move the device.
        let number = key.split_once(',').map(|x| x.1).unwrap_or("");
        // Find the device by name; its driver file must match byte-for-byte on both sides.
        let n = self.devs.iter().find(|((nm, _), _)| nm == of).and_then(|(_, v)| v.first().copied())
            .ok_or_else(|| format!("the device \"{of}\" (whose driver variable this is) is not in this project"))?;
        let driver = self.devs.iter().find(|(_, v)| v.first() == Some(&n)).map(|((_, d), _)| d.clone()).unwrap_or_default();
        let same = match (source_drivers, target_drivers.get(&driver.to_lowercase())) {
            (Some(src), Some(tb)) => src.get(&driver.to_lowercase()).map(|sb| sb == tb).unwrap_or(false),
            _ => false,
        };
        if !same {
            return Err(format!("a driver's own variable on \"{of}\": its number is set by the driver, and the driver here could not be confirmed identical, so the step is left for a person to redo"));
        }
        Ok(format!("var:{},{number}", self.dev_ids[n].0))
    }

    /// A plain-words reason a reference was left rather than guessed.
    fn reason(&self, key: &str, names: &Value) -> String {
        let info = names.get(key);
        let is = |f: &str| info.and_then(|e| e.get(f)).and_then(Value::as_bool) == Some(true);
        let name = info.and_then(|e| e.get("name")).and_then(Value::as_str).unwrap_or("something");
        if key.starts_with("var:") && is("driver_variable") {
            format!("a driver's own variable on \"{}\": its number cannot be trusted across projects, so the step is left for a person to redo", info.and_then(|e| e.get("of")).and_then(Value::as_str).unwrap_or(name))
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
}

// ----------------------------------------------------------------------------- splice, zip, verify

/// One event's programming, rewritten and ready to splice, with the source event it came from (so
/// the read-back check can match them up by meaning).
struct Wrote {
    owner: i64,
    event: i64,
    off: bool,
    xml: String,
    src_device: i64,
    src_event: i64,
}

fn target_has_programming(root: &Element, device: i64, event: i64) -> bool {
    root.child("event_mgr").into_iter().flat_map(|m| &m.children).any(|c| {
        c.name == "event"
            && c.child_text("deviceid").and_then(|t| t.trim().parse::<i64>().ok()) == Some(device)
            && c.child_text("eventid").and_then(|t| t.trim().parse::<i64>().ok()) == Some(event)
            && c.iter("codeitem").count() > 1
    })
}

fn splice(root: &Element, events: &[Wrote]) -> String {
    let mut root = root.clone();
    let mgr = match root.children.iter_mut().find(|c| c.name == "event_mgr") {
        Some(m) => m,
        None => {
            root.children.push(Element::new("event_mgr"));
            root.children.last_mut().unwrap()
        }
    };
    for Wrote { owner: device, event, off, xml: steps, .. } in events {
        mgr.children.retain(|c| {
            !(c.name == "event"
                && c.child_text("deviceid").and_then(|t| t.trim().parse::<i64>().ok()) == Some(*device)
                && c.child_text("eventid").and_then(|t| t.trim().parse::<i64>().ok()) == Some(*event))
        });
        let shell = format!(
            "<codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><subitems>{steps}</subitems><creator>0</creator><creatorstate></creatorstate><enabled>{}</enabled></codeitem>",
            if *off { "False" } else { "True" }
        );
        if let Ok(el) = Element::parse(&format!("<event><deviceid>{device}</deviceid><eventid>{event}</eventid>{shell}</event>")) {
            mgr.children.push(el);
        }
    }
    root.to_xml()
}

fn read_drivers(dir: &Path) -> HashMap<String, Vec<u8>> {
    let mut out = HashMap::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if let (Some(name), Ok(bytes)) = (e.file_name().to_str().map(|s| s.to_lowercase()), std::fs::read(e.path())) {
                out.insert(name, bytes);
            }
        }
    }
    out
}

fn read_project_entry(path: &Path) -> Result<String, String> {
    const MAX: u64 = 256 * 1024 * 1024;
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).map_err(|e| e.to_string())?).map_err(|_| "not a .c4p".to_string())?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        if f.name().ok().map(|n| n.rsplit(['/', '\\']).next().unwrap_or("").eq_ignore_ascii_case("project.xml")).unwrap_or(false) {
            let mut s = String::new();
            Read::take(&mut f, MAX).read_to_string(&mut s).map_err(|e| e.to_string())?;
            return Ok(s);
        }
    }
    Err("no project.xml".into())
}

/// A copy of `src`, with `project.xml` replaced by `new_xml`; every other entry kept byte for byte.
fn rewrite_c4p(src: &Path, out: &Path, new_xml: &str) -> Result<(), String> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(src).map_err(|e| e.to_string())?).map_err(|_| "not a .c4p".to_string())?;
    let mut w = zip::ZipWriter::new(std::fs::File::create(out).map_err(|e| format!("the result could not be written: {e}"))?);
    let how = zip::write::SimpleFileOptions::default();
    let mut wrote = false;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let name = match f.name().ok() { Some(n) => n.to_string(), None => continue };
        if f.is_dir() {
            w.add_directory(name.as_str(), how).map_err(|e| e.to_string())?;
            continue;
        }
        let is_project = !wrote && name.rsplit(['/', '\\']).next().unwrap_or("").eq_ignore_ascii_case("project.xml");
        w.start_file(name.as_str(), how).map_err(|e| e.to_string())?;
        if is_project {
            w.write_all(new_xml.as_bytes()).map_err(|e| e.to_string())?;
            wrote = true;
        } else {
            let mut data = Vec::new();
            f.read_to_end(&mut data).map_err(|e| e.to_string())?;
            w.write_all(&data).map_err(|e| e.to_string())?;
        }
    }
    if !wrote {
        return Err("there is no project.xml in the target to replace".into());
    }
    w.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Read the written `.c4p` back and confirm, BY NAME, that every event we wrote landed on the right
/// item with the right references. The result is captured exactly as a house, so its ids turn back
/// into names the same way the source's did; the two name-sets per event must match.
fn verify(result: &Path, src_names: &Value, src_programs: &[Value], wrote: &[Wrote]) -> Result<usize, String> {
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let xml = read_project_entry(result).and_then(|_| crate::extract_c4p(result, tmp.path()))?;
    let root = Element::parse(&xml).map_err(|e| e.to_string())?;
    let dir = tmp.path().to_path_buf();
    let dr = Drivers::new(move |f| Some(dir.join(f)).filter(|p| p.is_file()));
    let res = house::House::read(&root, &dr);
    let mut read_back = 0usize;
    // The multiset of reference NAMES a captured event's script uses, turned back from numbers through
    // the project it belongs to (the result through the result house, the source through its own names).
    let names_in = |programs: &[Value], names: &Value, device: i64, event: i64| -> Option<Vec<String>> {
        let ev = programs.iter().find(|e| e.get("device").and_then(Value::as_i64) == Some(device) && e.get("event").and_then(Value::as_i64) == Some(event))?;
        let script = ev.get("script").cloned().unwrap_or(Value::Array(vec![]));
        let keys = c4_area_programming::remap::uses_of(&script).ok()?;
        let mut v: Vec<String> = keys.iter().map(|k| label(names.get(k))).collect();
        v.sort();
        Some(v)
    };
    for w in wrote {
        // The result event, read back and turned into names through the TARGET's own structure.
        let r_ev = res.programs.iter().find(|e| e.get("device").and_then(Value::as_i64) == Some(w.owner) && e.get("event").and_then(Value::as_i64) == Some(w.event))
            .ok_or_else(|| format!("the event the write-back placed on {}/{} is not in the written file", w.owner, w.event))?;
        read_back += c4_area_programming::remap::step_count(&r_ev.get("script").cloned().unwrap_or(Value::Array(vec![]))).unwrap_or(0);
        let got = names_in(&res.programs, &res.programming_names, w.owner, w.event)
            .ok_or_else(|| format!("the event the write-back placed on {}/{} is not in the written file", w.owner, w.event))?;
        // The SOURCE event it came from, in the source's own names.
        let want = names_in(src_programs, src_names, w.src_device, w.src_event).unwrap_or_default();
        // Every reference the written event uses must be one THIS source event used (a step that landed
        // on the wrong item would carry a name the source event never referenced). Counts included, so a
        // step cannot be silently duplicated or dropped onto another item.
        let mut want_left = want.clone();
        for nm in &got {
            if nm == "?" { continue } // a name the house could not render either side; not evidence of a wrong target.
            match want_left.iter().position(|w| w == nm) {
                Some(i) => { want_left.remove(i); }
                None => return Err(format!(
                    "a written step points at \"{nm}\", which the source event \"{}\" never used — it landed on the wrong item (written {got:?} vs source {want:?})",
                    src_programs.iter().find(|e| e.get("device").and_then(Value::as_i64) == Some(w.src_device)).and_then(|e| e.get("on")).and_then(Value::as_str).unwrap_or("?")
                )),
            }
        }
    }
    Ok(read_back)
}

/// A stable label for a reference, the same for the source and for the written result (both go
/// through the same capture), so the two can be compared by name.
fn label(info: Option<&Value>) -> String {
    let Some(info) = info else { return "?".into() };
    if let Some(n) = info.get("name").and_then(Value::as_str) {
        return n.to_string();
    }
    if info.get("driver_variable").and_then(Value::as_bool) == Some(true) {
        if let Some(of) = info.get("of").and_then(Value::as_str) {
            return format!("{of}~var");
        }
    }
    "?".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_c4p(path: &Path, project: &str) {
        let how = zip::write::SimpleFileOptions::default();
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        z.start_file("project.xml", how).unwrap();
        z.write_all(project.as_bytes()).unwrap();
        for f in ["drivers/tv.c4i", "drivers/amp.c4i"] {
            z.start_file(f, how).unwrap();
            z.write_all(b"<x/>").unwrap();
        }
        z.finish().unwrap();
    }

    // The read-back check must be ABLE TO FAIL: a step that lands on the wrong-named target item is
    // caught, even though the counts would balance. Here the "result" has the Theater event running
    // the Amp, but the source event ran the Receiver — verify must reject it.
    #[test]
    fn verify_catches_a_step_on_the_wrong_item() {
        let dr = Drivers::new(|_| None);
        // Source: the event runs the Receiver (part 21).
        let source = "<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
            <item><id>10</id><name>Theater</name><type>8</type><subitems>\
                <item><id>20</id><name>Receiver</name><type>6</type><subitems><item><id>21</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
                <item><id>30</id><name>Amp</name><type>6</type><subitems><item><id>31</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
            </subitems></item></subitems></item></systemitems>\
            <event_mgr><event><deviceid>10</deviceid><eventid>1</eventid>\
                <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
                <codeitem><id>6</id><device>21</device><type>1</type><display>Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            </event></event_mgr></project>";
        let src = house::House::read(&Element::parse(source).unwrap(), &dr);

        // Result: the event (31/1) wrongly runs the Amp (part 30) instead of the Receiver.
        let d = tempfile::tempdir().unwrap();
        let wrong = "<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
            <item><id>31</id><name>Theater</name><type>8</type><subitems>\
                <item><id>50</id><name>Receiver</name><type>6</type><subitems><item><id>10</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
                <item><id>21</id><name>Amp</name><type>6</type><subitems><item><id>30</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
            </subitems></item></subitems></item></systemitems>\
            <event_mgr><event><deviceid>31</deviceid><eventid>1</eventid>\
                <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
                <codeitem><id>6</id><device>30</device><type>1</type><display>Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            </event></event_mgr></project>";
        let result = d.path().join("wrong.c4p");
        write_c4p(&result, wrong);

        let wrote = vec![Wrote { owner: 31, event: 1, off: false, xml: String::new(), src_device: 10, src_event: 1 }];
        let err = verify(&result, &src.programming_names, &src.programs, &wrote);
        assert!(err.is_err(), "a step on the wrong-named item must be caught by the read-back check");
        assert!(err.unwrap_err().contains("wrong item"), "the message says the step landed on the wrong item");

        // And the SAME check passes when the result runs the right item (the Receiver, part 10).
        let right = wrong.replace("<device>30</device>", "<device>10</device>");
        let okp = d.path().join("right.c4p");
        write_c4p(&okp, &right);
        assert_eq!(verify(&okp, &src.programming_names, &src.programs, &wrote).unwrap(), 1, "the right result reads back one step");
    }
}
