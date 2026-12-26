//! What the agents bring to scripts beside their timers, schedule, macros and scenes (those are in `actions.rs`):
//! announcements, messages, waking and sleeping, media scenes, buttons of one's own, guest services, the history,
//! backups, and a camera on the screens. Names, numbers and sentences are Composer Pro's (`control4_agent_*.c4a.dll`).
use c4_ctx::c4_core::xml::{Element, esc};
use c4_ctx::{AreaError, AreaResult, Value, json};

use crate::actions::Proj;
use crate::model::CmdCond;
use crate::proxies::{Cmp, Kind, Row, cmd, fixed, get, list, prm, row, yes};

/// Agents that are asked for their list, and how.
pub(crate) const LISTS: &[(&str, &str)] = &[
    (WAKE, "GET_WAKEUPGOODNIGHTSCENE_LIST"), (EMAIL, "GET_TEMPLATE_LIST"), (MEDIA, "GET_SCENE_LIST"), (BUTTONS, "GET_ALL_SCREENS"), (SERVICES, "GET_ALL_SERVICES"), (INTERCOM, "GET_COMMSERVER_EVENTS"),
];
const WAKE: &str = "control4_agent_wakeup_goodnight.c4i";
pub(crate) const EMAIL: &str = "control4_agent_emailnotification.c4i";
const MEDIA: &str = "control4_agent_audioscenes.c4i";
const BUTTONS: &str = "control4_agent_custombuttons.c4i";
const SERVICES: &str = "control4_agent_services.c4i";
pub(crate) const INTERCOM: &str = "control4_agent_videointercom.c4i";
const HISTORY: &str = "control4_agent_history.c4i";
const BACKUP: &str = "control4_agent_backup.c4i";
const NAVIGATION: &str = "control4_agent_navigation.c4i";

type Choices = Vec<(String, String)>;
fn number(e: &Element, n: &str) -> Option<i64> { get(e, n).parse().ok() }
fn found<'a>(p: &'a Proj, file: &str, one: &'a str) -> Vec<&'a Element> { p.agents.lists.get(file).map(|l| l.iter(one).collect()).unwrap_or_default() }
/// What the entries of an agent's list are called.
pub(crate) fn entry(file: &str) -> Option<&'static str> {
    Some(match file { WAKE => "a wake-up", MEDIA => "a media scene", BUTTONS => "a button of your own", SERVICES => "a guest service", INTERCOM => "an event of the communication server", _ => return None })
}
/// The rooms that wake: `(its number, the room, its name)`.
fn wakes(p: &Proj) -> Vec<(i64, i64, String)> {
    found(p, WAKE, "scene").into_iter().filter_map(|s| { let room = number(s, "roomid")?; Some((number(s, "id")?, room, p.names.item_name(room).unwrap_or("a room that is gone").to_string())) }).collect()
}
/// The buttons of one's own: `(number, name, screen, room)`; room 0 is every room.
fn buttons(p: &Proj) -> Vec<(i64, String, String, i64)> {
    found(p, BUTTONS, "screen").into_iter().flat_map(|s| s.iter("button").filter_map(move |b| Some((number(b, "id")?, get(b, "name"), get(s, "name"), number(s, "roomid").unwrap_or(0))))).collect()
}
fn room_or(p: &Proj, room: i64, all: &str) -> String { if room == 0 { all.into() } else { p.names.item_name(room).unwrap_or("a room that is gone").into() } }
fn named(p: &Proj, file: &str, one: &str, id: &str) -> Vec<(i64, String)> { found(p, file, one).into_iter().filter_map(|e| Some((number(e, id)?, get(e, "name")))).collect() }
fn parts(p: &Proj, file: &str) -> Choices {
    let mut l: Choices = p.items.all().iter().filter(|n| n.item_type == 7 && n.driver_file.as_deref() == Some(file)).map(|n| (n.id.to_string(), p.names.device_path(n.id))).collect();
    l.sort_by_key(|c| c.1.to_lowercase());
    l
}

