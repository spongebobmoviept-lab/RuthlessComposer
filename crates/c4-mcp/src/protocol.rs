//! The MCP messages: `initialize`, `ping`, `tools/list`, `tools/call`.

use crate::{Class, Server, SERVER_NAME};
use c4_ctx::{json, AiAccess, Value};

/// The newest protocol revision this server speaks.
pub const LATEST_PROTOCOL: &str = "2025-06-18";
/// Every revision it accepts from a client.
pub const SUPPORTED_PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

fn error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message.into() } })
}

/// The reply to a line that is not JSON.
pub(crate) fn parse_error(e: &serde_json::Error) -> Value {
    error(Value::Null, PARSE_ERROR, format!("parse error: {e}"))
}

/// True for a message that asks for a reply (it has a method and an id).
pub(crate) fn is_request(msg: &Value) -> bool {
    msg.get("method").is_some() && msg.get("id").is_some_and(|i| !i.is_null())
}

/// One tool as a client reads it in `tools/list`.
fn listed(t: &crate::Tool, confirm: bool) -> Value {
    json!({
        "name": t.name,
        "title": t.title,
        "description": t.full_description(confirm),
        "inputSchema": t.input_schema(confirm),
        "annotations": {
            "title": t.title,
            // c4_call is offered as a read, but it can run an area's write op.
            "readOnlyHint": matches!(t.class, Class::Read | Class::Local) && !["c4_call", "c4_batch", "c4_undo"].contains(&t.name),
            "destructiveHint": t.destructive,
            "idempotentHint": t.idempotent,
            "openWorldHint": t.name == "find_driver",
        },
    })
}

/// The `tools` array a client is shown from the start when the AI may do `access`, without a server: for a helper
/// that has to answer before the program is open. The same entries [`Server::tool_list`] gives.
pub fn everyday_tools(access: AiAccess) -> Value {
    let confirm = crate::Options::default().confirm_writes;
    let may = |t: &crate::Tool| match access {
        AiAccess::Off => false,
        AiAccess::Look => !matches!(t.class, Class::Control | Class::Write),
        AiAccess::Change => true,
    };
    Value::Array(
        crate::tools::all()
            .iter()
            .filter(|t| may(t) && crate::tools::EVERYDAY.contains(&t.name))
            .map(|t| listed(t, confirm))
            .collect(),
    )
}

impl Server {
    /// What the server tells a client about itself in `initialize`.
    pub fn instructions(&self) -> String {
        let mut s = String::from(
            "Control4 for an AI: read, control and program one Control4 controller (the same things Composer Pro does).\n\
             \n\
             How to work:\n\
             1. c4_status says whether a controller is connected. list_items gives every item with its id; ids are what every other tool takes.\n\
             2. Reads change nothing. Tools marked CONTROLS A REAL DEVICE make hardware act now. Tools marked CHANGES THE LIVE PROJECT edit the project.\n\
             3. A write tool does nothing until it is called with confirm_write: true (c4_call and c4_batch: confirm: true, for ops that remove or overwrite). Ask the user before that unless they already asked for exactly this change. dry_run: true shows what would happen.\n\
             4. After a write the answer has `verified`: true (read back and seen), false (the controller did not do it) or null (cannot be read back; check yourself). A controller reply alone is never proof.\n\
             5. Edits live in the controller's memory until save_project.\n\
             6. Never guess a command or parameter name: read driver_info for the commands a driver has.\n\
             7. The tool list is short on purpose. c4_areas finds everything else by words; c4_call and c4_batch run it. c4_undo takes a change back where that is possible.\n\
             8. When something fails, log_errors shows what was tried and what the controller said. c4_changes says what is new since a marker, so nothing has to be read twice.\n\
             9. Item names, schedules and programming may hold private details of a home. Keep them in this conversation.\n",
        );
        match self.access() {
            AiAccess::Off => s.push_str("\nThe person has switched AI access OFF: every tool is refused.\n"),
            AiAccess::Look => s.push_str("\nYou may LOOK ONLY: control and write tools are refused. dry_run works. The person can allow changes in the program.\n"),
            AiAccess::Change => {}
        }
        if !self.options().confirm_writes {
            s.push_str("\nWrite confirmation is switched OFF on this server: a write tool acts on the first call.\n");
        }
        s
    }

    /// The `tools` array of `tools/list`.
    pub fn tool_list(&self) -> Value {
        let confirm = self.options().confirm_writes;
        Value::Array(self.listed_tools().map(|t| listed(t, confirm)).collect())
    }

    /// Answer one JSON-RPC document: a single message or a batch. `None` when nothing is to
    /// be sent back (notifications, replies).
    pub async fn handle(&self, msg: &Value) -> Option<Value> {
        match msg {
            Value::Array(batch) if batch.is_empty() => Some(error(Value::Null, INVALID_REQUEST, "empty batch")),
            Value::Array(batch) => {
                let mut out = Vec::new();
                for m in batch {
                    if let Some(r) = self.handle_one(m).await {
                        out.push(r);
                    }
                }
                if out.is_empty() {
                    None
                } else {
                    Some(Value::Array(out))
                }
            }
            one => self.handle_one(one).await,
        }
    }

    async fn handle_one(&self, msg: &Value) -> Option<Value> {
        if !msg.is_object() {
            return Some(error(Value::Null, INVALID_REQUEST, "a message must be a JSON object"));
        }
        let id = msg.get("id").filter(|i| !i.is_null()).cloned();
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            // A reply to something we asked. We never ask, so there is nothing to do.
            if msg.get("result").is_some() || msg.get("error").is_some() {
                return None;
            }
            return Some(error(id.unwrap_or(Value::Null), INVALID_REQUEST, "missing method"));
        };
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let result: Result<Value, (i64, String)> = match method {
            "initialize" => {
                let who = params.pointer("/clientInfo/title").or_else(|| params.pointer("/clientInfo/name"));
                self.said_hello(who.and_then(Value::as_str).unwrap_or("An AI"));
                let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
                let version = if SUPPORTED_PROTOCOLS.contains(&asked) {
                    asked
                } else {
                    LATEST_PROTOCOL
                };
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": true } },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "title": "Control4 (native)",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "instructions": self.instructions(),
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": self.tool_list() })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                match self.tool(name) {
                    None => Err((INVALID_PARAMS, format!("Unknown tool: {name}"))),
                    Some(_) => {
                        let args = params.get("arguments").cloned().unwrap_or(Value::Null);
                        Ok(match self.call_tool(name, args).await {
                            Ok(text) => json!({
                                "content": [{ "type": "text", "text": text }],
                                "isError": false,
                            }),
                            Err(e) => {
                                tracing::debug!(tool = name, code = %e.code, "tool error: {}", e.message);
                                let mut text = format!("{} [{}]", e.message, e.code);
                                if let Some(d) = &e.detail {
                                    text.push_str("\n");
                                    text.push_str(&serde_json::to_string_pretty(d).unwrap_or_default());
                                }
                                json!({
                                    "content": [{ "type": "text", "text": text }],
                                    "isError": true,
                                })
                            }
                        })
                    }
                }
            }
            // Asked by some clients even though the capability is not announced.
            "resources/list" => Ok(json!({ "resources": [] })),
            "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
            "prompts/list" => Ok(json!({ "prompts": [] })),
            m if m.starts_with("notifications/") => return None,
            other => Err((METHOD_NOT_FOUND, format!("method not found: {other}"))),
        };
        // A message without an id is a notification: no reply, whatever it was.
        let id = id?;
        Some(match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err((code, message)) => error(id, code, message),
        })
    }
}
