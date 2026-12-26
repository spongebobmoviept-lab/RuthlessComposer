//! The command console: run any Director call or device command by hand and see the raw reply.
//!
//! The catalog of Director methods is `data/methods.json` (a copy of
//! `coverage/methods.json`): every method the Director really has, the parameter names its
//! handler reads, and whether the shape was proven live. The console uses it three ways:
//!
//! * to offer the method list and the parameter names (never guess a wire name);
//! * to warn when a parameter is sent that the Director's handler does not read (the
//!   Director would silently ignore it);
//! * to decide how much confirmation a call needs (see [`Risk`]).

use c4_ctx::c4_core::{build_request, cmd_param, device_command, redact, Param, RequestOptions};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const METHODS_JSON: &str = include_str!("../data/methods.json");
const DEVICE_COMMANDS_JSON: &str = include_str!("../data/device-commands.json");

/// Replies larger than this are cut in the `raw` field (the JSON view is dropped too).
const RAW_LIMIT: usize = 3 * 1024 * 1024;

/// One parameter of a catalog method.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CatalogParam {
    pub name: String,
    #[serde(rename = "type", default)]
    pub ty: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub verified: bool,
}

/// One Director method of the catalog.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CatalogMethod {
    pub name: String,
    #[serde(default)]
    pub params: Vec<CatalogParam>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub how_verified: String,
    #[serde(default)]
    pub reply: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Deserialize)]
struct CatalogFile {
    methods: Vec<CatalogMethod>,
}

/// The method catalog, parsed once.
pub fn catalog() -> &'static [CatalogMethod] {
    static CELL: OnceLock<Vec<CatalogMethod>> = OnceLock::new();
    CELL.get_or_init(|| {
        serde_json::from_str::<CatalogFile>(METHODS_JSON)
            .map(|f| f.methods)
            .unwrap_or_default()
    })
}

/// Find a method by name. The Director matches names without regard to case, so we do too.
pub fn find_method(name: &str) -> Option<&'static CatalogMethod> {
    catalog().iter().find(|m| m.name.eq_ignore_ascii_case(name))
}

/// How much care a call needs before it is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    /// Only reads. Runs without asking.
    Read,
    /// Changes something or starts an action. Needs `confirm: true`.
    Write,
    /// Can break the project or the controller, or is not a real Director method. Needs
    /// `confirm: true` and `confirm_danger: true`.
    Danger,
}

/// Methods that can wreck a project or wedge a controller. Compared without case.
const DANGER_METHODS: &[&str] = &[
    "AddBinding",
    "RemoveBinding",
    "AddNetworkBinding",
    "RemoveNetworkBinding",
    "Download",
    "New",
    "RemoveItem",
    "SetSystemUUID",
    "PIP",
    "BackupRestore",
    "UpdateProjectC4i",
    "AllowZigbeeJoin",
    "SendToSysman",
    "RemoveCodeItemsByCreator",
    "SetSSLOnly",
    "ResetDatabase",
    "ReloadDatabase",
];

/// Risk of a Director method, with the reason in plain words.
pub fn method_risk(name: &str) -> (Risk, String) {
    if DANGER_METHODS.iter().any(|d| d.eq_ignore_ascii_case(name)) {
        return (
            Risk::Danger,
            format!("{name} can break the project or stop the controller from answering."),
        );
    }
    match find_method(name) {
        Some(m) if m.status == "not-a-director-method" => (
            Risk::Danger,
            format!("{} is not a method the Director accepts; it answers with a fault.", m.name),
        ),
        Some(m) if m.kind == "read" && m.status != "pending-capture" => (Risk::Read, "Only reads.".to_string()),
        Some(m) if m.kind == "read" => (
            Risk::Write,
            format!("{} reads, but its request shape was never proven live.", m.name),
        ),
        Some(m) => (
            Risk::Write,
            format!(
                "{} changes something on the controller ({}).",
                m.name,
                m.status.replace('-', " ")
            ),
        ),
        None => (
            Risk::Write,
            format!("{name} is not in the catalog of known Director methods."),
        ),
    }
}

