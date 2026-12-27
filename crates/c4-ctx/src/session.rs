//! The ops of the session itself, as an area like any other (key `session`): connect, known
//! systems, look only, the dealer account, what an AI may do, what changed, and the whole project
//! as a file.

use crate::access::AiAccess;
use crate::systems::write_private;
use crate::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Route, Value};
use c4_core::{Element, Identity};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Area key.
pub const KEY: &str = "session";

/// What it offers.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("status", "Which system is connected, how, since when, and whether it is look only"),
    OpInfo::read("systems", "The systems this computer has been connected to, the last one first"),
    OpInfo::write("connect", "Connect to a system on the network, closing the current session. look_only: true marks it look only before the first byte is sent, so nothing on it can be changed; from an AI it holds for this connection only and is not kept")
        .args("{ host: string, port?: number, cert?: string, key?: string, look_only?: boolean }")
        .example(r#"{ "host": "192.0.2.10", "look_only": true }"#)
        .local(),
    OpInfo::write("connect_remote", "Connect to a remote system of the signed-in account by its controller id")
        .args("{ id: string }")
        .local(),
    OpInfo::write("reconnect", "Connect to the same system again").local(),
    OpInfo::write("disconnect", "Close the session and stay disconnected").local(),
    OpInfo::write("forget_system", "Take a system off the list of known systems. Nothing on the controller changes")
        .args("{ uuid?: string, host: string }")
        .person()
        .local(),
    OpInfo::write("look_only", "Mark the connected system look only: nothing on it can be changed from this program").local(),
    OpInfo::write("allow_changes", "Lift the look-only mark of the connected system").person().local(),
    OpInfo::read("account", "Whether a Control4 dealer account is signed in, and which"),
    OpInfo::write("account_login", "Sign in with a Control4 dealer account (or switch to another one)")
        .args("{ email: string, password: string, keep?: boolean (on unless false: stay signed in on this computer) }")
        .person()
        .local(),
    OpInfo::write("account_logout", "Sign out of the dealer account").person().local(),
    OpInfo::read("account_systems", "The controllers of the signed-in account that can be opened remotely"),
    OpInfo::read("ai", "What an AI may do (off, look, change), and which AI is or was connected and what it did last"),
    OpInfo::write("ai_access", "Choose what an AI may do: off, look, change")
        .args("{ access: \"off\" | \"look\" | \"change\" }")
        .person()
        .local(),
    OpInfo::read("changes", "What changed since a marker, so nothing has to be read twice")
        .args("{ since?: string, values?: boolean, limit?: number }"),
    OpInfo::write("refresh_navigators", "Tell every touch screen, app and remote of the house to read the project again, as File > Refresh Navigators in Composer"),
    OpInfo::read("undo_list", "What can be undone and done again, newest first"),
    OpInfo::read("project_export", "Save the whole project as one XML file on this computer (tree, programming, connections, settings; driver files are not in it)")
        .args("{ file?: string }"),
    OpInfo::write("project_restore", "Put an exported project file back on the controller. The project that is there now is saved to a file first")
        .args("{ file: string, confirm: true }")
        .destroys("The whole project that is on the controller now: every room, device, connection, scene and script"),
];

