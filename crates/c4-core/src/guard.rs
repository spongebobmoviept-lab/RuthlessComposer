//! What stops a change before it reaches the controller.
//!
//! Two things are checked here, at the wire, so that no screen, op or tool can go round them:
//!
//! - **Look only.** A connection marked with [`Director::set_read_only`](crate::Director::set_read_only)
//!   refuses every call that can change something. The controller's HTTPS service is covered by
//!   [`set_host_read_only`].
//! - **Practice runs.** A [`Practice`] lets reads through and stops at the first change. What would
//!   have been sent is kept, and the caller gets [`Error::Practice`](crate::Error::Practice).
//!
//! A call counts as a change unless it is known not to be one: a method that is not in the
//! catalog is treated as a change.
//!
//! And whatever the connection is: a call that is known to take the controller down is never sent, and the registration
//! of the controller is changed through Account Services only, see [`harm`].

use crate::catalog;
use crate::redact;
use crate::wire::Param;
use regex::Regex;
use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex, OnceLock};

/// True when this call can change the project or make a device act.
pub fn changes_something(method: &str, params: &[Param]) -> bool {
    let is = |names: &[&str]| names.iter().any(|n| method.eq_ignore_ascii_case(n));
    // Session bookkeeping, and ending something harmless.
    if is(&[
        "EnableEvents",
        "RegisterEventListener",
        "UnregisterEventListener",
        "CancelIdentify",
        "CancelFindSearchType",
    ]) {
        return false;
    }
    // Two questions of the Zigbee module, which the catalog has no kind for: which controllers have a mesh, and what is in
    // one. The answer comes as a notice. Asked on 3.4.2 and 4.3.0 (native/FACTS-TESTED-AGENTS.md), and by others of real
    // meshes (RESEARCH-OPENCOMPOSER.md, N49). By name, one by one: the same module has calls that empty or move a mesh.
    if is(&["GetZservers", "GetAllZigbeeNodes"]) {
        return false;
    }
    if is(&[
        "SendToDevice",
        "SendToDeviceAsync",
        "SendToDeviceUsingC4i",
        "SendToDeviceUsingC4iAsync",
        "SendToDevicesAsyncByInterface",
        "SendToMediaSessionManager",
    ]) {
        let mut found = false;
        for p in params {
            // What cannot be taken apart here is not known to be a read.
            if literal(p) && !whole(&p.value) {
                return true;
            }
            for c in commands_in(&plain(&p.value)) {
                found = true;
                if !command_only_reads(&c) {
                    return true;
                }
            }
        }
        return !found;
    }
    !catalog::method(method).is_some_and(|m| m.kind == "read")
}

/// Why this call must not be sent at all: the controller goes down, or does something else than asked and says nothing.
/// Each one was seen on sealed controllers (`native/FACTS-TESTED-AGENTS.md`, part 3).
pub fn harm(method: &str, params: &[Param]) -> Option<&'static str> {
    let is = |names: &[&str]| names.iter().any(|n| method.eq_ignore_ascii_case(n));
    let has = |name: &str| params.iter().any(|p| p.name.eq_ignore_ascii_case(name) && !p.value.trim().is_empty());
    // Names are written as they are, and a zero byte ends the call: with either, a call could carry a second one.
    let odd = |s: &str| s.contains(['<', '>', '"', '&', '\0']);
    if odd(method) || params.iter().any(|p| odd(&p.name) || odd(&p.ty) || p.value.contains('\0')) { return Some("There are signs in this call that do not belong in it, so it was not sent.") }
    if registers(method, params) { return Some(if is(&["Download"]) { PROJECT_REGISTERS } else { REGISTERS }) }
    const DOWN: &str = "The controller goes down when it is asked this way, so it was not sent.";
    if is(&["GetMediaByDevices", "GetBroadcastMedia", "GetStoredAudio", "GetMediaAvailable", "GetStoredAudioGenres", "GetStoredVideo"]) { return Some(DOWN) }
    if is(&["GetMediaByType", "GetMediaByDevice", "GetMediaInfo"]) && !has("type") { return Some(DOWN) }
    // These were only ever tried with their type; the reads beside them take the controller down without it.
    if is(&["AddMediaInfo", "ModifyMediaInfo", "RemoveMediaData", "RemoveMediaByDevice"]) && !has("type") { return Some("This needs \"type\", the kind of media (ALBUM, MOVIE, PLAYLIST ...). Without it nobody knows what the controller does, so it was not sent.") }
    if params.is_empty() && is(&["GetStoredAudioAlbumInfo", "GetStoredAudioArtists", "GetStoredAudioTrackInfo", "GetStoredVideoActors", "GetStoredVideoDirectors", "GetStoredVideoGenres", "GetStoredVideoRatings"]) { return Some(DOWN) }
    if is(&["EnableCodeItem"]) && has("enabled") { return Some("The controller knows \"enable\", not \"enabled\", and would switch the line off. It was not sent.") }
    // A whole project: nothing in it is sent to anybody now.
    if is(&["Download"]) { return None }
    for p in params {
        let text = plain(&p.value);
        for c in commands_in(&text) {
            if c.eq_ignore_ascii_case("add_announcement") && !text.contains("rooms") { return Some("An announcement without its list of rooms takes the controller down, so it was not sent.") }
            if c.eq_ignore_ascii_case("SEND_DTMF") { return Some("Phone tones take the controller down when nobody is on the phone, so they were not sent.") }
            if c.eq_ignore_ascii_case("SET_DEVICE_HIDDEN_STATE") && text.contains(">ALL<") { return Some("\"ALL\" leaves rubbish in every menu of the room, so it was not sent. Name each menu.") }
        }
    }
    None
}