pub(crate) fn rows(p: &Proj, file: &str) -> Vec<Row> {
    match file {
        "control4_agent_adv_lighting.c4i" => {
            let scenes: Choices = p.agents.scenes.iter().map(|(i, n)| (i.to_string(), n.clone())).collect();
            [("SCENE_ACTIVE", "A lighting scene is active", "Active"), ("SCENE_INACTIVE", "A lighting scene is not active", "Inactive")]
                .map(|(name, label, how)| row(true, name, "Lighting scenes", label, &format!("Lighting Scene \"SCENE_ID={{#0}}\" is {how}"), Cmp::No, vec![list("SCENE_ID", "Scene", "INT", scenes.clone())]).of("SCENE_ID")).into()
        }
        WAKE => {
            let all = wakes(p);
            let scene = || list("sceneid", "Room", "INTEGER", all.iter().map(|w| (w.0.to_string(), w.2.clone())).collect());
            // Stored under the number of the wake, sent with the number of the room.
            let room = || list("room", "Room", "INTEGER", all.iter().map(|w| (format!("{},{}", w.0, w.1), w.2.clone())).collect()).sent(",ROOMID");
            let nothing = || fixed("ID", "INTEGER", "0");
            const G: &str = "Wake and sleep";
            vec![
                cmd("EXECUTE_WAKEUP", G, "Wake a room now", "Execute wake in {0}", vec![scene()]).of("sceneid"),
                cmd("EXECUTE_GOODNIGHT", G, "Let a room fall asleep now", "Execute sleep in {0}", vec![scene()]).of("sceneid"),
                cmd("ENABLE_WAKEUP", G, "Switch the wake-up of a room on", "Enable Wake in {0}", vec![room()]).of("room"),
                cmd("DISABLE_WAKEUP", G, "Switch the wake-up of a room off", "Disable Wake in {0}", vec![room()]).of("room"),
                cmd("ENABLE_ALL_WAKEUPS", G, "Switch every wake-up on", "Enable all Wakes", vec![]),
                cmd("DISABLE_ALL_WAKEUPS", G, "Switch every wake-up off", "Disable all Wakes", vec![]),
                cmd("RESET_ALL", G, "Set wake and sleep back to how they were set up", "Reset all Wake and Sleep settings", vec![]),
                row(true, "WAKEUP_ENABLED", G, "The wake-up of a room is on", "Wake in {0} is enabled", Cmp::No, vec![nothing(), room()]).of("room"),
                row(true, "WAKEUP_DISABLED", G, "The wake-up of a room is off", "Wake in {0} is disabled", Cmp::No, vec![nothing(), room()]).of("room"),
                row(true, "ALL_WAKEUPS_ENABLED", G, "Every wake-up is on", "all Wakes are enabled", Cmp::No, vec![nothing()]),
                row(true, "ALL_WAKEUPS_DISABLED", G, "Every wake-up is off", "all Wakes are disabled", Cmp::No, vec![nothing()]),
            ]
        }
        MEDIA => {
            let all: Choices = named(p, MEDIA, "scene", "sceneid").into_iter().map(|(i, n)| (i.to_string(), n)).collect();
            let mut rooms: Choices = vec![("0".into(), "Last Selected Room".into())];
            for r in found(p, MEDIA, "scene").into_iter().flat_map(|s| s.find_all("rooms/room")).filter_map(|r| number(r, "deviceid")) {
                if !rooms.iter().any(|x| x.0 == r.to_string()) { rooms.push((r.to_string(), room_or(p, r, ""))) }
            }
            let scene = |ty| list("SCENE_ID", "Scene", ty, all.clone());
            const G: &str = "Media scenes";
            vec![
                cmd("ACTIVATE_SCENE", G, "Start a media scene", "Activate scene '{0}' based on {1}", vec![scene("INT"), list("START_ROOM", "Plays what plays in", "INT", rooms.clone())]).of("SCENE_ID"),
                cmd("DEACTIVATE_SCENE", G, "Stop a media scene", "Deactivate scene '{0}'", vec![scene("INT"), fixed("START_ROOM", "INT", "0")]).of("SCENE_ID"),
                cmd("TOGGLE_SCENE", G, "Toggle a media scene", "Toggle scene '{0}' based on {1}", vec![scene("INT"), list("START_ROOM", "Plays what plays in", "INT", rooms)]).of("SCENE_ID"),
                row(true, "IS_ACTIVATED", G, "A media scene plays", "{0} is Activated.", Cmp::No, vec![scene("STRING")]).of("SCENE_ID"),
                row(true, "IS_DEACTIVATED", G, "A media scene does not play", "{0} is Deactivated.", Cmp::No, vec![scene("STRING")]).of("SCENE_ID"),
            ]
        }
        BUTTONS => {
            let all: Choices = buttons(p).into_iter().map(|(id, name, screen, room)| (id.to_string(), format!("'{name}' of menu '{screen}' in {}", room_or(p, room, "All Rooms")))).collect();
            [("PRESS_BUTTON", "Press one of your own buttons", "Press"), ("RELEASE_BUTTON", "Release one of your own buttons", "Release")]
                .map(|(name, label, how)| cmd(name, "Custom buttons", label, &format!("{how} the custom item {{0}}"), vec![list("ID", "Button", "INTEGER", all.clone())]).of("ID")).into()
        }
        SERVICES => {
            let all: Choices = found(p, SERVICES, "guest_service").into_iter().filter_map(|s| Some((format!("{},{}", number(s, "id")?, get(s, "operarequest")), get(s, "name")))).collect();
            [("SEND_REQUEST_EVENT", "Ask for a service", "Request"), ("SEND_CANCEL_EVENT", "Cancel a service", "Cancel")]
                .map(|(name, label, how)| cmd(name, "Guest services", label, &format!("{how} {{0}}"), vec![list("service", "Service", "INTEGER,STRING", all.clone()).sent("id,operarequest")]).of("service")).into()
        }
        INTERCOM => vec![cmd("SEND_REMOTE_EVENT", "Communication server", "Send an event to the communication server", "Send event {0} to the Communication Server",
            vec![list("event", "Event", "INTEGER,STRING", named(p, INTERCOM, "event", "id").into_iter().map(|(i, n)| (format!("{i},{n}"), n)).collect()).sent("id,name")])],
        HISTORY => {
            let text = |name, label| prm(name, label, "STRING", Kind::Plain(crate::screens::SPOILS));
            vec![cmd("RECORD_HISTORICAL_EVENT", "History", "Write something into the history", "Record '{0}' history for: '{1}' with Category: '{2}' Sub-category: '{3}' Type: '{4}'", vec![
                list("SEVERITY", "How bad", "STRING", ["Info", "Warning", "Critical"].map(|s| (s.to_string(), s.to_string())).into()),
                text("FULLY_QUALIFIED_NAME", "Name"), text("CATEGORY", "Category"), text("SUBCATEGORY", "Sub-category"), text("TYPE", "Type"), text("DESCRIPTION", "Description"),
            ]).of("1")]
        }
        BACKUP => vec![cmd("CREATE_AND_UPLOAD_BACKUP", "Backup", "Make a backup", "Backup", vec![fixed("BACKUP_XML", "XML", "<backup/>")]).of("1")],
        NAVIGATION => {
            let screens = std::iter::once((String::new(), "ALL navigators".to_string())).chain(parts(p, "uidevice.c4i")).collect();
            let times = [("30", "30 seconds"), ("45", "45 seconds"), ("60", "1 minute"), ("120", "2 minutes"), ("180", "3 minutes"), ("300", "5 minutes"), ("600", "10 minutes")].map(|(v, l)| (v.to_string(), l.to_string())).into();
            let cameras = parts(p, "camera.c4i");
            let no = cameras.is_empty().then_some("There is no camera in this project.");
            vec![Row { no, ..cmd("JUMP_TO_DEVICE", "Screens", "Show a camera on the screens", "Jump to camera {0} in {1} for {2}", vec![list("DEVICE_ID", "Camera", "STRING", cameras), list("NAV_IDS", "On", "STRING", screens), list("TIMEOUT", "For", "STRING", times)]) }]
        }
        _ => vec![],
    }
}