/// Run one.
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let a = Args::new(args);
    match op {
        "status" => Ok(ctx.status()),
        "systems" => {
            let list = ctx.systems().list()?;
            Ok(json!({ "systems": list }))
        }
        "connect" => connect(ctx, &a).await,
        "connect_remote" => ctx.connect_remote(a.str("id")?, None).await,
        "reconnect" => ctx.reconnect().await,
        "disconnect" => Ok(ctx.disconnect().await),
        "forget_system" => {
            let gone = ctx.systems().forget(a.opt_str("uuid")?.unwrap_or(""), a.str("host")?)?;
            Ok(json!({ "forgotten": gone }))
        }
        "look_only" if a.bool_or("for_now", false)? => ctx.look_only_now().map(|()| json!({ "read_only": ctx.is_read_only(), "look_only_now": true })),
        "look_only" => mark(ctx, true),
        "allow_changes" => mark(ctx, false),
        "account" => ctx.account().status().await,
        "account_login" => ctx.account().login(a.str("email")?, a.str("password")?, a.bool_or("keep", true)?).await,
        "account_logout" => {
            // A session through the account ends with it.
            if ctx.status()["route"] == json!(Route::Remote) {
                ctx.disconnect().await;
            }
            ctx.account().logout().await
        }
        "account_systems" => Ok(json!({ "systems": ctx.account().systems().await? })),
        "ai" => Ok(json!({ "access": ctx.ai_access(), "clients": ctx.ai_clients() })),
        "ai_access" => {
            let v = a.str("access")?;
            let access = AiAccess::parse(v)
                .ok_or_else(|| AreaError::bad_request(format!("'{v}' is not a choice. Use off, look or change.")))?;
            ctx.choose_ai_access(access)?;
            Ok(json!({ "access": ctx.ai_access() }))
        }
        "changes" => {
            let limit = a.i64_or("limit", 200)?.clamp(1, 5000) as usize;
            Ok(ctx
                .changes()
                .since(a.opt_str("since")?, a.bool_or("values", false)?, limit))
        }
        "undo_list" => {
            let (done, undone) = ctx.undo().titles(100);
            Ok(json!({ "undo": done, "redo": undone, "busy": ctx.undo().busy() }))
        }
        "refresh_navigators" => refresh_navigators(ctx).await,
        "project_export" => export(ctx, &a).await,
        "project_restore" => restore(ctx, &a).await,
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

async fn connect(ctx: &Ctx, a: &Args) -> AreaResult {
    let port = match a.opt_i64("port")? {
        None => None,
        Some(p) => Some(
            u16::try_from(p)
                .ok()
                .filter(|p| *p > 0)
                .ok_or_else(|| AreaError::bad_request("The port must be between 1 and 65535."))?,
        ),
    };
    match (a.opt_str("cert")?, a.opt_str("key")?) {
        (Some(c), Some(k)) => ctx.set_identity(Identity::new(c, k))?,
        (None, None) => {}
        _ => {
            return Err(AreaError::bad_request(
                "The certificate and the key go together: give both or neither.",
            ))
        }
    }
    let host = a.str("host")?;
    // Before the connection is made: there is no moment in which something could be changed. Take the tag back on a
    // failed connect only if this call set it, never a mark a person already placed.
    let we_marked = a.bool_or("look_only", false)?
        && ctx.systems().look_first(host.trim(), port.unwrap_or(c4_core::DIRECTOR_PORT), a.bool_or("for_now", false)?)?;
    match ctx.connect(host, port, None).await {
        Ok(v) => Ok(v),
        Err(e) => {
            let _ = ctx.systems().look_undo(host.trim(), we_marked);
            Err(e)
        }
    }
}

fn mark(ctx: &Ctx, on: bool) -> AreaResult {
    ctx.set_read_only(on)?;
    let now = ctx.is_read_only();
    if now != on {
        return Err(AreaError::not_confirmed("The mark did not change."));
    }
    Ok(json!({ "read_only": now }))
}

/// The number the controller raises whenever the navigators are told to read the project again.
fn project_version(xml: &str) -> Option<i64> {
    xml.split_once("<project_version>")?.1.split('<').next()?.trim().parse().ok()
}

/// `PIP`, as Composer sends it. There is no reply: that the controller took it is seen from the project's version.
async fn refresh_navigators(ctx: &Ctx) -> AreaResult {
    let d = ctx.director().await?;
    let before = project_version(&d.get_item(1).await?.raw);
    d.refresh_navigators()?;
    if ctx.is_practice() {
        return Ok(json!({ "refreshed": true }));
    }
    for wait in [100, 200, 400, 800, 1500, 3000] {
        tokio::time::sleep(Duration::from_millis(wait)).await;
        let now = project_version(&d.get_item(1).await?.raw);
        if now.is_some() && now != before {
            return Ok(json!({ "refreshed": true, "project_version": now }));
        }
    }
    Err(AreaError::not_confirmed(
        "The controller did not say that it told the touch screens. Try it again in a minute.",
    ))
}

fn exports_dir(ctx: &Ctx) -> AreaResult<PathBuf> {
    ctx.data_dir("exports")
}

/// A plain name made from the project's, and the time.
fn file_name(ctx: &Ctx, prefix: &str) -> String {
    let name: String = ctx.status()["director"]["name"]
        .as_str()
        .unwrap_or("project")
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .take(40)
        .collect();
    format!(
        "{prefix}{}-{}.xml",
        name.trim_matches('-'),
        chrono::Local::now().format("%Y-%m-%d-%H%M%S")
    )
}

/// `project_export`: read only on the controller (`Upload`).
async fn export(ctx: &Ctx, a: &Args) -> AreaResult {
    let xml = ctx.director().await?.export_project(None).await?;
    let project =
        Element::parse(&xml).map_err(|e| AreaError::internal(format!("The project that came is damaged: {e}")))?;
    let path = match a.opt_str("file")? {
        Some(f) => {
            let p = PathBuf::from(f);
            if !p.is_absolute() {
                return Err(AreaError::bad_request("Give the whole path of the file."));
            }
            if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("xml")) {
                return Err(AreaError::bad_request("The name of the file must end in .xml."));
            }
            if p.exists() {
                return Err(AreaError::conflict(
                    "There is a file with that name already. Choose another one.",
                ));
            }
            p
        }
        None => exports_dir(ctx)?.join(file_name(ctx, "")),
    };
    write_private(&path, xml.as_bytes())?;
    Ok(json!({
        "file": path.to_string_lossy(),
        "bytes": xml.len(),
        "items": items_of(&project).len(),
        "note": "Driver files are not in it. The full backup has them.",
    }))
}

/// Every project item of an export or an item reply: id and `(name, type)`.
fn items_of(root: &Element) -> BTreeMap<i64, (String, String)> {
    root.iter("item")
        .filter_map(|e| {
            Some((
                e.child_text("id")?.trim().parse().ok()?,
                (
                    e.child_text("name").unwrap_or("").to_string(),
                    e.child_text("type").unwrap_or("").trim().to_string(),
                ),
            ))
        })
        .collect()
}