const REGISTERS: &str = "Registering goes only through Tools > Account Services, where a person says yes. It was not sent.";
/// What a project is refused with that [`project_registers`] is true for.
pub const PROJECT_REGISTERS: &str = "A step in the programming of this project registers or unregisters the controller. That goes only through Tools > Account Services, so the project was not put back. Nothing was changed.";
/// The agent Remote Access is always this item.
const REMOTE_ACCESS: i64 = 100117;

/// Is this a change to the registration of the controller (its agent Remote Access, item 100117), from anywhere but
/// Account Services? `GenerateCert` deletes the registration that is there before it asks for a new one, also when the
/// code is then refused, and an AI may never answer for a person here. So no other way leads to these commands: not a
/// call, not a step that is programmed, not a project that is put back, however the command is written in it.
fn registers(method: &str, params: &[Param]) -> bool {
    let ours = ACCOUNT_SERVICES.try_with(|_| ()).is_ok();
    if method.eq_ignore_ascii_case("Download") {
        return params.iter().any(|p| project_registers(&p.value));
    }
    let texts: Vec<Cow<str>> = params.iter().map(|p| plain(&p.value)).collect();
    // Nobody knows the parameters of this one.
    if texts.iter().any(|t| says(&FROM_USER, t)) {
        return true;
    }
    if ours {
        return false;
    }
    if texts.iter().any(|t| says(&CERT, t) || commands_in(t).any(|c| cert(&c))) {
        return true;
    }
    let agent = texts.iter().any(|t| is_agent(t) || AGENT_NUMBER.is_match(t) || t.to_ascii_lowercase().contains("remoteaccess"));
    // Another driver may have a "CheckIn" of its own.
    if agent && texts.iter().any(|t| says(&CHECK_IN, t) || commands_in(t).any(|c| c.eq_ignore_ascii_case("CheckIn"))) {
        return true;
    }
    if !method.to_ascii_lowercase().starts_with("sendtodevice") {
        return false;
    }
    // Straight to the agent: only what is known to be a question. And data that ends its own parameter could name
    // another device than the one that is seen here.
    let straight = texts.iter().any(|t| !t.contains('<') && (is_agent(t) || t.to_ascii_lowercase().contains("remoteaccess")));
    let broken = params.iter().any(|p| literal(p) && !whole(&p.value));
    let asks = |c: &str| command_only_reads(c) || c.eq_ignore_ascii_case("CheckService");
    let all: Vec<String> = texts.iter().flat_map(|t| commands_in(t)).collect();
    broken && AGENT_NUMBER.is_match(&texts.join(" ")) || straight && (broken || all.is_empty() || !all.iter().all(|c| asks(c)))
}