/// Risk of a device command (`SendToDevice`), by its name.
pub fn command_risk(command: &str) -> (Risk, String) {
    let c = command.to_ascii_uppercase();
    const DANGER: &[&str] = &[
        "REBOOT", "RESTART", "RESET", "FACTORY", "ERASE", "FORMAT", "DELETE", "REMOVE", "CLEAR", "FIRMWARE", "UPDATE_DEVICE",
        "ZAP", "LEAVE", "UNPAIR", "SHUTDOWN", "START_UPDATE",
    ];
    if DANGER.iter().any(|d| c.contains(d)) {
        return (
            Risk::Danger,
            format!("{command} looks like a command that restarts, clears or removes something."),
        );
    }
    let reads = c.starts_with("GET_") || c.starts_with("IS_") || c.starts_with("QUERY_") || c.starts_with("LIST_");
    if reads {
        (Risk::Read, "A read command by its name.".to_string())
    } else {
        (
            Risk::Write,
            format!("{command} makes the device do something."),
        )
    }
}

fn require(risk: Risk, reason: &str, args: &Args) -> AreaResult<()> {
    let confirm = args.bool_or("confirm", false)?;
    let danger = args.bool_or("confirm_danger", false)?;
    match risk {
        Risk::Read => Ok(()),
        Risk::Write if confirm => Ok(()),
        Risk::Danger if confirm && danger => Ok(()),
        Risk::Write => Err(AreaError::new(
            409,
            "needs_confirm",
            format!("{reason} Send it again with confirm: true to run it."),
        )
        .with_detail(json!({ "risk": risk, "reason": reason }))),
        Risk::Danger => Err(AreaError::new(
            409,
            "needs_confirm",
            format!("{reason} Send it again with confirm: true and confirm_danger: true to run it anyway."),
        )
        .with_detail(json!({ "risk": risk, "reason": reason }))),
    }
}

/// One parameter of a console call as the UI sends it.
#[derive(Debug, Clone, Deserialize)]
pub struct CallParam {
    pub name: String,
    #[serde(rename = "type", default = "default_type")]
    pub ty: String,
    #[serde(default)]
    pub value: Value,
    /// Embed the value as literal XML (a `string` param that carries an XML tree).
    #[serde(default)]
    pub raw: bool,
}

fn default_type() -> String {
    "string".to_string()
}

fn value_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        other => other.to_string(),
    }
}

fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
}

fn to_params(list: &[CallParam]) -> AreaResult<Vec<Param>> {
    let mut out = Vec::with_capacity(list.len());
    for p in list {
        if !valid_name(&p.name) {
            return Err(AreaError::bad_request(format!(
                "\"{}\" is not a usable parameter name (letters, digits and _ only).",
                p.name
            )));
        }
        let ty = p.ty.trim();
        if !valid_name(ty) {
            return Err(AreaError::bad_request(format!("\"{ty}\" is not a parameter type.")));
        }
        let text = value_text(&p.value);
        let raw = p.raw || ty == "xml" || ty.eq_ignore_ascii_case("string(raw-xml)");
        out.push(if raw && ty != "xml" {
            Param::raw(p.name.clone(), text)
        } else {
            Param::new(p.name.clone(), ty, text)
        });
    }
    Ok(out)
}

/// Things the user should know before trusting the reply.
fn param_warnings(method: &str, params: &[CallParam]) -> Vec<String> {
    let mut out = Vec::new();
    let Some(m) = find_method(method) else {
        out.push(format!(
            "{method} is not in the catalog. If the Director does not know it, it answers \"Unknown or invalid method\"."
        ));
        return out;
    };
    for p in params {
        if !m.params.iter().any(|c| c.name.eq_ignore_ascii_case(&p.name)) {
            out.push(format!(
                "The Director's {} handler does not read a parameter named \"{}\"; it will be ignored without an error.",
                m.name, p.name
            ));
        }
    }
    for c in m.params.iter().filter(|c| c.required) {
        if !params.iter().any(|p| p.name.eq_ignore_ascii_case(&c.name)) {
            out.push(format!(
                "{} needs \"{}\"; without it the reply is usually empty.",
                m.name, c.name
            ));
        }
    }
    if m.status == "in-engine-unverified" || m.status == "pending-capture" {
        out.push(format!(
            "The request shape of {} was never proven by a live read-back.",
            m.name
        ));
    }
    out
}