fn read_project(path: &Path) -> AreaResult<(String, BTreeMap<i64, (String, String)>)> {
    let xml =
        std::fs::read_to_string(path).map_err(|e| AreaError::bad_request(format!("The file cannot be read: {e}")))?;
    let xml = xml.trim_start_matches('\u{feff}').trim().to_string();
    if !xml.starts_with("<currentstate") {
        return Err(AreaError::bad_request("That file is not an exported project."));
    }
    let root = Element::parse(&xml).map_err(|e| AreaError::bad_request(format!("The project file is damaged: {e}")))?;
    let items = items_of(&root);
    if items.is_empty() {
        return Err(AreaError::bad_request("There is nothing in that project file."));
    }
    Ok((xml, items))
}

/// `project_restore` (`Download`): proven by the Python engine on the sealed 4.3.0 controller;
/// **untested live** from this program.
async fn restore(ctx: &Ctx, a: &Args) -> AreaResult {
    let (xml, wanted) = read_project(Path::new(a.str("file")?))?;
    if !ctx.is_practice() && !a.bool_or("confirm", false)? {
        return Err(AreaError::new(
            409,
            "needs_confirmation",
            "Nothing was changed. This replaces the whole project on the controller. Send confirm: true to do it.",
        ));
    }
    let d = ctx.director().await?;
    // What is there now goes into a file before anything is sent.
    let before = d.export_project(None).await?;
    let before_items = items_of(
        &Element::parse(&before)
            .map_err(|e| AreaError::internal(format!("The project that is there now came damaged: {e}")))?,
    );
    let kept = exports_dir(ctx)?.join(file_name(ctx, "before-restore-"));
    if !ctx.is_practice() {
        write_private(&kept, before.as_bytes())?;
    }
    let sent = d.restore_project(&xml, true).await;
    ctx.invalidate("");
    let saved = format!("The project that was there is in {}.", kept.display());
    if let Err(e) = sent {
        let mut e = AreaError::from(e);
        if !ctx.is_practice() {
            e.message = format!(
                "{}. The project may be partly replaced: look at it before you go on. {saved}",
                e.message.trim_end_matches('.')
            );
        }
        return Err(e);
    }
    // The controller loads it; give it time, then compare item by item.
    let mut differ = Vec::new();
    for wait in [0, 1, 2, 4, 8, 15] {
        tokio::time::sleep(Duration::from_secs(wait)).await;
        let Ok(d) = ctx.director().await else { continue };
        let Ok(now) = d.export_project(None).await else {
            continue;
        };
        let Ok(now) = Element::parse(&now) else { continue };
        let now = items_of(&now);
        differ = wanted
            .iter()
            .filter(|(id, w)| now.get(id) != Some(w))
            .map(|(id, w)| format!("{id} {}", w.0))
            .chain(
                now.iter()
                    .filter(|(id, _)| !wanted.contains_key(id))
                    .map(|(id, n)| format!("{id} {} (was there before)", n.0)),
            )
            .collect();
        if differ.is_empty() {
            return Ok(json!({
                "restored": true, "items": wanted.len(), "items_before": before_items.len(),
                "before": kept.to_string_lossy(),
                "note": "Every item reads back as in the file. Save the project to keep it.",
            }));
        }
    }
    let n = differ.len();
    differ.truncate(20);
    Err(AreaError::not_confirmed(format!(
        "The controller took the project, but it does not read back the same{}. {saved}",
        if n > 0 {
            format!(" ({n} items differ)")
        } else {
            String::new()
        }
    ))
    .with_detail(json!({ "differ": differ, "before": kept.to_string_lossy() })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_not_a_project_is_refused() {
        let dir = std::env::temp_dir().join(format!("c4sess-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let try_it = |text: &str| {
            let p = dir.join("p.xml");
            std::fs::write(&p, text).unwrap();
            read_project(&p)
        };
        assert!(try_it("<other/>").is_err());
        assert!(try_it("<currentstate><systemitems>").is_err());
        assert!(try_it("<currentstate/>").is_err());
        let (_, items) = try_it("<currentstate><systemitems><item><id>1</id><name>Home</name><type>1</type></item></systemitems></currentstate>").unwrap();
        assert_eq!(items[&1], ("Home".to_string(), "1".to_string()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_version_of_the_project_is_read() {
        assert_eq!(project_version("<item><itemdata><project_version>7</project_version></itemdata></item>"), Some(7));
        assert_eq!(project_version("<item><itemdata/></item>"), None);
        assert!(!OPS.iter().find(|o| o.name == "refresh_navigators").unwrap().is_local(), "a look only system refuses it");
    }

    #[test]
    fn only_a_person_can_give_an_ai_more() {
        for op in ["ai_access", "allow_changes", "account_login", "account_logout"] {
            assert!(OPS.iter().find(|o| o.name == op).unwrap().person, "{op}");
        }
    }
}
