//! Write a plan's captured programming INTO a saved Control4 project (`.c4p`) on disk.
//!
//! The inverse of `from_file`'s capture. It reads the programming a plan carries (from `from_house`
//! or `from_file`), works out what every id becomes in the target project by NAME with the shared
//! [`c4_area_programming::remap`] engine, and writes the remapped scripts into a COPY of the target
//! `.c4p`. The original file is never changed; a controller is never touched (loading the result
//! onto a house is the separate, guarded `load` op). Steps whose references cannot be matched with
//! confidence are reported in `not_mapped`, never guessed and never silently dropped.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use c4_area_programming::remap::{self, Remap};

/// `write_programming`: take the programming a source plan holds and write it into a copy of a
/// target `.c4p`, every reference remapped to the target's own items by name.
pub async fn write_programming(ctx: &Ctx, a: &Args) -> AreaResult {
    if !a.bool_or("confirm", false)? {
        return Err(AreaError::bad_request("This writes programming into a copy of a project file. Set confirm: true to do it."));
    }
    // The source plan: given as plan / path / name, like every other plan op.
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
    if out == into {
        return Err(AreaError::bad_request("out must be a different file from into: the original project is never written over."));
    }

    let (names, programs) = (names, programs);
    let (summary, _) = tokio::task::spawn_blocking(move || -> Result<(Value, ()), String> {
        let project = read_project_xml(&into)?;
        let root = Element::parse(&project).map_err(|e| format!("The target project could not be read: {e}"))?;
        let target = remap::proj_from_project(&root);
        let r = remap::remap(&target, &names, &programs).map_err(|e| e.message)?;
        let new_xml = splice(&root, &r)?;
        rewrite_c4p(&into, &out, &new_xml)?;
        Ok((report(&r, &out), ()))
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

fn report(r: &Remap, out: &Path) -> Value {
    json!({
        "result_path": out.display().to_string(),
        "written": r.written_steps,
        "names_mapped": r.names_mapped,
        "events": r.events.len(),
        "not_mapped": r.not_mapped.iter().map(|n| json!({ "at": n.at, "reason": n.reason, "steps": n.steps })).collect::<Vec<_>>(),
        "captured": r.captured_steps,
        // The honesty line: every captured step is either written or listed above.
        "all_accounted": r.captured_steps == r.written_steps + r.not_mapped.iter().map(|n| n.steps).sum::<usize>(),
    })
}

/// Read just the `project.xml` entry of a `.c4p`. Reading one named entry's bytes into memory is
/// safe: nothing is written to disk, so the unpack-escape the sanitizer guards against cannot arise.
fn read_project_xml(path: &Path) -> Result<String, String> {
    const MAX: u64 = 256 * 1024 * 1024;
    let file = std::fs::File::open(path).map_err(|e| format!("The project file could not be opened: {e}"))?;
    let mut z = zip::ZipArchive::new(file).map_err(|_| "This is not a saved project (.c4p).".to_string())?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let is = f.name().ok().map(|n| n.rsplit(['/', '\\']).next().unwrap_or("").eq_ignore_ascii_case("project.xml")).unwrap_or(false);
        if is {
            let mut s = String::new();
            Read::take(&mut f, MAX).read_to_string(&mut s).map_err(|e| e.to_string())?;
            return Ok(s);
        }
    }
    Err("There is no project in this file.".into())
}

/// A copy of `src`, with `project.xml` replaced by `new_xml`; every other entry is kept byte for
/// byte. The original is never changed.
fn rewrite_c4p(src: &Path, out: &Path, new_xml: &str) -> Result<(), String> {
    let file = std::fs::File::open(src).map_err(|e| format!("The project file could not be opened: {e}"))?;
    let mut z = zip::ZipArchive::new(file).map_err(|_| "This is not a saved project (.c4p).".to_string())?;
    let out_file = std::fs::File::create(out).map_err(|e| format!("The result could not be written: {e}"))?;
    let mut w = zip::ZipWriter::new(out_file);
    let how = zip::write::SimpleFileOptions::default();
    let mut wrote_project = false;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let name = match f.name().ok() {
            Some(n) => n.to_string(),
            None => continue,
        };
        if f.is_dir() {
            w.add_directory(name.as_str(), how).map_err(|e| e.to_string())?;
            continue;
        }
        let is_project = name.rsplit(['/', '\\']).next().unwrap_or("").eq_ignore_ascii_case("project.xml") && !wrote_project;
        w.start_file(name.as_str(), how).map_err(|e| e.to_string())?;
        if is_project {
            w.write_all(new_xml.as_bytes()).map_err(|e| e.to_string())?;
            wrote_project = true;
        } else {
            let mut data = Vec::new();
            f.read_to_end(&mut data).map_err(|e| e.to_string())?;
            w.write_all(&data).map_err(|e| e.to_string())?;
        }
    }
    if !wrote_project {
        return Err("There is no project in this file.".into());
    }
    w.finish().map_err(|e| e.to_string())?;
    Ok(())
}

/// Put the remapped events into a copy of the project's `event_mgr`, and return the new project
/// XML. An event the project already has (same owner id and event number) has its script replaced;
/// one it does not yet have is added. Everything else in the project is left exactly as it was.
fn splice(root: &Element, r: &Remap) -> Result<String, String> {
    let mut root = root.clone();
    let mgr = match root.children.iter_mut().find(|c| c.name == "event_mgr") {
        Some(m) => m,
        None => {
            root.children.push(Element::new("event_mgr"));
            root.children.last_mut().unwrap()
        }
    };
    for ev in &r.events {
        // Remove any event the project already has for this owner + event number.
        mgr.children.retain(|c| {
            !(c.name == "event"
                && c.child_text("deviceid").and_then(|t| t.trim().parse::<i64>().ok()) == Some(ev.device)
                && c.child_text("eventid").and_then(|t| t.trim().parse::<i64>().ok()) == Some(ev.event))
        });
        let el = Element::parse(&event_xml(ev)).map_err(|e| format!("a rewritten event could not be built: {e}"))?;
        mgr.children.push(el);
    }
    Ok(root.to_xml())
}

/// One `<event>` in the Director's own form: the script lives under an id-0 shell codeitem (its
/// `enabled` carries the whole-event on/off, Composer's Disable Event).
fn event_xml(ev: &remap::MappedEvent) -> String {
    let steps = ev.script_xml();
    let shell = format!(
        "<codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><subitems>{steps}</subitems><creator>0</creator><creatorstate></creatorstate><enabled>{}</enabled></codeitem>",
        if ev.off { "False" } else { "True" }
    );
    format!("<event><deviceid>{}</deviceid><eventid>{}</eventid>{shell}</event>", ev.device, ev.event)
}