fn reply_json(
    method: &str,
    request: String,
    risk: Risk,
    warnings: Vec<String>,
    r: &c4_ctx::c4_core::Response,
    started: Instant,
) -> Value {
    let bytes = r.raw.len();
    let too_big = bytes > RAW_LIMIT;
    let raw: String = if too_big {
        let mut end = RAW_LIMIT;
        while !r.raw.is_char_boundary(end) {
            end -= 1;
        }
        r.raw[..end].to_string()
    } else {
        r.raw.clone()
    };
    json!({
        "method": method,
        "request": redact::text(&request),
        "risk": risk,
        "warnings": warnings,
        "ok": r.ok(),
        "fault": r.fault(),
        "result": r.result,
        "empty": r.is_empty(),
        "bytes": bytes,
        "truncated": too_big,
        "ms": started.elapsed().as_millis() as u64,
        "raw": redact::text(&raw),
        "json": if too_big { Value::Null } else { redact::json(&r.root.to_json()) },
    })
}

fn request_text(method: &str, params: &[Param]) -> String {
    String::from_utf8_lossy(&build_request(method, params))
        .trim_end_matches('\0')
        .to_string()
}

fn timeout_of(args: &Args) -> AreaResult<Duration> {
    Ok(Duration::from_secs(args.i64_or("timeout_secs", 30)?.clamp(1, 110) as u64))
}

/// `methods`: the catalog for the console (names, parameters, status, risk).
pub fn methods() -> AreaResult {
    let list: Vec<Value> = catalog()
        .iter()
        .map(|m| {
            let (risk, reason) = method_risk(&m.name);
            json!({
                "name": m.name,
                "params": m.params,
                "kind": m.kind,
                "status": m.status,
                "how_verified": m.how_verified,
                "reply": m.reply,
                "note": m.note,
                "risk": risk,
                "risk_reason": reason,
            })
        })
        .collect();
    Ok(json!({ "count": list.len(), "methods": list }))
}

#[derive(Deserialize)]
struct DeviceCommandsFile {
    #[serde(default)]
    commands: serde_json::Map<String, Value>,
    #[serde(default)]
    verified: Value,
}

/// `device_commands`: the device and agent command vocabulary read out of Composer's own
/// setup screens, with parameter names. Only the ones marked verified were run by us.
pub fn device_commands() -> AreaResult {
    static CELL: OnceLock<Value> = OnceLock::new();
    let v = CELL.get_or_init(|| {
        let Ok(f) = serde_json::from_str::<DeviceCommandsFile>(DEVICE_COMMANDS_JSON) else {
            return json!({ "count": 0, "commands": [] });
        };
        let verified = f.verified;
        let list: Vec<Value> = f
            .commands
            .iter()
            .map(|(name, body)| {
                let (risk, _) = command_risk(name);
                let screens: Vec<&str> = body.get("screens").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
                let via = body.get("via").and_then(Value::as_str);
                let mut whose: Vec<String> = screens.iter().map(|s| screen_words(s)).collect();
                whose.dedup();
                json!({
                    "name": name,
                    "params": body.get("params").cloned().unwrap_or(json!({})),
                    "screens": screens,
                    // In words, for a list: "Media Sessions agent", "light v2 and 2 more".
                    "for": match (via, &whose[..]) {
                        (Some(_), _) => "Controller".to_string(),
                        (None, []) => String::new(),
                        (None, [one]) => one.clone(),
                        (None, [first, rest @ ..]) => format!("{first} and {} more", rest.len()),
                    },
                    "via": via.unwrap_or("SendToDevice"),
                    "verified": verified.get(name).is_some(),
                    "how_verified": verified.get(name).cloned().unwrap_or(Value::Null),
                    "risk": risk,
                })
            })
            .collect();
        json!({ "count": list.len(), "commands": list })
    });
    Ok(v.clone())
}