/// The events of an agent: `(number, sentence, group)`. `None`: this one is not here.
pub(crate) fn events(p: &Proj, file: &str) -> Option<Vec<(i64, String, String)>> {
    let mut o: Vec<(i64, String, String)> = vec![];
    let mut add = |id: i64, text: String, group: &str| o.push((id, text, group.to_string()));
    match file {
        "control4_agent_announcements.c4i" => {
            for (id, name) in &p.agents.announcements {
                add(*id, format!("When announcement '{name}' executes"), name);
                add(id + 50_000, format!("When announcement '{name}' completes"), name);
            }
            add(0, "When any announcement executes".into(), "Any");
            add(50_000, "When any announcement completes".into(), "Any");
        }
        WAKE => {
            for (id, room, name) in wakes(p) {
                add(id, format!("When the wake is executed in {name}"), &name);
                add(id + 10_000, format!("When the sleep is executed in {name}"), &name);
                add(room + 60_000, format!("When the Wake in {name} is enabled"), &name);
                add(room + 70_000, format!("When the Wake in {name} is disabled"), &name);
            }
            add(50_000, "When all Wakes are Enabled".into(), "All");
            add(50_001, "When all Wakes are Disabled".into(), "All");
        }
        "control4_agent_notification.c4i" => add(1, "When push notification is sent".into(), "Messages"),
        EMAIL => add(1, "When email notification is sent".into(), "Messages"),
        MEDIA => for (id, name) in named(p, MEDIA, "scene", "sceneid") {
            for (base, how) in [(1000, "activates"), (2000, "deactivates"), (0, "changes")] { add(base + id, format!("When media scene '{name}' {how}"), &name) }
        },
        BUTTONS => for (id, name, screen, room) in buttons(p) {
            for (n, how) in [(id, "pressed"), (id + 1, "released")] { add(n, format!("When button '{name}' of menu '{screen}' in {} is {how}", room_or(p, room, "All Rooms")), &screen) }
        },
        SERVICES => for (id, name) in named(p, SERVICES, "guest_service", "id") {
            add(id, format!("When {name} is requested."), &name);
            add(id + 10_000, format!("When {name} is canceled."), &name);
        },
        INTERCOM => {
            for (id, name) in named(p, INTERCOM, "event", "id") { add(id, format!("When remote event {name} is received"), "Communication server") }
            // The buttons of outside door stations: four numbers for each, from the first on.
            for e in found(p, crate::screens::WHO, "exdevice").into_iter().filter(|e| yes(e, "isDoorStation")) {
                let Some(id) = number(e, "deviceId") else { continue };
                for b in (1..=2).filter(|b| yes(e, &format!("useCustomButton{b}"))) {
                    for (n, how) in [(b, "pressed"), (b + 2, "released")] { add(4 * (id - 101_001) + n, format!("When External Device '{}' Custom Button '{}' is {how}", get(e, "callerId"), get(e, &format!("customButton{b}Label"))), "Outside devices") }
                }
            }
        }
        BACKUP => for (id, how) in [(5, "backup starts"), (1, "backup succeeds"), (2, "backup fails"), (6, "restore starts"), (3, "restore succeeds"), (4, "restore fails")] { add(id, format!("When {how}"), "Backup") },
        _ => return None,
    }
    Some(o)
}

