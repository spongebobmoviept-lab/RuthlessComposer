//! The tool table. Every tool of `engine/mcp_server.py` is here under the same name, with
//! the same arguments (more are optional extras), plus the tools of the native program.
//!
//! Groups: `session`, `items`, `variables`, `programming`, `connections`, `devices`,
//! `project`, `agents`, `offline`, `drivers`, `native`.

mod agents;
pub(crate) mod back;
mod items;
mod local;
mod native;
mod programming;
mod project;
mod read;
mod session;
mod variables;

use crate::schema::{self, P};
use crate::{Handler, Out, Server, Tool, ToolResult};
use c4_ctx::c4_core::{Director, Response};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};

/// Build one [`Tool`]. `tool!(name, group, class, title, description, [params], handler)`.
macro_rules! tool {
    ($name:literal, $group:literal, $class:ident, $title:literal, $desc:expr, [$($p:expr),* $(,)?], $f:path) => {
        $crate::Tool {
            name: $name,
            title: $title,
            group: $group,
            class: $crate::Class::$class,
            destructive: false,
            idempotent: matches!($crate::Class::$class, $crate::Class::Read | $crate::Class::Local),
            untested_live: false,
            description: $desc,
            params: vec![$($p),*],
            handler: $crate::tools::as_handler(|s, a| Box::pin($f(s, a))),
            preview: None,
        }
    };
}
pub(crate) use tool;

/// A function as a [`Handler`](crate::Handler).
macro_rules! handler {
    ($f:path) => {
        $crate::tools::as_handler(|s, a| Box::pin($f(s, a)))
    };
}
pub(crate) use handler;

/// Pins the closure of [`tool!`] to the handler type.
pub(crate) fn as_handler(h: Handler) -> Handler {
    h
}

impl Tool {
    /// It removes or overwrites something, or makes real hardware act.
    pub(crate) fn destructive(mut self) -> Tool {
        self.destructive = true;
        self
    }

    /// Calling it twice with the same arguments ends in the same state.
    pub(crate) fn idempotent(mut self) -> Tool {
        self.idempotent = true;
        self
    }

    /// It has never been run to a confirmed result on a controller.
    pub(crate) fn untested(mut self) -> Tool {
        self.untested_live = true;
        self
    }

    /// Says what a call would do, for the answer to a call without `confirm_write`.
    pub(crate) fn preview(mut self, h: Handler) -> Tool {
        self.preview = Some(h);
        self
    }
}

/// Every tool, in the order clients list them.
pub fn all() -> Vec<Tool> {
    let mut t = Vec::new();
    t.extend(session::tools());
    t.extend(items::tools());
    t.extend(variables::tools());
    t.extend(programming::tools());
    t.extend(read::tools());
    t.extend(project::tools());
    t.extend(agents::tools());
    t.extend(local::tools());
    t.extend(native::tools());
    t
}

/// The tools a client sees in its list from the start. The others are found with `c4_areas`, are
/// called by name all the same, and are listed too with `--all-tools`.
pub const EVERYDAY: &[&str] = &[
    "c4_status",
    "c4_areas",
    "c4_call",
    "c4_batch",
    "c4_changes",
    "c4_undo",
    "log_read",
    "log_follow",
    "log_errors",
    "log_mark",
    "connect",
    "list_items",
    "get_item",
    "list_variables",
    "device_state",
    "driver_info",
    "get_programming",
    "send_device_command",
    "save_project",
    "full_backup",
];