/// The call a command goes with when it is not a command of a device: Composer sends the sessions of its Media
/// Sessions screen to the controller itself (`SendToMediaSessionManager`, `iddevice` 0). Proven on a sealed 4.3.0:
/// that call answers `GET_SESSIONS`, the Media Sessions agent ignores it.
pub fn sent_via(command: &str) -> Option<String> {
    let f = serde_json::from_str::<DeviceCommandsFile>(DEVICE_COMMANDS_JSON).ok()?;
    f.commands.get(command)?.get("via")?.as_str().map(str::to_string)
}

/// The same for a name that a device has too: only then when it is meant for the sessions.
fn shared_via(command: &str) -> Option<String> {
    let f = serde_json::from_str::<DeviceCommandsFile>(DEVICE_COMMANDS_JSON).ok()?;
    f.commands.get(command)?.get("via_for")?.as_object()?.values().next()?.as_str().map(str::to_string)
}

/// The file name of one of Composer's setup screens as words: `control4_agent_media_sessions` is Media Sessions.
pub fn screen_words(screen: &str) -> String {
    let words = |s: &str| {
        s.split(['_', '-']).filter(|w| !w.is_empty()).map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default() }).collect::<Vec<_>>().join(" ")
    };
    // An agent is known by its name alone: "Media Sessions".
    words(screen.strip_prefix("control4_agent_").or_else(|| screen.strip_prefix("control4_")).unwrap_or(screen))
}

/// `query` (read only) and `call` (anything): one Director method with the given params.
///
/// `read_only` refuses everything the catalog does not mark as a proven read, so the op can
/// be offered without a confirmation (and to an AI without `confirm_write`).
pub async fn call(ctx: &Ctx, args: &Args, read_only: bool) -> AreaResult {
    let method = args.str("method")?.trim().to_string();
    if !valid_name(&method) {
        return Err(AreaError::bad_request("A method name is letters and digits only, for example GetItems."));
    }
    let list: Vec<CallParam> = if args.has("params") {
        args.parse_key("params")?
    } else {
        Vec::new()
    };
    let (risk, reason) = method_risk(&method);
    if read_only && risk != Risk::Read {
        return Err(AreaError::bad_request(format!(
            "{reason} The read-only console op (query) runs only methods the catalog lists as proven reads; use call."
        )));
    }
    require(risk, &reason, args)?;
    let params = to_params(&list)?;
    let warnings = param_warnings(&method, &list);
    let request = request_text(&method, &params);
    let d = ctx.director().await?;
    let opts = RequestOptions {
        timeout: Some(timeout_of(args)?),
        ..RequestOptions::default()
    };
    let started = Instant::now();
    let r = d.call_with(&method, &params, &opts).await?;
    if risk != Risk::Read {
        // Anything may have changed: do not serve a stale tree to the other areas.
        ctx.invalidate_items();
    }
    Ok(reply_json(&method, request, risk, warnings, &r, started))
}

/// One parameter of a device command.
#[derive(Debug, Clone, Deserialize)]
pub struct CommandParam {
    pub name: String,
    #[serde(default)]
    pub value: Value,
    /// The inner value type: STRING, INTEGER, XML, PERCENT, BOOL, ... Default STRING.
    #[serde(rename = "type", default = "default_cmd_type")]
    pub ty: String,
}

fn default_cmd_type() -> String {
    "STRING".to_string()
}

