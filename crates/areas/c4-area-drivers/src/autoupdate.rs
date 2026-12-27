//! Auto Update: the controller's own Driver Update agent, which looks for newer drivers by itself. Whether it does, for
//! which drivers, and to start it now. Every change is read back from the agent.
use crate::{library, project};
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{AreaError, AreaResult, Ctx, Value};
use serde_json::json;
use std::time::Duration;

pub const FILE: &str = "control4_agent_driverupdate.c4i";

async fn agent(ctx: &Ctx) -> AreaResult<i64> {
    ctx.items().await?.all().iter().find(|n| n.driver_file.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(FILE))).map(|n| n.id)
        .ok_or_else(|| AreaError::not_found("The Driver Update agent is not in this project. Add it on the Agents page."))
}
async fn send(ctx: &Ctx, id: i64, command: &str, params: &[(&str, &str)]) -> AreaResult<c4_ctx::c4_core::Response> {
    Ok(ctx.director().await?.device_request(id, command, params).await?.check()?)
}
fn yes(s: &str) -> bool { matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes") }
fn find<'a>(e: &'a Element, tag: &str) -> Option<&'a Element> { if e.name.eq_ignore_ascii_case(tag) { Some(e) } else { e.children.iter().find_map(|c| find(c, tag)) } }