/// The names of the tools `engine/mcp_server.py` has. Each must exist here (see the tests).
pub const PYTHON_TOOLS: &[&str] = &[
    "connect",
    "director_info",
    "list_items",
    "get_item",
    "get_item_by_name",
    "get_items_by_ids",
    "item_ids",
    "get_variables",
    "get_code_items",
    "send_device_command",
    "sysman",
    "list_variables",
    "event_code_items",
    "all_bindings",
    "device_bindings",
    "bindings_by_type",
    "find_network_binding",
    "device_state",
    "driver_info",
    "devices_by_driver",
    "devices_by_interface",
    "memory_usage",
    "ping",
    "discovered_devices",
    "network_connections",
    "device_network",
    "connections_by_class",
    "identify_device",
    "project_info",
    "list_timers",
    "room_items",
    "get_programming",
    "get_agents",
    "add_variable",
    "modify_variable",
    "rename_variable",
    "remove_variable",
    "add_code_item_command",
    "add_code_item_scene",
    "add_code_item_setvar",
    "add_code_item_if",
    "update_code_item",
    "move_code_item",
    "set_code_item_creator",
    "enable_code_item",
    "remove_code_item",
    "add_binding",
    "remove_binding",
    "add_room",
    "add_device",
    "add_site",
    "add_building",
    "add_floor",
    "edit_item_name",
    "edit_item_data",
    "remove_item",
    "move_item",
    "save_project",
    "execute_event",
    "set_project_setting",
    "get_schedules",
    "get_schedule",
    "add_schedule",
    "modify_schedule",
    "delete_schedule",
    "list_scenes",
    "get_scene",
    "edit_scene",
    "decode_c4p",
    "discover_devices",
    "find_driver",
    "add_device_smart",
    "full_backup",
    "driver_new",
    "driver_check",
    "driver_release",
];

// ---------------------------------------------------------------------------------------
// shared pieces

/// The `format` argument of a read: JSON (default) or the Director's XML as sent.
pub(crate) fn format_param() -> P {
    schema::str_(
        "format",
        "json (default): the reply as compact JSON. xml: the Director's reply exactly as sent.",
    )
    .default("json")
    .one_of(&["json", "xml"])
}

pub(crate) fn wants_xml(a: &Args) -> AreaResult<bool> {
    match a.str_or("format", "json")?.trim().to_ascii_lowercase().as_str() {
        "json" | "" => Ok(false),
        "xml" | "raw" => Ok(true),
        other => Err(AreaError::bad_request(format!(
            "argument 'format' must be json or xml, not '{other}'"
        ))),
    }
}

/// The shared session.
pub(crate) async fn director(s: &Server) -> AreaResult<Director> {
    s.ctx().director().await
}

const EMPTY_NOTE: &str = "The Director sent an empty reply: nothing matches, or it did not understand the request.";

/// The body of a reply as JSON: the elements under the root (root attributes left out), a
/// scalar as a string, and an empty reply as `{ empty: true }`.
pub(crate) fn body_json(r: &Response) -> Value {
    if r.root.children.is_empty() {
        let t = r.text();
        if t.is_empty() {
            return json!({ "empty": true, "note": EMPTY_NOTE });
        }
        return json!(t);
    }
    let mut root = r.root.clone();
    root.attrs.clear();
    root.to_json()
}

/// Finish a read: a fault is an error, then XML or JSON as asked. Read `xml` with
/// [`wants_xml`] before anything is sent, so a bad `format` costs no Director call.
pub(crate) fn read_reply(r: Response, xml: bool) -> ToolResult {
    let r = r.check()?;
    if xml {
        Ok(Out::Text(r.raw))
    } else {
        Ok(Out::Json(body_json(&r)))
    }
}

/// The scalar text of a reply (`GetTimezone` and friends), a fault as an error.
pub(crate) fn scalar(r: Response) -> AreaResult<String> {
    Ok(r.check()?.text().to_string())
}

/// What a read-back showed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Proof {
    /// `Some(true)`: seen. `Some(false)`: the Director did not do it. `None`: cannot be
    /// read back.
    pub verified: Option<bool>,
    /// Plain words: what was compared.
    pub how: String,
}

impl Proof {
    pub(crate) fn yes(how: impl Into<String>) -> Proof {
        Proof {
            verified: Some(true),
            how: how.into(),
        }
    }

    pub(crate) fn no(how: impl Into<String>) -> Proof {
        Proof {
            verified: Some(false),
            how: how.into(),
        }
    }

    pub(crate) fn unknown(how: impl Into<String>) -> Proof {
        Proof {
            verified: None,
            how: how.into(),
        }
    }