/// `device_command`: `SendToDevice(iddevice, <devicecommand>..)` with params in the shape
/// every driver and agent command uses (`cmd_param`). Proven live for reads (scheduler
/// `GET_ALL_ENTRIES`, scene lists) and for writes on agents by the Python engine.
pub async fn send_device_command(ctx: &Ctx, args: &Args) -> AreaResult {
    let device_id = args.i64("device_id")?;
    let command = args.str("command")?.trim().to_string();
    if !valid_name(&command) {
        return Err(AreaError::bad_request("A command name is letters, digits and _ only, for example GET_PROPERTIES."));
    }
    let list: Vec<CommandParam> = if args.has("params") {
        args.parse_key("params")?
    } else {
        Vec::new()
    };
    let (risk, reason) = command_risk(&command);
    require(risk, &reason, args)?;
    let mut params_xml = String::new();
    for p in &list {
        if p.name.trim().is_empty() {
            return Err(AreaError::bad_request("A command parameter needs a name."));
        }
        let ty = p.ty.trim().to_ascii_uppercase();
        if !valid_name(&ty) {
            return Err(AreaError::bad_request(format!("\"{}\" is not a value type.", p.ty)));
        }
        params_xml.push_str(&cmd_param(&p.name, value_text(&p.value), &ty));
    }
    let items = ctx.items().await?;
    let device_name = items.by_id(device_id).map(|n| n.name.clone());
    let mut warnings = Vec::new();
    if device_name.is_none() {
        warnings.push(format!(
            "There is no item {device_id} in the project tree; the Director may still know it (system agents have fixed ids)."
        ));
    }
    let data = device_command(&command, &params_xml, "", "-1");
    // Not every command of a setup screen is a command of a device. A name that an intercom has too (`GET_SESSION`)
    // goes to the controller only when it was addressed to the Media Sessions agent or to nothing.
    let to_agent = device_id == 0 || items.by_id(device_id).is_some_and(|n| n.item_type == 9 && n.driver_file.as_deref().is_some_and(|f| f.to_lowercase().contains("media_sessions")) || n.name == "Media Sessions");
    let manager = sent_via(&command).or_else(|| shared_via(&command).filter(|_| to_agent));
    let (way, to): (&str, i64) = match manager.as_deref() {
        Some(_) => ("SendToMediaSessionManager", 0),
        None => (ctx.way_to_send(device_id, &command).await, device_id),
    };
    if manager.is_some() {
        warnings.clear();
        warnings.push(format!("{command} is not a command of a device or agent: it went to the controller's media session manager, the way Composer sends it. The device number is not used."));
    }
    let wire = [Param::number("iddevice", to), Param::raw("data", data)];
    let request = request_text(way, &wire);
    let d = ctx.director().await?;
    let opts = RequestOptions {
        timeout: Some(timeout_of(args)?),
        ..RequestOptions::default()
    };
    let started = Instant::now();
    let r = d.call_with(way, &wire, &opts).await?;
    let mut out = reply_json(way, request, risk, warnings, &r, started);
    out["device_id"] = json!(device_id);
    out["device_name"] = json!(device_name);
    out["command"] = json!(command);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reported: the sessions of the Media Sessions screen were listed as commands of that agent, which ignores them.
    #[test]
    fn session_commands_go_to_the_controller_and_groups_to_the_agent() {
        for c in ["GET_SESSIONS", "SESSION_OFF", "ADD_ROOMS", "ALL_SESSIONS_OFF", "SET_VOL_LEVEL", "TOGGLE_MUTE_STATE"] {
            assert_eq!(sent_via(c).as_deref(), Some("SendToMediaSessionManager"), "{c}");
        }
        // An intercom has a GET_SESSION of its own: that one stays a command of the device.
        assert_eq!((sent_via("GET_SESSION"), shared_via("GET_SESSION").as_deref()), (None, Some("SendToMediaSessionManager")));
        for c in ["GET_GROUPS", "CREATE_GROUP", "GET_AGENT_INFO", "SET_UPPER_VOLUME_THRESHOLD", "ON", "GET_PROPERTIES"] {
            assert_eq!(sent_via(c), None, "{c}");
        }
        let all = device_commands().unwrap();
        let of = |name: &str| all["commands"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap().clone();
        assert_eq!((&of("SESSION_OFF")["for"], &of("SESSION_OFF")["via"]), (&json!("Controller"), &json!("SendToMediaSessionManager")));
        assert_eq!((&of("CREATE_GROUP")["for"], &of("CREATE_GROUP")["via"]), (&json!("Media Sessions"), &json!("SendToDevice")));
        // Three of them were run and read back on a test controller.
        assert!(of("GET_SESSIONS")["verified"] == true && of("GET_GROUPS")["verified"] == true && of("SESSION_OFF")["verified"] == false);
        assert_eq!((screen_words("control4_agent_adv_lighting"), screen_words("light_v2"), screen_words("control4_lights_gen3")), ("Adv Lighting".to_string(), "Light V2".to_string(), "Lights Gen3".to_string()));
    }

    #[test]
    fn catalog_loads() {
        assert!(catalog().len() > 100);
        assert!(find_method("getitems").is_some());
        assert!(!serde_json::from_str::<DeviceCommandsFile>(DEVICE_COMMANDS_JSON)
            .unwrap()
            .commands
            .is_empty());
    }

    #[test]
    fn risk_levels() {
        assert_eq!(method_risk("GetItems").0, Risk::Read);
        assert_eq!(method_risk("getdirectorinfo").0, Risk::Read);
        assert_eq!(method_risk("AddVariable").0, Risk::Write);
        assert_eq!(method_risk("addbinding").0, Risk::Danger);
        assert_eq!(method_risk("REMOVEBINDING").0, Risk::Danger);
        assert_eq!(method_risk("Download").0, Risk::Danger);
        assert_eq!(method_risk("BackupRestore").0, Risk::Danger);
        assert_eq!(method_risk("ExecuteEvent").0, Risk::Danger);
        assert_eq!(method_risk("NoSuchThing").0, Risk::Write);
        assert_eq!(command_risk("GET_PROPERTIES").0, Risk::Read);
        assert_eq!(command_risk("ON").0, Risk::Write);
        assert_eq!(command_risk("REBOOT_DEVICE").0, Risk::Danger);
        assert_eq!(command_risk("restart_zserver2").0, Risk::Danger);
    }

    #[test]
    fn confirmation_rules() {
        let none = Args::new(json!({}));
        let yes = Args::new(json!({ "confirm": true }));
        let both = Args::new(json!({ "confirm": true, "confirm_danger": true }));
        assert!(require(Risk::Read, "r", &none).is_ok());
        assert!(require(Risk::Write, "r", &none).is_err());
        assert!(require(Risk::Write, "r", &yes).is_ok());
        assert!(require(Risk::Danger, "r", &yes).is_err());
        assert!(require(Risk::Danger, "r", &both).is_ok());
    }

    #[test]
    fn warns_about_unknown_params() {
        let p = vec![CallParam {
            name: "category".into(),
            ty: "string".into(),
            value: json!("composer"),
            raw: false,
        }];
        let w = param_warnings("GetItems", &p);
        assert!(w.iter().any(|m| m.contains("category")), "{w:?}");
        let w = param_warnings("GetItem", &[]);
        assert!(w.iter().any(|m| m.contains("iditem")), "{w:?}");
    }

    #[test]
    fn params_keep_names_and_raw_xml() {
        let p = to_params(&[
            CallParam { name: "iddevice".into(), ty: "number".into(), value: json!(5), raw: false },
            CallParam { name: "data".into(), ty: "string".into(), value: json!("<a/>"), raw: true },
            CallParam { name: "n".into(), ty: "string".into(), value: json!("a<b"), raw: false },
        ])
        .unwrap();
        let text = request_text("SendToDevice", &p);
        assert!(text.contains("<param name=\"iddevice\" type=\"number\">5</param>"), "{text}");
        assert!(text.contains("<param name=\"data\" type=\"string\"><a/></param>"), "{text}");
        assert!(text.contains("a&lt;b"), "{text}");
        assert!(to_params(&[CallParam { name: "a b".into(), ty: "string".into(), value: json!(1), raw: false }]).is_err());
    }
}