/// Does this project hold a programmed step that registers, checks in or unregisters the controller? Composer cannot
/// make one, so somebody put it there on purpose, and it would run without anybody being asked.
/// The name alone (a note, the text of a driver) is no such step.
pub fn project_registers(project: &str) -> bool {
    let text = plain(project);
    let (mut certs, mut check) = (false, false);
    for c in commands_in(&text) {
        certs |= cert(&c) || c.eq_ignore_ascii_case("GenerateCertFromUserPass");
        check |= c.eq_ignore_ascii_case("CheckIn");
    }
    if certs || !check {
        return certs;
    }
    // Another driver may have a "CheckIn" of its own: whose step is it?
    let Ok(root) = crate::xml::Element::parse(project) else { return AGENT_NUMBER.is_match(&text) };
    root.descendants().into_iter().filter(|e| e.name.eq_ignore_ascii_case("codeitem")).any(|step| {
        step.children.iter().any(|d| d.name.eq_ignore_ascii_case("device") && is_agent(&d.text_content()))
            && step.children.iter().filter(|c| c.name.eq_ignore_ascii_case("cmdcond")).any(|c| commands_in(&plain(&c.inner_xml())).any(|c| c.eq_ignore_ascii_case("CheckIn")))
    })
}

/// Does this step (what is inside `<cmdcond>`), for this device, register, check in or unregister the controller?
/// For whoever is about to run a script that is on the controller already.
pub fn step_registers(device: i64, xml: &str) -> bool {
    let text = plain(xml);
    let found = commands_in(&text).any(|c| cert(&c) || c.eq_ignore_ascii_case("GenerateCertFromUserPass") || device == REMOTE_ACCESS && c.eq_ignore_ascii_case("CheckIn"));
    found
}

fn cert(command: &str) -> bool {
    command.eq_ignore_ascii_case("GenerateCert") || command.eq_ignore_ascii_case("RemoveCert")
}
/// The controller takes "0100117" and "+100117" for it as well.
fn is_agent(t: &str) -> bool {
    t.trim().parse() == Ok(REMOTE_ACCESS)
}
/// The names as words of their own, also in Lua: "RemoveCertificate" is something else.
static CERT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:GenerateCert|RemoveCert)\b").expect("rule"));
static FROM_USER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bGenerateCertFromUserPass\b").expect("rule"));
static CHECK_IN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bCheckIn\b").expect("rule"));
static AGENT_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b0*100117\b").expect("rule"));
fn says(word: &Regex, text: &str) -> bool {
    word.is_match(text)
}

/// Does this value go out as it is, without being escaped?
fn literal(p: &Param) -> bool {
    p.raw || p.ty == "xml"
}
/// Is this whole XML, so that it stays inside its own parameter?
fn whole(xml: &str) -> bool {
    !xml.contains('<') || crate::xml::Element::parse(&format!("<x>{xml}</x>")).is_ok()
}

/// What the controller ends up reading: it takes the escaping off a value and reads the XML in it, and that may be
/// escaped, wrapped in CDATA or cut by a comment again. All of it is taken off here until nothing changes.
fn plain(s: &str) -> Cow<'_, str> {
    static COVER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->|<!\[CDATA\[|\]\]>").expect("rule"));
    static SIGN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(?:#[xX]([0-9a-fA-F]{1,8})|#([0-9]{1,10})|(lt|gt|amp|quot|apos));").expect("rule"));
    let mut out = Cow::Borrowed(s);
    // Every round makes it shorter, so this ends.
    loop {
        if !out.contains('&') && !out.contains("<!") && !out.contains("]]>") {
            return out;
        }
        let next = SIGN.replace_all(&out, |c: &regex::Captures| {
            let number = c.get(1).map(|m| u32::from_str_radix(m.as_str(), 16)).or(c.get(2).map(|m| m.as_str().parse()));
            match (number, c.get(3).map(|m| m.as_str())) {
                (Some(n), _) => n.ok().and_then(char::from_u32).unwrap_or('\u{fffd}').to_string(),
                (_, Some("lt")) => "<".into(),
                (_, Some("gt")) => ">".into(),
                (_, Some("quot")) => "\"".into(),
                (_, Some("apos")) => "'".into(),
                _ => "&".into(),
            }
        });
        let next = COVER.replace_all(&next, "").into_owned();
        if next == *out {
            return out;
        }
        out = Cow::Owned(next);
    }
}