/// The drivers and agents of the agent's own list. Without `include` a driver is updated.
pub fn list(root: &Element) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for (group, is_agent) in [("drivers", false), ("agents", true)] {
        for d in find(root, group).into_iter().flat_map(|g| g.children_named("driver")) {
            let t = |k: &str| d.child_text(k).unwrap_or("").trim().to_string();
            let file = t("filename");
            if file.is_empty() || out.iter().any(|o| o["file"] == json!(file)) { continue }
            out.push(json!({ "file": file, "name": t("name"), "manufacturer": t("manufacturer"), "model": t("model"), "version": t("version"), "agent": is_agent, "include": d.attr("include").map_or(true, yes) }));
        }
    }
    out
}
/// What a notice of the agent about its list says: the list, or why there is none. `None`: it is about something else.
fn told(notice: &Element) -> Option<Result<Vec<Value>, String>> {
    if notice.name == "get_setup_failed" { return Some(Err(notice.child_text("error").unwrap_or("").trim().to_string())) }
    (notice.name != "driver_updated" && (find(notice, "drivers").is_some() || find(notice, "agents").is_some())).then(|| Ok(list(notice)))
}
/// The agent first asks the online database, and tells its list in a notice of its own a moment later.
async fn setup(ctx: &Ctx, id: i64) -> AreaResult<Vec<Value>> {
    let mut rx = ctx.events();
    let now = list(&send(ctx, id, "GET_SETUP", &[]).await?.root);
    if !now.is_empty() { return Ok(now) }
    let end = tokio::time::Instant::now() + Duration::from_secs(40);
    loop {
        match tokio::time::timeout_at(end, rx.recv()).await {
            Ok(Ok(e)) if e.name == "OnDataToUI" && e.device_id() == Some(id) => {
                let data = e.root.children.iter().find(|p| p.attr("name") == Some("data"));
                let notice = data.and_then(|d| d.children.first().cloned().or_else(|| Element::parse(d.text.trim()).ok()));
                match notice.as_ref().and_then(told) {
                    Some(Ok(l)) => return Ok(l),
                    Some(Err(why)) => return Err(offline(&why)),
                    None => {}
                }
            }
            Ok(Ok(_)) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            _ => return Err(AreaError::new(504, "no_list", "The controller did not send its list of drivers. Try again.")),
        }
    }
}
/// The files and versions the devices of the project run now.
async fn versions(ctx: &Ctx) -> AreaResult<Vec<(String, String)>> {
    let p = project::in_project(ctx).await?;
    Ok(p["drivers"].as_array().into_iter().flatten().filter_map(|d| Some((d["file"].as_str()?.to_string(), d["controller_version"].as_str().filter(|v| !v.is_empty())?.to_string()))).collect())
}
/// What is different after it, with both versions.
fn moved(before: &[(String, String)], after: &[(String, String)]) -> Vec<Value> {
    after.iter().filter_map(|(f, v)| before.iter().find(|b| b.0 == *f && b.1 != *v).map(|b| json!({ "file": f, "from": b.1, "to": v }))).collect()
}
/// `auto_update_run`: Composer's button Execute. The agent looks for newer drivers now and updates the ones that are not left
/// out. It does so by itself: what it did is read from the versions of the devices before and after.
pub async fn run(ctx: &Ctx) -> AreaResult {
    let id = agent(ctx).await?;
    let before = versions(ctx).await?;
    // A way back for each driver it may change: Update Driver, Another version.
    let lib = library::get(ctx).await?;
    let missing: Vec<String> = before.iter().filter(|(f, v)| !library::find(&lib, f).is_some_and(|e| e.versions.iter().any(|x| x.version == *v))).map(|b| b.0.clone()).collect();
    if !missing.is_empty() {
        let saved = project::save_from_controller(ctx, missing).await?;
        if saved["left"].as_array().is_some_and(|l| !l.is_empty()) { return Err(AreaError::conflict("Not all drivers of the controller could be copied to this computer in time, and without a copy there is no way back. Choose \"Copy all to this computer\" on the Drivers page first.")) }
    }
    let mut rx = ctx.events();
    send(ctx, id, "EXECUTE_AUTO_UPDATE", &[("force", "false"), ("what_to_call", "execute_auto_update")]).await?;
    // It tells about every driver it updated, and why it could not begin. It does not tell the end: a quiet time after the
    // last word counts as that.
    let begin = tokio::time::Instant::now();
    let (mut end, mut heard) = (begin + Duration::from_secs(40), false);
    while let Ok(got) = tokio::time::timeout_at(end, rx.recv()).await {
        match got {
            Ok(e) if e.name == "OnDataToUI" && e.device_id() == Some(id) => {
                let data = e.root.children.iter().find(|p| p.attr("name") == Some("data"));
                let Some(n) = data.and_then(|d| d.children.first().cloned().or_else(|| Element::parse(d.text.trim()).ok())) else { continue };
                if n.name.ends_with("_failed") { return Err(offline(n.child_text("error").unwrap_or("").trim())) }
                heard |= n.name == "driver_updated";
                end = (tokio::time::Instant::now() + Duration::from_secs(12)).min(begin + Duration::from_secs(80));
            }
            Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
            Err(_) => break,
        }
    }
    project::forget(ctx);
    let changed = moved(&before, &versions(ctx).await?);
    Ok(json!({ "started": true, "heard": heard, "changed": changed }))
}
fn offline(why: &str) -> AreaError { AreaError::new(503, "offline", format!("The controller could not get its list of drivers from the online database{}. Check that the controller has internet.", if why.is_empty() { String::new() } else { format!(" ({why})") })) }
async fn on(ctx: &Ctx, id: i64) -> AreaResult<bool> {
    let r = send(ctx, id, "GET_STATE", &[]).await?;
    let s = find(&r.root, "auto_update_enabled").ok_or_else(|| AreaError::not_confirmed("The Driver Update agent did not say whether Auto Update is on."))?;
    Ok(yes(&s.text))
}