/// The messages of the Email agent. A script line keeps its own copy of the text.
pub(crate) fn mails(p: &Proj) -> Choices { named(p, EMAIL, "template", "templateid").into_iter().map(|(i, n)| (i.to_string(), n)).collect() }
/// `(command, sentence)` of an email. `v`: a message of the agent (`id`), or `to`, `subject` and `body`.
pub(crate) fn mail(p: &Proj, key: &str, v: &Value) -> AreaResult<(String, String)> {
    let given = |k: &str| v[k].as_str().map(|t| t.trim().to_string()).unwrap_or_default();
    let (id, to, subject, body) = if key == "email.send" {
        let id = given("id");
        let t = found(p, EMAIL, "template").into_iter().find(|t| get(t, "templateid") == id).ok_or_else(|| AreaError::not_found("That is no longer in the agent's list."))?;
        let e = t.child("email").unwrap_or(t);
        (id, get(e, "to"), get(e, "subject"), get(e, "body"))
    } else { (Some(given("id")).filter(|i| !i.is_empty()).unwrap_or("0".into()), given("to"), given("subject"), given("body")) };
    if to.is_empty() || !to.split([',', ';']).all(|a| a.trim().split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.contains(['@', ' ']))) { return Err(AreaError::bad_request("Say who gets it, for example name@example.com. Put a comma between several.")) }
    let inner = format!("<template><templateid>{id}</templateid><name></name><email><to>{}</to><subject>{}</subject><body>{}</body><timestamp>1</timestamp></email></template>", esc(&to), esc(&subject), esc(&body));
    let one = |n: &str, ty: &str, v: &str| format!("<param><name>{n}</name><value type=\"{ty}\"><static>{v}</static></value></param>");
    let params = one("EMAIL_XML", "XML", &inner) + &one("TO", "STRING", &esc(&to)) + &one("SUBJECT", "STRING", &esc(&subject));
    Ok((c4_ctx::c4_core::payload::device_command("SEND_EMAIL", &params, "agent", "1"), format!("Email Notification to '{to}' with subject as : '{subject}'")))
}
/// The fields of a stored email.
pub(crate) fn mail_of(c: &CmdCond) -> Option<Value> {
    let e = Element::parse(&c.params.iter().find(|x| x.name == "EMAIL_XML")?.value).ok()?;
    let m = e.child("email")?;
    Some(json!({ "id": get(&e, "templateid"), "to": get(m, "to"), "subject": get(m, "subject"), "body": get(m, "body") }))
}