/// Every `<command>NAME</command>` in a payload that went through [`plain`], also `<command a="b" >`, and without what
/// else is between its two ends.
fn commands_in(text: &str) -> impl Iterator<Item = String> + '_ {
    static COMMAND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?is)<(?:[\w.-]+:)?command(?:\s(?:[^<>"']|"[^"]*"|'[^']*')*)?(/)?>"#).expect("rule"));
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]*>").expect("rule"));
    static END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)</(?:[\w.-]+:)?command\s*>").expect("rule"));
    COMMAND.captures_iter(text).map(|c| {
        let at = c.get(0).unwrap();
        if at.as_str().ends_with("/>") {
            return String::new();
        }
        let rest = &text[at.end()..];
        // Without an end nothing is known of it but its first word.
        let inside = END.find(rest).map_or_else(|| rest.split('<').next().unwrap_or(""), |e| &rest[..e.start()]);
        TAG.replace_all(inside, "").trim().to_string()
    })
}

/// Device and agent commands that only ask: nearly all of them start with `GET_`.
fn command_only_reads(command: &str) -> bool {
    // "GetTimers" is how the Timer agent is asked for its list: seen refused on a look-only house, where it only reads.
    // "GetState" asks the agent Remote Access how the controller is registered; the answer comes as a notice.
    const ASK: [&str; 8] = ["GetState", "BEGIN_QUERY_EVENTS", "END_QUERY", "IS_TROUBLE_REPORTING_ENABLED", "IS_DIGITAL_AUDIO_ENABLED", "IS_MOIP_AUDIO_AVAILABLE", "QUERY_CURRENT_SETTINGS", "GetTimers"];
    command.to_ascii_uppercase().starts_with("GET_") || ASK.iter().any(|a| a.eq_ignore_ascii_case(command))
}

fn read_only_hosts() -> &'static Mutex<HashSet<String>> {
    static HOSTS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    HOSTS.get_or_init(Default::default)
}

/// Mark a host as look only for the controller's HTTPS service ([`ControllerRest`](crate::ControllerRest)):
/// installing a driver there is refused.
pub fn set_host_read_only(host: &str, on: bool) {
    let mut h = read_only_hosts().lock().unwrap();
    if on {
        h.insert(host.to_ascii_lowercase());
    } else {
        h.remove(&host.to_ascii_lowercase());
    }
}

/// True when [`set_host_read_only`] marked this host.
pub fn is_host_read_only(host: &str) -> bool {
    read_only_hosts().lock().unwrap().contains(&host.to_ascii_lowercase())
}

/// One change a practice run stopped at.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Stopped {
    /// The Director method, or `PUT drivers/files/x.c4z`.
    pub call: String,
    /// Its parameters in short, without secrets.
    pub what: String,
}

/// A practice run. Give it to [`Director::practice`](crate::Director::practice), and run code that
/// uses the controller's HTTPS service inside [`PRACTICE`]`.scope(..)`.
#[derive(Debug, Default)]
pub struct Practice(Mutex<Vec<Stopped>>);

impl Practice {
    /// Remember a change that was not sent.
    pub fn stop(&self, call: &str, what: String) {
        let mut v = self.0.lock().unwrap();
        if v.len() < 200 {
            v.push(Stopped {
                call: call.to_string(),
                what,
            });
        }
    }
    /// The changes it stopped at, in order.
    pub fn stopped(&self) -> Vec<Stopped> {
        self.0.lock().unwrap().clone()
    }
}

tokio::task_local! {
    /// The practice run this task belongs to.
    pub static PRACTICE: std::sync::Arc<Practice>;
    /// Around the one call with which Account Services registers, checks in or unregisters, after a person said yes.
    /// Nothing else sets it: see [`harm`].
    pub static ACCOUNT_SERVICES: ();
    /// Around one op: how many calls that change something it sent. See [`count_sent`].
    static SENT: std::sync::Arc<std::sync::atomic::AtomicU64>;
}