    /// From a before / after / wanted comparison: after is what was wanted: proven. After
    /// is still the old value: not done. Anything else: the Director stored it its own
    /// way; say what it is now.
    pub(crate) fn compare(what: &str, before: &str, after: &str, wanted: &str) -> Proof {
        if after == wanted {
            Proof::yes(format!("{what} reads back as '{after}'."))
        } else if after == before {
            Proof::no(format!(
                "The Director accepted the call, but {what} still reads '{after}', not '{wanted}'."
            ))
        } else {
            Proof::unknown(format!(
                "{what} changed and now reads '{after}' (asked for '{wanted}'). The Director may store it in its own form."
            ))
        }
    }
}

/// How long edits stay only in memory.
/// Cache key of the decoded full item list (agents' state, event descriptions).
pub(crate) const FULL_VIEW_KEY: &str = "mcp:full";

/// Forget what was read of the item tree: call after every write that changes it.
pub(crate) fn items_changed(s: &Server) {
    s.ctx().invalidate_items();
    s.ctx().invalidate("mcp:");
}

pub(crate) const SAVE_NOTE: &str = "The edit is in the controller's memory. Call save_project to keep it.";

/// Finish a write. A read-back that shows the change did not happen is an error
/// (`not_confirmed`), whatever the Director's reply said.
pub(crate) fn write_reply(r: &Response, new_id: Option<i64>, proof: Proof, extra: Value) -> ToolResult {
    if proof.verified == Some(false) {
        return Err(AreaError::not_confirmed(proof.how).with_detail(json!({ "director_reply": r.raw })));
    }
    let mut out = json!({
        "ok": true,
        "verified": proof.verified,
        "check": proof.how,
        "director_reply": r.body_raw(),
    });
    if let Some(id) = new_id {
        out["new_id"] = json!(id);
    }
    if let Value::Object(extra) = extra {
        for (k, v) in extra {
            out[k] = v;
        }
    }
    if out.get("note").is_none() {
        out["note"] = json!(SAVE_NOTE);
    }
    Ok(Out::Json(out))
}

/// One element in a form that ignores white space between elements and attribute order,
/// to compare what was sent with what reads back.
pub(crate) fn canon(e: &c4_ctx::c4_core::Element) -> String {
    let mut attrs: Vec<String> = e.attrs.iter().map(|(k, v)| format!("{k}={v:?}")).collect();
    attrs.sort();
    let kids: Vec<String> = e.children.iter().map(canon).collect();
    format!("<{} {}>{}|{}</>", e.name, attrs.join(" "), e.text.trim(), kids.join(""))
}

