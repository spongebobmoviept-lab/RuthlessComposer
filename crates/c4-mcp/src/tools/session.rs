//! The session with the Director: status, connect, identity of the controller.

use super::{director, read_reply, tool, wants_xml};
use crate::schema::{bool_, int, str_};
use crate::{Out, Server, Tool, ToolResult};
use c4_ctx::c4_core::{decode, sysman_query, Identity, DIRECTOR_PORT, SYSMAN_PORT};
use c4_ctx::{json, AiAccess, AreaError, Args};
use std::time::Duration;

pub(super) fn tools() -> Vec<Tool> {
    vec![
        tool!(
            "c4_status",
            "session",
            Local,
            "Session status",
            "Whether a controller is connected, which one (name, software version), since when, and how this server is set up (read-only, write confirmation). Never touches the controller.",
            [],
            c4_status
        ),
        tool!(
            "connect",
            "session",
            Local,
            "Connect to a system",
            "Open the session to a controller (closing the current one). host = its address on the local network. cert / key = paths of the unlocked Composer client certificate and key (PEM); leave them out to use the ones this server was started with (C4_CERT, C4_KEY). Without this tool the server connects by itself to C4_HOST on the first call that needs it.",
            [
                str_("host", "Address or host name of the controller").req(),
                str_("cert", "Path of the client certificate (PEM). Default: C4_CERT"),
                str_("key", "Path of the client key (PEM). Default: C4_KEY"),
                int("port", "Director port").default(DIRECTOR_PORT),
                bool_("look_only", "Connect read only: look only from before the connection, so nothing on it can be changed until a system is opened again. It holds for this connection and is not kept for the system; what a person marked look only stays so."),
            ],
            connect
        ),
        tool!(
            "disconnect",
            "session",
            Local,
            "Disconnect",
            "Close the session with the controller and stay disconnected until connect is called. Nothing on the controller changes.",
            [],
            disconnect
        ),
        tool!(
            "director_info",
            "session",
            Read,
            "Controller identity",
            "The controller's name, uuid and devId, plus the software versions it reports.",
            [super::format_param()],
            director_info
        ),
        tool!(
            "ping",
            "session",
            Read,
            "Ping the Director",
            "Check the Director connection is alive. Answers 'Ping' and how long it took.",
            [],
            ping
        ),
        tool!(
            "sysman",
            "session",
            Read,
            "System Manager line command",
            "Controller maintenance line command over a second connection: status | version | locales | date | time | timezone. Only these six are sent.",
            [
                str_("command", "The line command")
                    .default("status")
                    .one_of(&["status", "version", "locales", "date", "time", "timezone"]),
                int("port", "Only to ask on another port than the System Manager's own (5810, or 5800 where that is closed)"),
            ],
            sysman
        )
        .untested(),
    ]
}

async fn c4_status(s: &Server, _a: &Args) -> ToolResult {
    let o = s.options();
    Ok(Out::Json(json!({
        "session": s.ctx().status(),
        "server": {
            "name": crate::SERVER_NAME,
            "version": env!("CARGO_PKG_VERSION"),
            "read_only": o.read_only,
            "writes_need_confirm_write": o.confirm_writes,
            "you_may": match s.access() {
                AiAccess::Off => "nothing: AI access is switched off",
                AiAccess::Look => "look only",
                AiAccess::Change => "look and change",
            },
            "inside_the_program": s.is_joined(),
            "tools": s.offered_tools().count(),
            "areas": s.program().sets().iter().map(|a| a.key).collect::<Vec<_>>(),
        },
    })))
}