/// `auto_update`.
pub async fn read(ctx: &Ctx) -> AreaResult {
    let id = agent(ctx).await?;
    Ok(json!({ "agent_id": id, "enabled": on(ctx, id).await? }))
}
/// `auto_update_list`.
pub async fn drivers(ctx: &Ctx) -> AreaResult {
    let mut drivers = setup(ctx, agent(ctx).await?).await?;
    drivers.sort_by_key(|d| d["name"].as_str().unwrap_or("").to_lowercase());
    Ok(json!({ "drivers": drivers }))
}
/// `auto_update_set`.
pub async fn set(ctx: &Ctx, want: bool) -> AreaResult {
    let id = agent(ctx).await?;
    let was = on(ctx, id).await?;
    if was != want { send(ctx, id, "SET_STATE", &[("auto_update_enabled", if want { "true" } else { "false" })]).await?; }
    for _ in 0..6 {
        if on(ctx, id).await? == want { return Ok(json!({ "enabled": want, "was": was, "unchanged": was == want, "undo": if was == want { json!([]) } else { json!([{ "op": "auto_update_set", "args": { "enabled": was } }]) } })) }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    Err(AreaError::not_confirmed("The Driver Update agent did not take the change."))
}
/// `auto_update_choose`: the agent keeps one list of what it leaves alone, so the whole list goes each time.
pub async fn choose(ctx: &Ctx, files: &[String], include: bool) -> AreaResult {
    let id = agent(ctx).await?;
    let now = setup(ctx, id).await?;
    let known = |f: &String| now.iter().any(|d| d["file"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(f)));
    if let Some(f) = files.iter().find(|f| !known(f)) { return Err(AreaError::not_found(format!("{f} is not on the list of the Driver Update agent."))) }
    let picked = |d: &Value| files.iter().any(|f| d["file"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(f)));
    let left: Vec<String> = now.iter().filter(|d| if picked(d) { !include } else { d["include"] == false }).filter_map(|d| d["file"].as_str().map(str::to_string)).collect();
    let changed: Vec<&str> = now.iter().filter(|d| picked(d) && d["include"] != json!(include)).filter_map(|d| d["file"].as_str()).collect();
    if changed.is_empty() { return Ok(json!({ "changed": [], "excluded": left, "unchanged": true })) }
    send(ctx, id, "SET_EXCLUDE", &[("exclude", &left.join(","))]).await?;
    for _ in 0..3 {
        let after = setup(ctx, id).await?;
        if after.iter().filter(|d| d["include"] == false).filter_map(|d| d["file"].as_str()).collect::<Vec<_>>() == left { return Ok(json!({ "changed": changed, "excluded": left, "undo": [{ "op": "auto_update_choose", "args": { "files": changed, "include": !include } }] })) }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    Err(AreaError::not_confirmed("The Driver Update agent did not take the change."))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_lists_are_read_and_a_missing_mark_means_yes() {
        let x = "<c4soap><setup><drivers><driver include=\"False\"><filename>fan.c4z</filename><name>Fan</name><version>3</version></driver><driver><filename>b.c4i</filename></driver></drivers><agents><driver include=\"true\"><filename>a.c4z</filename></driver></agents></setup></c4soap>";
        let l = list(&Element::parse(x).unwrap());
        assert_eq!(l.iter().map(|d| (d["file"].as_str().unwrap(), d["include"] == true, d["agent"] == true)).collect::<Vec<_>>(), [("fan.c4z", false, false), ("b.c4i", true, false), ("a.c4z", true, true)]);
        // As a real controller without internet said it.
        let no = Element::parse("<get_setup_failed><error>Failed to download drivers list</error><errorcode>Nonauthoritative host not found</errorcode><urldb>drivers</urldb></get_setup_failed>").unwrap();
        assert_eq!(told(&no).unwrap().unwrap_err(), "Failed to download drivers list");
        assert!(told(&Element::parse("<driver_updated><driver_name>fan.c4z</driver_name></driver_updated>").unwrap()).is_none());
    }
    #[test]
    fn what_it_did_is_told_with_both_versions() {
        let l = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        assert_eq!(moved(&l(&[("a.c4z", "1"), ("b.c4z", "4")]), &l(&[("a.c4z", "3"), ("b.c4z", "4"), ("new.c4z", "1")])), [json!({ "file": "a.c4z", "from": "1", "to": "3" })]);
    }
}