/// Runs this and says how many calls that change something it sent to a controller. What it hands to other tasks is not
/// counted: none is sure only for work that stays in one task.
pub async fn count_sent<T>(work: impl std::future::Future<Output = T>) -> (T, u64) {
    let n = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let done = SENT.scope(n.clone(), work).await;
    (done, n.load(std::sync::atomic::Ordering::Relaxed))
}
/// A call that changes something goes out now.
pub(crate) fn sends() {
    let _ = SENT.try_with(|n| n.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
}

/// The parameters of a call in one short line without secrets, for the log and for practice runs:
/// `iditem=12 name="Den"`, and for a device command its name and values.
pub fn call_text(params: &[Param]) -> String {
    let mut out = String::new();
    // A setting is sent as Name=Password, Value=x: the name of the second part says nothing.
    let mut hide_rest = false;
    for p in params {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&p.name);
        out.push('=');
        if redact::is_secret(&p.name) || hide_rest {
            out.push_str(redact::HIDDEN);
        } else if says(&CERT, &plain(&p.value)) && !p.value.trim_start().starts_with('<') {
            // Escaped once too often, or in Lua: a registration code may stand anywhere in it.
            out.push_str(redact::HIDDEN);
        } else if literal(p) || p.value.trim_start().starts_with('<') {
            out.push_str(&payload_text(&p.value));
        } else {
            out.push_str(&short(&redact::text(&p.value), 80));
        }
        hide_rest |= redact::is_secret(&p.value) && p.value.len() < 60;
    }
    out
}

fn payload_text(xml: &str) -> String {
    let size = xml.len();
    if size > 256 * 1024 {
        return format!("<{size} bytes>");
    }
    let Ok(root) = crate::xml::Element::parse(xml) else {
        return format!("<{size} bytes>");
    };
    let Some(command) = root.iter("command").next().map(|c| c.text.trim().to_string()) else {
        return format!("<{} {size} bytes>", root.name);
    };
    let mut out = command;
    let mut hide_rest = false;
    for p in root.iter("param") {
        let name = p.child_text("name").or(p.attr("name")).unwrap_or("").to_string();
        let value = match p.child("value") {
            Some(v) => v.text_content(),
            None => p.text.clone(),
        };
        // `Name=Password Value=x`, code fields of locks and alarm panels, and the registration code, whose name is "Key".
        let hide = hide_rest || redact::is_secret(&name) || name.eq_ignore_ascii_case("code") || name.eq_ignore_ascii_case("key");
        hide_rest |= redact::is_secret(&value) && value.len() < 60;
        let hide = hide || says(&CERT, &plain(&value));
        let shown = if hide {
            redact::HIDDEN.to_string()
        } else {
            short(&redact::text(value.trim()), 60)
        };
        out.push_str(&format!(" {name}={shown}"));
        if out.len() > 400 {
            out.push_str(" ...");
            break;
        }
    }
    out
}

fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max).collect();
    format!("{head}... ({} characters)", s.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payload::{agent_command, cmd_param, simple_command};

    #[test]
    fn asking_the_timer_agent_for_its_list_is_a_read() {
        let ask = |c: &str| changes_something("SendToDevice", &[Param::number("iddevice", 100120), Param::raw("data", format!("<devicecommand><command>{c}</command><params></params></devicecommand>"))]);
        assert!(!ask("GetTimers") && !ask("GET_STATE"));
        // What sets a timer going is still a change.
        assert!(ask("StartTimer") && ask("SetTimers") && ask("ON"));
    }

    fn to_agent(xml: String) -> Vec<Param> {
        vec![Param::number("iddevice", REMOTE_ACCESS), Param::raw("data", xml)]
    }

    #[test]
    fn the_registration_code_is_not_in_the_line() {
        for name in ["Key", "key", "KEY"] {
            let t = call_text(&to_agent(simple_command("GenerateCert", &cmd_param(name, "0123456789", "STRING"))));
            assert_eq!(t, format!("iddevice=100117 data=GenerateCert {name}=[hidden]"));
        }
        // Only that name, not every name with "key" in it.
        assert!(call_text(&to_agent(simple_command("X", &cmd_param("KEYPAD", 3, "INTEGER")))).ends_with("KEYPAD=3"));
    }

    #[test]
    fn asking_how_the_controller_is_registered_is_a_read() {
        for m in ["SendToDeviceAsync", "SendToDevice"] {
            assert!(!changes_something(m, &to_agent(simple_command("GetState", ""))));
            for c in ["GenerateCert", "CheckIn", "RemoveCert", "GetStateX"] {
                assert!(changes_something(m, &to_agent(simple_command(c, ""))), "{c}");
            }
        }
    }

    #[tokio::test]
    async fn registering_goes_only_through_account_services() {
        let ways = ["SendToDevice", "SendToDeviceAsync", "SendToDeviceUsingC4i", "senDtoDevice"];
        let odd = [
            "<devicecommand><command >RemoveCert</command></devicecommand>",
            "<devicecommand><command>&#82;emoveCert</command></devicecommand>",
            "<devicecommand><command><![CDATA[RemoveCert]]></command></devicecommand>",
        ];
        for m in ways {
            for c in ["GenerateCert", "RemoveCert", "CheckIn", "removecert", "GenerateCertFromUserPass"] {
                assert!(harm(m, &to_agent(simple_command(c, ""))).is_some(), "{m} {c}");
            }
            for x in odd {
                assert!(harm(m, &to_agent(x.into())).is_some(), "{m} {x}");
            }
            assert!(harm(m, &to_agent(simple_command("GetState", ""))).is_none());
        }
        let by_file = [Param::string("c4i_name", "control4_agent_remoteaccess.c4i"), Param::raw("data", simple_command("CheckIn", ""))];
        assert!(harm("SendToDeviceUsingC4i", &by_file).is_some());
        // Not as a step that is programmed and then runs by itself, either.
        assert!(harm("ExecuteCommand", &to_agent(simple_command("RemoveCert", ""))).is_some());
        // A project with such words in it can still be put back.
        assert!(harm("Download", &[Param::raw("currentstate", "<currentstate><f>control4_agent_remoteaccess.c4i</f><command>CheckIn</command></currentstate>")]).is_none());
        // Another driver may have a command "CheckIn".
        assert!(harm("SendToDevice", &[Param::number("iddevice", 40), Param::raw("data", simple_command("CheckIn", ""))]).is_none());
        ACCOUNT_SERVICES
            .scope((), async {
                for c in ["GenerateCert", "RemoveCert", "CheckIn"] {
                    assert!(harm("SendToDevice", &to_agent(simple_command(c, ""))).is_none(), "{c}");
                }
                assert!(harm("SendToDevice", &to_agent(simple_command("GenerateCertFromUserPass", ""))).is_some());
                // What is started from there does not inherit it.
                assert!(tokio::spawn(async { harm("SendToDevice", &to_agent(simple_command("RemoveCert", ""))).is_some() }).await.unwrap());
            })
            .await;
        assert!(harm("SendToDevice", &to_agent(simple_command("RemoveCert", ""))).is_some());
    }

    /// Every form a checker got through with on sealed controllers (2026-12-24), and its neighbours.
    #[test]
    fn a_disguised_registration_is_not_sent() {
        let esc = crate::xml::esc;
        let x = simple_command("RemoveCert", "");
        let odd = x.replace("<command>", "<command >");
        let split = x.replace("RemoveCert", "Remove<!-- -->Cert");
        let forms = [
            esc(&x),
            esc(&esc(&odd)),
            format!("<![CDATA[{odd}]]>"),
            format!("<![CDATA[{}]]>", esc(&odd)),
            esc(&odd.replace("RemoveCert", "&#x52;emove&#67;ert")),
            split.clone(),
            esc(&split),
            esc(&x.replace("RemoveCert", "Remove<![CDATA[Cert]]>")),
            x.replace("<command>", "<command a=\">\" >"),
            format!("{odd}<"),
            format!("<a/>{odd}"),
        ];
        let agent = |id: &str, ty: &str, raw: bool, v: &str| vec![Param::number("iddevice", id), Param { name: "data".into(), ty: ty.into(), value: v.into(), raw }];
        for f in &forms {
            for m in ["SendToDevice", "SendToDeviceAsync", "SendToDeviceUsingC4i", "AddCodeItem", "ModifyCodeItem", "NoSuchMethod"] {
                for (ty, raw) in [("string", true), ("xml", false), ("string", false)] {
                    assert!(harm(m, &agent("100117", ty, raw, f)).is_some(), "{m} {ty} {raw} {f}");
                }
            }
            // The check of a look-only system does not take it for a read either, also not beside a question.
            for v in [f.clone(), format!("{f}{}", simple_command("GetState", ""))] {
                assert!(changes_something("SendToDevice", &agent("100117", "string", true, &v)), "{v}");
            }
        }
        // To the agent goes only what is known to be a question, whatever way its number is written.
        for id in ["100117", "0100117", "+100117"] {
            for v in ["", "<x/>", "<devicecommand><command>RemoveCer</command></devicecommand>", "<devicecommand><command>SET_X</command></devicecommand>", "<devicecommand/><devicecommand"] {
                assert!(harm("SendToDevice", &agent(id, "string", true, v)).is_some(), "{id} {v}");
            }
            for c in ["GetState", "CheckService", "GET_PROPERTIES"] {
                assert!(harm("SendToDeviceAsync", &agent(id, "string", true, &simple_command(c, ""))).is_none(), "{c}");
            }
        }
        // Data that ends its own parameter and names the agent after it.
        let out = format!("{}</param><param name=\"iddevice\" type=\"number\">100117", simple_command("CheckOut", ""));
        assert!(harm("SendToDevice", &agent("40", "string", true, &out)).is_some());
        // A second call behind the first, and a name that is more than a name.
        assert!(harm("GetItems", &[Param::raw("x", "</param></c4soap>\0<c4soap name=\"New\"/>")]).is_some());
        assert!(harm("GetItems", &[Param::number("a\" type=\"number\">1</param><param name=\"b", 1)]).is_some());
        // In Lua that a driver would run.
        let lua = |code: &str| harm("SendToDevice", &agent("40", "string", true, &agent_command("LUA_COMMANDS", &[("COMMANDS", code)])));
        assert!(lua("C4:SendToDevice(100117, \"RemoveCert\", {})").is_some() && lua("print(1 < 2)").is_none());
        // Words that only look like it.
        assert!(lua("RemoveCertificate()").is_none());
        assert!(harm("AddCodeItem", &agent("40", "string", true, &simple_command("CheckIn", ""))).is_none());
    }

    #[test]
    fn a_project_with_a_step_that_registers_is_not_put_back() {
        let project = |device: i64, cmd: &str| format!("<currentstate><c4i>control4_agent_remoteaccess.c4i</c4i><item><id>100117</id><name>RemoveCert</name></item><event><codeitem><id>0</id><device>0</device><cmdcond/><subitems><codeitem><id>1</id><device>{device}</device><cmdcond>{cmd}</cmdcond></codeitem></subitems></codeitem></event></currentstate>");
        let back = |p: String| harm("Download", &[Param::number("flags", 0), Param::raw("project", p)]);
        for c in ["RemoveCert", "GenerateCert", "GenerateCertFromUserPass", "CheckIn"] {
            let x = simple_command(c, "");
            for x in [x.clone(), x.replace("<command>", "<command >"), crate::xml::esc(&x), format!("<![CDATA[{x}]]>")] {
                assert!(back(project(100117, &x)).is_some(), "{x}");
                assert!(step_registers(100117, &x));
            }
        }
        // The agent is in every project, another driver may have a "CheckIn", and a name is no step.
        for c in ["ON", "CheckIn"] {
            assert!(back(project(40, &simple_command(c, ""))).is_none(), "{c}");
            assert!(!step_registers(40, &simple_command(c, "")));
        }
    }

    #[test]
    fn a_code_in_another_form_is_not_in_the_line_either() {
        let x = simple_command("GenerateCert", &cmd_param("Key", "4443332221", "STRING"));
        let lua = agent_command("LUA_COMMANDS", &[("COMMANDS", "C4:SendToDevice(100117, 'GenerateCert', {Key='4443332221'})")]);
        for v in [x.clone(), crate::xml::esc(&x), format!("<![CDATA[{x}]]>"), x.replace("<command>", "<command >"), lua] {
            for raw in [true, false] {
                let t = call_text(&[Param { raw, ..Param::string("data", v.clone()) }]);
                assert!(!t.contains("4443332221"), "{t}");
            }
        }
    }

    #[test]
    fn what_takes_a_controller_down_is_not_sent() {
        let n = |name: &str, v: i64| Param::number(name, v);
        assert!(harm("GetMediaByType", &[]).is_some() && harm("getmediabytype", &[n("x", 1)]).is_some());
        assert!(harm("GetMediaByType", &[n("type", 1)]).is_none() && harm("GetMediaByDevice", &[n("iddevice", 7), n("type", 1)]).is_none());
        assert!(harm("GetStoredVideo", &[n("type", 1)]).is_some());
        for m in ["AddMediaInfo", "ModifyMediaInfo", "RemoveMediaData", "RemoveMediaByDevice"] { assert!(harm(m, &[n("iddevice", 7)]).is_some() && harm(m, &[n("iddevice", 7), Param::string("type", "ALBUM")]).is_none(), "{m}"); }
        assert!(harm("EnableCodeItem", &[n("enabled", 1)]).is_some() && harm("EnableCodeItem", &[n("enable", 1)]).is_none());
        let say = |c: &str, p: String| harm("SendToDevice", &[n("iddevice", 1), Param::raw("data", simple_command(c, &p))]);
        assert!(say("add_announcement", cmd_param("name", "Dinner", "STRING")).is_some());
        assert!(say("add_announcement", cmd_param("data", "<announcement><rooms/></announcement>", "STRING")).is_none());
        assert!(say("SET_DEVICE_HIDDEN_STATE", cmd_param("PROXY_GROUP", "ALL", "STRING")).is_some());
        assert!(say("SET_DEVICE_HIDDEN_STATE", cmd_param("PROXY_GROUP", "OrderedWatchList", "STRING")).is_none());
        assert!(harm("GetItems", &[]).is_none() && say("ON", String::new()).is_none());
    }

    #[test]
    fn reads_pass_and_changes_do_not() {
        let id = [Param::number("iditem", 1)];
        for m in [
            "GetItems",
            "getitems",
            "Ping",
            "Upload",
            "EnableEvents",
            "IsProjectLocked",
            "GetMediaByDevice",
            "GetMediaByType",
            "GetMediaInfo",
            "GetZservers",
            "GetAllZigbeeNodes",
        ] {
            assert!(!changes_something(m, &id), "{m}");
        }
        for m in [
            "AddItem",
            "RemoveItem",
            "Download",
            "New",
            "SaveProject",
            "ExecuteCommand",
            "IdentifyDevice",
            "SendToSysman",
            "ClearZigbeeProject",
            "RemoveAllZigbeeNodes",
            "MoveMesh",
            "MoveZServer",
            "SetAllZigbeeChannel",
            "SendToMediaSessionManager",
            "AddMediaInfo",
            "RemoveMediaByDevice",
            "NoSuchMethod",
        ] {
            assert!(changes_something(m, &id), "{m}");
        }
    }

    #[test]
    fn device_commands_are_judged_by_their_name() {
        let send = |xml: String| vec![Param::number("iddevice", 5), Param::raw("data", xml)];
        assert!(!changes_something(
            "SendToDevice",
            &send(agent_command("GET_SCENE_LIST", &[]))
        ));
        assert!(changes_something("SendToDevice", &send(simple_command("ON", ""))));
        assert!(changes_something(
            "SendToDevice",
            &send(agent_command(
                "EDIT_SCENE",
                &[("SCENE_XML", "<command>GET_SCENE</command>")]
            ))
        ));
        assert!(
            changes_something("SendToDevice", &send("<x/>".into())),
            "no command at all is not known to be a read"
        );
        assert!(changes_something(
            "SendToDevice",
            &send("<a><command>GET_X</command><command>OFF</command></a>".into())
        ));
    }

    #[test]
    fn a_secret_setting_is_not_in_the_line() {
        let xml = simple_command(
            "UPDATE_PROPERTY",
            &(cmd_param("Name", "Password", "STRING") + &cmd_param("Value", "hunter2-Zebra", "STRING")),
        );
        let t = call_text(&[Param::number("iddevice", 5), Param::raw("data", xml)]);
        assert!(t.contains("UPDATE_PROPERTY") && t.contains("Name=Password"), "{t}");
        assert!(!t.contains("Zebra"), "{t}");
        let t = call_text(&[Param::raw(
            "data",
            simple_command("SET_LEVEL", &cmd_param("LEVEL", 50, "INTEGER")),
        )]);
        assert_eq!(t, "data=SET_LEVEL LEVEL=50");
        assert_eq!(call_text(&[Param::string("name", "Den")]), "name=Den");
        assert!(!call_text(&[Param::string("password", "hunter2-Zebra")]).contains("Zebra"));
    }

    #[test]
    fn hosts_are_marked_by_name() {
        assert!(!is_host_read_only("guard-test.example"));
        set_host_read_only("Guard-Test.example", true);
        assert!(is_host_read_only("guard-test.example"));
        set_host_read_only("guard-test.example", false);
        assert!(!is_host_read_only("guard-test.example"));
    }
}