/// A name argument that may not be empty.
pub(crate) fn name_arg<'a>(a: &'a Args, key: &str) -> AreaResult<&'a str> {
    let v = a.str(key)?;
    if v.trim().is_empty() {
        return Err(AreaError::bad_request(format!("argument '{key}' may not be empty")));
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Class, Options};
    use c4_ctx::{Ctx, CtxConfig};
    use std::collections::HashSet;

    fn can_change() -> Options {
        Options {
            access: Some(c4_ctx::AiAccess::Change),
            ..Options::default()
        }
    }

    fn server(opts: Options) -> std::sync::Arc<Server> {
        // No Director is configured: nothing in these tests can reach a controller.
        Server::new(Ctx::new(CtxConfig::default()), opts)
    }

    #[test]
    fn every_python_tool_exists_and_names_are_unique() {
        let tools = all();
        let names: HashSet<&str> = tools.iter().map(|t| t.name).collect();
        assert_eq!(names.len(), tools.len(), "a tool name is used twice");
        let missing: Vec<&&str> = PYTHON_TOOLS.iter().filter(|n| !names.contains(**n)).collect();
        assert!(missing.is_empty(), "tools of the Python server that are missing here: {missing:?}");
        assert_eq!(PYTHON_TOOLS.len(), 76);
    }

    #[test]
    fn schemas_and_descriptions_are_well_formed() {
        for t in all() {
            assert!(
                t.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "{}",
                t.name
            );
            assert!(t.description.len() >= 20, "{} needs a real description", t.name);
            assert!(!t.title.is_empty());
            let s = t.input_schema(true);
            assert_eq!(s["type"], "object", "{}", t.name);
            let mut seen = HashSet::new();
            for p in &t.params {
                assert!(seen.insert(p.name), "{}: parameter {} twice", t.name, p.name);
                assert!(!p.desc.is_empty(), "{}: parameter {} has no description", t.name, p.name);
                // c4_call carries its own: whether it is needed depends on the op.
                if !["c4_call", "c4_batch"].contains(&t.name) {
                    assert!(!["confirm_write", "dry_run"].contains(&p.name), "{}: {} is added by the server", t.name, p.name);
                }
            }
            if t.class == Class::Write {
                assert!(s["properties"]["confirm_write"].is_object(), "{}", t.name);
                assert!(t.full_description(true).starts_with("CHANGES THE LIVE PROJECT."), "{}", t.name);
                assert!(t.input_schema(false)["properties"]["confirm_write"].is_null());
            }
            if t.class == Class::Control {
                assert!(t.full_description(true).starts_with("CONTROLS A REAL DEVICE."), "{}", t.name);
            }
        }
    }

    #[test]
    fn never_run_on_the_lab_tools_are_marked() {
        let tools = all();
        let get = |n: &str| tools.iter().find(|t| t.name == n).unwrap();
        // Each tool that writes says what c4_undo can do about it, and nothing else does.
        for t in all() {
            assert_eq!(back::way(t.name).is_some(), t.class == Class::Write, "{}: say in tools/back.rs what Undo can do about it", t.name);
        }
        for n in ["add_binding", "remove_binding", "identify_device", "save_project", "sysman", "edit_scene"] {
            assert!(get(n).untested_live, "{n} must say it is untested live");
        }
        for n in ["remove_item", "remove_variable", "remove_code_item", "delete_schedule", "remove_binding", "execute_event"] {
            assert!(get(n).destructive, "{n} must be marked destructive");
        }
    }

    #[tokio::test]
    async fn writes_need_confirmation_and_read_only_refuses_them() {
        let s = server(can_change());
        let e = s.call_tool("remove_item", json!({ "id_item": 5 })).await.unwrap_err();
        assert_eq!(e.code, "needs_confirmation");
        assert!(e.message.contains("Nothing was changed"));
        // With the confirmation it goes on, and stops at the missing controller.
        let e = s
            .call_tool("remove_item", json!({ "id_item": 5, "confirm_write": true }))
            .await
            .unwrap_err();
        assert_eq!(e.code, "not_connected");

        let ro = server(Options {
            read_only: true,
            ..can_change()
        });
        let e = ro
            .call_tool("add_variable", json!({ "name": "x", "confirm_write": true }))
            .await
            .unwrap_err();
        assert_eq!(e.code, "read_only");
        let e = ro.call_tool("send_device_command", json!({ "iddevice": 1, "command": "ON" })).await.unwrap_err();
        assert_eq!(e.code, "read_only");
        assert!(ro.offered_tools().all(|t| !matches!(t.class, Class::Write | Class::Control)));
        assert!(ro.offered_tools().any(|t| t.name == "list_items"));
    }

    #[tokio::test]
    async fn bad_arguments_are_named_before_anything_is_sent() {
        let s = server(can_change());
        let e = s.call_tool("get_item", json!({})).await.unwrap_err();
        assert!(e.message.contains("iditem"), "{}", e.message);
        let e = s.call_tool("get_item", json!({ "iditem": 3, "format": "yaml" })).await.unwrap_err();
        assert!(e.message.contains("format"), "{}", e.message);
        let e = s.call_tool("no_such_tool", json!({})).await.unwrap_err();
        assert_eq!(e.code, "not_found");
        let e = s.call_tool("get_item", json!([1, 2])).await.unwrap_err();
        assert_eq!(e.code, "bad_request");
    }

    #[test]
    fn proof_from_before_after_wanted() {
        assert_eq!(Proof::compare("x", "1", "2", "2").verified, Some(true));
        assert_eq!(Proof::compare("x", "1", "1", "2").verified, Some(false));
        assert_eq!(Proof::compare("x", "1", "2.0", "2").verified, None);
    }
}