async fn connect(s: &Server, a: &Args) -> ToolResult {
    s.may_switch_system()?;
    let host = super::name_arg(a, "host")?;
    let port = a.opt_i64("port")?;
    let port = match port {
        None => None,
        Some(p) if (1..=65535).contains(&p) => Some(p as u16),
        Some(p) => return Err(AreaError::bad_request(format!("argument 'port' must be 1..65535, not {p}"))),
    };
    for unsupported in ["ca", "key_pass"] {
        if a.has(unsupported) {
            return Err(AreaError::unsupported(format!(
                "'{unsupported}' is not supported by this server yet. Use an unlocked key and leave '{unsupported}' out."
            )));
        }
    }
    let identity = match (a.opt_str("cert")?, a.opt_str("key")?) {
        (Some(c), Some(k)) => {
            for (what, p) in [("cert", c), ("key", k)] {
                if !std::path::Path::new(p).is_file() {
                    return Err(AreaError::bad_request(format!("argument '{what}': there is no file at that path")));
                }
            }
            Some(Identity::new(c, k))
        }
        (None, None) => None,
        _ => return Err(AreaError::bad_request("Give both 'cert' and 'key', or neither.")),
    };
    // Look only must take effect before the connection, so nothing can be changed from its first
    // moment. mark_before tags the address; seen() hands the mark to the controller that answers,
    // binding it to that id. If nothing answers, the connect fails and the address tag must be taken
    // back, or it would wrongly mark the next controller at the same address (remote houses share a
    // local port) look only.
    // Take the tag back on a failed connect only if THIS call set it, never a mark a person already placed.
    let we_marked = a.bool_or("look_only", false)? && s.ctx().systems().look_first(host, port.unwrap_or(DIRECTOR_PORT), true)?;
    let status = match s.ctx().connect(host, port, identity).await {
        Ok(status) => status,
        Err(e) => {
            let _ = s.ctx().systems().look_undo(host, we_marked);
            return Err(e);
        }
    };
    let read_only = s.ctx().is_read_only();
    Ok(Out::Json(json!({ "connected": true, "read_only": read_only, "session": status })))
}

async fn disconnect(s: &Server, _a: &Args) -> ToolResult {
    s.may_switch_system()?;
    Ok(Out::Json(json!({ "session": s.ctx().disconnect().await })))
}

async fn director_info(s: &Server, a: &Args) -> ToolResult {
    let xml = wants_xml(a)?;
    let d = director(s).await?;
    let info = d.director_info().await?;
    if xml {
        return read_reply(info, true);
    }
    let info = info.check()?;
    let versions = d.version_info().await?.check()?;
    Ok(Out::Json(json!({
        "director": decode::director_info(&info.root),
        "versions": decode::versions(&versions.root),
        "host": d.host(),
        "port": d.port(),
        "tls": d.tls_info(),
    })))
}

async fn ping(s: &Server, _a: &Args) -> ToolResult {
    let d = director(s).await?;
    let t = std::time::Instant::now();
    let r = d.ping().await?.check()?;
    Ok(Out::Json(json!({ "reply": r.name, "ms": t.elapsed().as_millis() as u64 })))
}

async fn sysman(s: &Server, a: &Args) -> ToolResult {
    let command = a.str_or("command", "status")?.trim().to_ascii_lowercase();
    if !["status", "version", "locales", "date", "time", "timezone"].contains(&command.as_str()) {
        return Err(AreaError::bad_request(
            "argument 'command' must be one of: status, version, locales, date, time, timezone",
        ));
    }
    let given = a.opt_i64("port")?;
    // The way of the page System Diagnostics, which was tried on real controllers: both ports, one after the other.
    if given.is_none() && s.program().find("tools", "sysman").is_ok() {
        let v = s.program().run("tools", "sysman", json!({ "command": command }), s.op_run()).await?;
        return if v["answered"] == true { Ok(Out::Text(v["text"].as_str().unwrap_or("").to_string())) } else { Err(AreaError::new(504, "no_answer", v["note"].as_str().unwrap_or("The System Manager did not answer."))) };
    }
    let port = given.unwrap_or(SYSMAN_PORT as i64);
    if !(1..=65535).contains(&port) {
        return Err(AreaError::bad_request("argument 'port' must be 1..65535"));
    }
    let target = s
        .ctx()
        .target()
        .ok_or_else(|| AreaError::not_connected("No controller is set. Call connect first, or start the server with C4_HOST."))?;
    let bytes = sysman_query(&target.host, port as u16, &target.identity, &command, Duration::from_secs(10)).await?;
    Ok(Out::Text(String::from_utf8_lossy(&bytes).to_string()))
}
