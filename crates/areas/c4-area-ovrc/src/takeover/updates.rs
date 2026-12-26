//! Updates: the firmware of a device and the OS of a controller (`native/OVRC-FULL.md`, slice 4). No older version may go back
//! on, so everything that starts or stops one is for a person only, who types the name. One device at a time, and nothing at all
//! while the last one is not back. The calls and their fields are the ones of OvrC's own page (`index-Ck7gTyar.js`, December
//! 2026); nobody on our side has ever sent one.

use super::change::What;
use super::seen::carries;
use super::{is, told, Todo as Any};
use crate::house::{is_controller, kind, mine, name, number, rows, text, time, Line, Place};
use crate::way::Tries;
use crate::wire::{Call, Ext, Id};
use crate::{control4::Role, now, soft, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::time::Duration;
use tokio::time::Instant;

#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    Start { device: Id },
    Stop { device: Id },
    Os { device: Id },
    OsStop { device: Id },
}
impl Todo {
    pub fn op(&self) -> &'static str {
        match self {
            Todo::Start { .. } => "update_start",
            Todo::Stop { .. } => "update_stop",
            Todo::Os { .. } => "os_update",
            Todo::OsStop { .. } => "os_stop",
        }
    }
    pub fn device(&self) -> &Id {
        match self {
            Todo::Start { device } | Todo::Stop { device } | Todo::Os { device } | Todo::OsStop { device } => device,
        }
    }
}
pub(super) fn from(op: &str, a: &Args) -> AreaResult<Option<Todo>> {
    let device = || Id::new(a.str("device")?);
    Ok(Some(match op {
        "update_start" => Todo::Start { device: device()? },
        "update_stop" => Todo::Stop { device: device()? },
        "os_update" => Todo::Os { device: device()? },
        "os_stop" => Todo::OsStop { device: device()? },
        _ => return Ok(None),
    }))
}

/// OvrC's page says ten minutes for a device, and a Control4 system can take hours.
const DEVICE: Duration = Duration::from_secs(20 * 60);
const SYSTEM: Duration = Duration::from_secs(4 * 3600);

/// The last update that was started from here, until it is seen back.
#[derive(Clone)]
pub struct Last {
    device: Id,
    name: String,
    place: String,
    to: String,
    when: Instant,
    system: bool,
}

/// Is an update waiting or running on this device? `None`: OvrC names a state this program does not know.
fn how(v: &Value) -> (bool, bool) {
    let s = text(v, "firmwareUpdateStatus").unwrap_or_default().to_ascii_uppercase();
    let run = v.get("control4OsUpdate").is_some_and(|r| is(r, "active") == Some(true));
    (s == "WAITING", s == "IN-PROGRESS" || run)
}
/// Nothing else is done with a device meanwhile.
pub fn updating(v: &Value) -> bool {
    let (waits, runs) = how(v);
    waits || runs
}
pub const BUSY: &str = "An update runs on it, or waits to begin. Leave it alone until that is over: a restart in the middle can break it.";

/// What there is for a device.
struct Fw {
    now: Option<String>,
    new: Option<String>,
    url: Option<String>,
    notes: Option<String>,
}
impl Fw {
    fn of(v: &Value, d: &Value) -> Fw {
        let up = &v["upgrade"];
        Fw { now: text(&v["current"], "version").or_else(|| text(d, "firmware")), new: text(up, "version"), url: text(up, "url"), notes: text(up, "releaseNotes") }
    }
    /// The version and its address, when it is another one than the device has. As OvrC's page decides it.
    fn next(&self) -> Option<(&String, &String)> {
        self.new.as_ref().zip(self.url.as_ref()).filter(|(n, _)| Some(*n) != self.now.as_ref())
    }
    fn told(&self) -> Value {
        // OvrC has a text there, or the address of one.
        let link = self.notes.as_ref().filter(|n| n.starts_with("https://") && !n.contains(char::is_whitespace) && !n.contains('<'));
        json!({ "now": self.now, "new": self.next().map(|n| n.0), "notes": self.notes.as_ref().filter(|_| link.is_none()).map(|n| n.chars().take(3000).collect::<String>()), "notes_link": link })
    }
}

/// The stages of an update of the OS, in words.
fn stage(s: &str) -> &'static str {
    match s {
        "QUEUED" => "It waits for its turn",
        "CHECKING" => "OvrC checks the controller",
        "BACKING_UP" => "OvrC makes a backup",
        "STARTING" => "It begins",
        "DOWNLOADING" => "The new version is loaded",
        "INSTALLING" => "It is being installed. The controller may say nothing for 15 minutes or more: that is usual",
        "RESTARTING" => "The controller starts again",
        "FINISHING" => "It looks whether everything is there",
        "RETRY_WAIT" => "It did not work yet. OvrC tries it again by itself",
        "DONE" => "It is over",
        _ => "It runs",
    }
}
fn result(r: &str) -> &'static str {
    match r {
        "SUCCEEDED" => "The update is done.",
        "PARTIAL" => "The controller has the new version, but not everything that belongs to it. Update again for the rest.",
        "FAILED" => "The update did not work.",
        "UNCONFIRMED" => "It is not known whether the update worked. Look at the version of the controller.",
        "CANCELED" => "The update was stopped.",
        _ => "The update is over.",
    }
}
/// What OvrC gives as the reason, with its next step.
fn cause(v: &Value) -> Option<String> {
    let c = v.get("cause").filter(|c| c.is_object())?;
    let all: Vec<String> = [text(c, "message"), text(c, "nextStep")].into_iter().flatten().collect();
    (!all.is_empty()).then(|| all.join(" "))
}

/// An update of the OS that runs, or the last one.
struct Run {
    id: Option<Ext>,
    over: bool,
    can_stop: bool,
    told: Value,
}
fn run_in(v: &Value) -> Option<Run> {
    let u = v.get("update").filter(|u| u.is_object())?;
    let over = is(u, "final") == Some(true);
    let at = text(u, "stage").unwrap_or_default().to_ascii_uppercase();
    let end = text(&u["outcome"], "result").map(|r| r.to_ascii_uppercase());
    let stopping = is(u, "cancelRequested") == Some(true);
    let says = match &end {
        Some(r) if over => [Some(result(r).to_string()), cause(&u["outcome"])].into_iter().flatten().collect::<Vec<_>>().join(" "),
        _ if stopping && is(u, "cancelDeclined") != Some(true) => "OvrC was asked to stop it, and has not said yet whether it does.".into(),
        _ => format!("{}.", stage(&at)),
    };
    let gear: Vec<Value> = u.get("devices").and_then(Value::as_array).into_iter().flatten().map(|d| {
        let state = text(d, "state").unwrap_or_default().to_ascii_uppercase();
        let word = match state.as_str() {
            "OFFLINE" => "Offline",
            "WAITING" | "WAITING_FOR_OTHERS" => "Waits",
            "UPDATING" => "Updating",
            "RESTARTING" => "Starts again",
            "CONFIRMING" | "FINALIZING" => "Being checked",
            "UPDATED" => "Done",
            "FAILED" => "Did not work",
            "UNCONFIRMED" => "Not known",
            "CANCELED" => "Stopped",
            _ => "Not known",
        };
        json!({ "name": text(d, "name"), "main": text(d, "role").is_some_and(|r| r.eq_ignore_ascii_case("primary")), "state": word, "percent": number(d, "percent").filter(|_| is(d, "progressReported") != Some(false)), "version": text(d, "version") })
    }).collect();
    Some(Run {
        id: text(u, "id").and_then(|i| Ext::new(&i).ok()),
        over,
        can_stop: !over && is(u, "canCancel") == Some(true),
        told: json!({ "over": over, "to": text(u, "targetVersion"), "from": text(u, "fromVersion"), "stage": at, "says": says, "good": end.map(|r| r == "SUCCEEDED"), "devices": gear, "heard": time(u.get("lastHeardAt")), "can_stop": !over && is(u, "canCancel") == Some(true) }),
    })
}

/// Everything about the OS of one controller.
struct Os {
    v: Value,
    place: Place,
    at: Id,
    fw: Fw,
    run: Option<Run>,
    /// OvrC's newer way, which says how far it is.
    new_way: bool,
    /// The controller itself has it already, and only those that belong to it do not.
    only_others: bool,
    others: Vec<Value>,
    in_the_way: Vec<String>,
    warning: Option<String>,
    full: bool,
    why_not: Option<(&'static str, String)>,
}

impl Desk {
    pub(super) async fn updates_do(&self, t: &Todo, said: Option<String>) -> AreaResult {
        match t {
            Todo::Start { device } => self.update_start(t, device, said).await,
            Todo::Stop { device } => self.update_stop(t, device, said).await,
            Todo::Os { device } => self.os_update(t, device, said).await,
            Todo::OsStop { device } => self.os_stop(t, device, said).await,
        }
    }
    fn ask_update(&self, t: &Todo, said: &Option<String>, name: &str, says: &str, warnings: Vec<String>) -> AreaResult<()> {
        self.asked(&Any::Update(t.clone()), said, name, says, warnings, Some(name.to_string()))
    }

    /// What is out of date in a house: OvrC's own list says it. The gear the house hangs on stands last.
    pub(super) async fn updates(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        let p = self.place(&l).await?;
        let g = self.device_rows(&l, a.bool_or("again", false)?).await?;
        let mut list = Vec::new();
        for d in rows(&g.v, &["items"])?.iter().filter(|d| mine(d)) {
            let (waits, runs) = how(d);
            let there = is(d, "isFirmwareUpdateAvailable") == Some(true) || is(d, "hasFirmwareUpdate") == Some(true);
            if !there && !waits && !runs {
                continue;
            }
            let (k, word) = kind(d);
            let os = is_controller(d) || text(d, "updateType").as_deref() == Some("C4_OS");
            let alone = carries(&k);
            let line = Line::of(d);
            let state = if runs { "running" } else if waits { "waiting" } else { "ready" };
            list.push((os, alone, json!({ "device": text(d, "deviceId"), "name": name(d), "kind": k, "kind_name": word, "now": text(d, "firmware"), "os": os, "last": alone, "state": state, "answers": line == Line::Online, "why_not": (line != Line::Online).then(|| line.says()) })));
        }
        list.sort_by(|a, b| (a.0, a.1, a.2["name"].as_str().unwrap_or("").to_lowercase()).cmp(&(b.0, b.1, b.2["name"].as_str().unwrap_or("").to_lowercase())));
        let says = match list.len() {
            0 => "Everything here has the newest version OvrC knows.",
            _ => "One after the other, from the top down. What the house is online with comes last, and the controller at the very end.",
        };
        Ok(json!({ "at": g.at, "location": { "id": p.id, "name": p.name, "customer": p.customer }, "updates": list.into_iter().map(|x| x.2).collect::<Vec<_>>(), "says": says }))
    }

    async fn firmware_of(&self, id: &Id, d: &Value, fresh: bool) -> AreaResult<Fw> {
        let g = self.got(&format!("firmware:{id}"), 300, fresh, Call::Firmware(id.clone()), Tries::Patient).await?;
        Ok(Fw::of(super::layer(&g.v), d))
    }

    /// Why this device cannot be updated now, by what is known about it alone.
    fn not_now(v: &Value, fw: &Fw) -> Option<&'static str> {
        let (waits, runs) = how(v);
        if runs {
            Some("An update runs on it right now. Leave it alone until it is back: at most ten minutes for a device.")
        } else if waits {
            Some("Its update waits to begin.")
        } else if !mine(v) {
            Some("The hub only saw this device on the network. OvrC cannot update it.")
        } else if fw.next().is_none() {
            Some("It has the newest version OvrC knows.")
        } else if Line::of(v) != Line::Online {
            Some("It is not fully online in OvrC. An update that loses its line in the middle can break it, so it has to wait.")
        } else {
            None
        }
    }

    pub(super) async fn update(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let again = a.bool_or("again", false)?;
        let d = self.details(&id, again).await?;
        let fw = self.firmware_of(&id, &d.v, again).await?;
        let os = is_controller(&d.v) || text(&d.v, "updateType").as_deref() == Some("C4_OS");
        let (waits, runs) = how(&d.v);
        let why = Self::not_now(&d.v, &fw).or(os.then_some("This is the OS of a controller. It has its own way: os_state."));
        let mut out = fw.told();
        for (k, v) in [("device", json!({ "id": id.as_str(), "name": name(&d.v) })), ("os", json!(os)), ("waiting", json!(waits)), ("running", json!(runs)), ("last", json!(carries(&kind(&d.v).0))), ("can", json!(why.is_none())), ("why_not", json!(why))] {
            out[k] = v;
        }
        Ok(out)
    }

    /// Never two houses at once, and never the next one while the last is not back.
    async fn nothing_else_runs(&self, id: &Id, place: &Place) -> AreaResult<()> {
        let last = self.engine.takeover.lock().unwrap().updating.clone();
        if let Some(l) = last.filter(|l| l.when.elapsed() < if l.system { SYSTEM } else { DEVICE }) {
            let d = self.details(&l.device, true).await.ok();
            let back = d.is_some_and(|d| Line::of(&d.v) == Line::Online && !updating(&d.v) && (text(&d.v, "firmware").as_ref() == Some(&l.to) || ["COMPLETE", "FAILED"].contains(&text(&d.v, "firmwareUpdateStatus").unwrap_or_default().to_ascii_uppercase().as_str())));
            if !back {
                return Err(AreaError::new(409, "one_at_a_time", "Another update that was started here is not back yet. One after the other: look at it first.").with_detail(json!({ "device": l.device.as_str(), "name": l.name, "place": l.place })));
            }
            self.engine.takeover.lock().unwrap().updating = None;
        }
        let here = self.device_rows(&Id::new(&place.id)?, true).await?;
        if let Some(d) = rows(&here.v, &["items"])?.iter().find(|d| text(d, "deviceId").as_deref() != Some(id.as_str()) && updating(d)) {
            return Err(AreaError::new(409, "one_at_a_time", "Another device of this house is being updated. One after the other: wait until it is back.").with_detail(json!({ "device": text(d, "deviceId"), "name": name(d) })));
        }
        Ok(())
    }
    fn started(&self, device: &Id, name: &str, place: &Place, to: &str, system: bool) {
        self.engine.takeover.lock().unwrap().updating = Some(Last { device: device.clone(), name: name.into(), place: place.to_string(), to: to.into(), when: Instant::now(), system });
    }

    async fn update_start(&self, t: &Todo, id: &Id, said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        if is_controller(&v) || text(&v, "updateType").as_deref() == Some("C4_OS") {
            return Err(AreaError::bad_request("This is the OS of a controller, and that is updated with os_update."));
        }
        let fw = self.firmware_of(id, &v, true).await?;
        if let Some(why) = Self::not_now(&v, &fw) {
            return Err(AreaError::conflict(why));
        }
        let Some((new, url)) = fw.next() else { return Err(AreaError::conflict("It has the newest version OvrC knows.")) };
        self.nothing_else_runs(id, &place).await?;
        let n = name(&v);
        let k = kind(&v).0;
        let mut says = format!("Update \"{n}\" at {place} from {} to {new}? It starts again, and is away for up to ten minutes. An older version may not go back on.", fw.now.as_deref().unwrap_or("a version OvrC does not name"));
        let mut warnings = vec![super::first_time("wait half an hour, look at the device, then call Snap One. Do not cut its power.")];
        if carries(&k) {
            says += " The house is cut off from the internet and from you while it does. If it does not come back, somebody has to go there.";
            warnings.push("Do everything else in this house first, and this one last and alone.".into());
        }
        self.ask_update(t, &said, &n, &says, warnings)?;
        let _busy = self.begin(id.as_str())?;
        let r = self.prepared(What::Firmware { device: id.clone(), url: url.clone() })?;
        // Written down before it goes out: also without a clear answer nothing else is started.
        self.started(id, &n, &place, new, false);
        let went = match self.send(r).await {
            Err(e) => {
                self.engine.takeover.lock().unwrap().updating = None;
                return Err(e);
            }
            Ok(w) => w,
        };
        self.stale(&[&format!("detail:{id}"), &format!("devices:{}", place.id), &format!("firmware:{id}")]);
        let after = self.details(id, true).await.ok();
        let seen = after.as_ref().map(|d| updating(&d.v));
        let says = match seen {
            Some(true) => "OvrC says it has begun. It is away for up to ten minutes. Do not cut its power.",
            _ => "Sent. OvrC does not show it as begun yet. Look at it in a minute, and do not cut its power.",
        };
        // Only the new version on the device proves it.
        Ok(told(&went, None, says, json!({ "device": id.as_str(), "name": n, "from": fw.now, "to": new, "running": seen })))
    }

    async fn update_stop(&self, t: &Todo, id: &Id, said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        match how(&v) {
            (_, true) => return Err(AreaError::conflict("It has begun already, and stopping it in the middle can break the device. Let it end.")),
            (false, _) => return Err(AreaError::conflict("No update waits on this device.")),
            _ => {}
        }
        let n = name(&v);
        let says = format!("Stop the update of \"{n}\" at {place} before it begins?");
        self.ask_update(t, &said, &n, &says, Vec::new())?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::FirmwareStop(id.clone()))?).await?;
        self.stale(&[&format!("detail:{id}"), &format!("devices:{}", place.id)]);
        let after = self.details(id, true).await.ok().map(|d| !updating(&d.v));
        if after == Some(true) {
            self.engine.takeover.lock().unwrap().updating.take_if(|l| l.device == *id);
        }
        let says = match after {
            Some(true) => "It is stopped. The device keeps the version it has.",
            Some(false) => "OvrC still shows it. Look again in a moment.",
            None => "It was sent. Look at the device in a moment.",
        };
        Ok(told(&went, after, says, json!({ "device": id.as_str() })))
    }

    // --------------------------------------------------------------- the OS of a controller

    async fn os_run(&self, id: &Id, fresh: bool) -> AreaResult<Option<Run>> {
        let g = soft(self.got(&format!("os-run:{id}"), 4, fresh, Call::OsRun(id.clone()), Tries::Once).await)?;
        Ok(g.and_then(|g| run_in(&g.v)))
    }

    async fn os_of(&self, id: &Id, fresh: bool) -> AreaResult<Os> {
        let d = self.details(id, fresh).await?;
        let v = d.v.clone();
        if !is_controller(&v) {
            return Err(AreaError::bad_request("Only a Control4 controller has this OS."));
        }
        let place = self.place_of(&v).await?;
        let at = Id::new(&place.id)?;
        let fw = self.firmware_of(id, &v, fresh).await?;
        let run = self.os_run(id, fresh).await?;
        let c = self.look_at(&at, id, fresh).await?;
        let list = self.device_rows(&at, false).await?;
        let behind = |d: &&Value| is_controller(d) && text(d, "c4ControllerRole").is_some_and(|r| r.eq_ignore_ascii_case("SECONDARY")) && is(d, "isFirmwareUpdateAvailable") == Some(true);
        let second = rows(&list.v, &["items"])?.iter().filter(behind).count();
        let main_needs = fw.next().is_some();
        let also = soft(self.got(&format!("os-devices:{id}"), 300, fresh, Call::OsDevices(id.clone()), Tries::Once).await)?;
        let others = also.iter().flat_map(|g| super::layer(&g.v).get("updateDevices").and_then(Value::as_array).into_iter().flatten()).map(|x| json!({ "name": text(x, "name"), "room": text(x, "roomName") })).collect();
        let (mut in_the_way, mut warning, mut full) = (Vec::new(), None, false);
        let mut asked = true;
        if let (Some(new), Some(url)) = (&fw.new, &fw.url) {
            let key = format!("os-limits:{id}");
            match soft(self.got(&key, 300, fresh, Call::OsLimits { device: id.clone(), version: new.clone(), url: url.clone() }, Tries::Once).await)? {
                Some(g) => {
                    let g = super::layer(&g.v);
                    let list = &g["restrictions"];
                    in_the_way = list.as_array().into_iter().flatten().filter_map(|r| r.as_str().map(str::to_string).or_else(|| text(r, "message"))).collect();
                    // One this program cannot read is still one.
                    if in_the_way.is_empty() && !list.is_null() && !list.as_array().is_some_and(Vec::is_empty) {
                        in_the_way.push("OvrC names a reason this program cannot read. Look at the controller on OvrC's own page.".into());
                    }
                    let w = &g["warning"];
                    let all: Vec<String> = [text(w, "message"), text(w, "nextStep")].into_iter().flatten().collect();
                    warning = (!all.is_empty()).then(|| all.join(" "));
                }
                None => asked = false,
            }
            let room = soft(self.got(&format!("cloud-room:{id}"), 300, fresh, Call::CloudRoom(id.clone()), Tries::Once).await)?;
            full = room.is_some_and(|g| is(super::layer(&g.v), "isAtStorageLimit") == Some(true));
        }
        let info = soft(self.got(&format!("reg-info:{id}"), 60, fresh, Call::RegistrationInfo(id.clone()), Tries::Once).await)?;
        let known = info.is_some_and(|g| is(&g.v["registrationInfo"], "ClientSideCertExists") == Some(true));
        let runs = run.as_ref().is_some_and(|r| !r.over) || updating(&v);
        let no = |code: &'static str, why: &str| Some((code, why.to_string()));
        let why_not = if runs {
            no("runs", "An update runs on this controller. Nothing else is done with it until that is over.")
        } else if c.role == Role::Secondary {
            no("secondary", "This is not the main controller of the house. The others are updated together with the main one.")
        } else if !main_needs && second == 0 {
            no("newest", "It has the newest version OvrC knows.")
        } else if fw.new.is_none() || fw.url.is_none() {
            no("unknown", "OvrC does not say which version there is.")
        } else if c.line != Line::Online {
            no("offline", "The controller is not fully online in OvrC. The update has to wait until it is.")
        } else if !known {
            no("not_registered", "OvrC only updates a controller that is registered. Register it first.")
        } else if !asked {
            no("not_asked", "OvrC does not say whether something stands in the way of this version. Look again in a moment.")
        } else if !in_the_way.is_empty() {
            no("restricted", "OvrC names what has to be done first.")
        } else if !c.this_one {
            no("not_connected", "Connect to this controller in the program first, so that a backup can be made before.")
        } else if self.fresh_backup().await?.is_none() {
            no("needs_backup", "Make a backup first. It has to be complete, of this controller, and not older than an hour.")
        } else {
            None
        };
        Ok(Os { new_way: text(&v, "osUpdateFlow").as_deref() == Some("v2"), only_others: !main_needs && second > 0, v, place, at, fw, run, others, in_the_way, warning, full, why_not })
    }

    pub(super) async fn os_state(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let o = self.os_of(&id, a.bool_or("again", false)?).await?;
        let (waits, runs) = how(&o.v);
        let mut out = o.fw.told();
        // Over the older way nobody says how far it is.
        let quiet = |says: &str, stop: bool| json!({ "over": false, "to": null, "says": says, "good": null, "can_stop": stop, "devices": [] });
        let run = match &o.run {
            Some(r) => r.told.clone(),
            None if runs => quiet("It runs. OvrC does not say how far it is.", false),
            None if waits => quiet("It waits to begin.", !o.new_way),
            None => Value::Null,
        };
        for (k, v) in [
            ("at", json!(now())),
            ("device", json!({ "id": id.as_str(), "name": name(&o.v) })),
            ("location", json!({ "id": o.place.id, "name": o.place.name, "customer": o.place.customer })),
            ("only_others", json!(o.only_others)),
            ("others", json!(o.others)),
            ("in_the_way", json!(o.in_the_way)),
            ("warning", json!(o.warning)),
            ("can", json!(o.why_not.is_none())),
            ("why", json!(o.why_not.as_ref().map(|w| w.0))),
            ("why_not", json!(o.why_not.as_ref().map(|w| &w.1))),
            ("run", run),
        ] {
            out[k] = v;
        }
        Ok(out)
    }

    async fn os_update(&self, t: &Todo, id: &Id, said: Option<String>) -> AreaResult {
        self.his_device(id, said.is_some()).await?;
        let o = self.os_of(id, true).await?;
        if let Some((code, why)) = &o.why_not {
            return Err(AreaError::new(409, *code, format!("{why} Nothing was sent.")).with_detail(json!({ "in_the_way": o.in_the_way })));
        }
        let (Some(new), Some(url)) = (o.fw.new.clone(), o.fw.url.clone()) else { return Err(AreaError::conflict("OvrC does not say which version there is.")) };
        self.nothing_else_runs(id, &o.place).await?;
        let n = name(&o.v);
        let what = if o.only_others { format!("Update what belongs to \"{n}\" at {} to the version {new} the controller has already?", o.place) } else { format!("Update the Control4 OS of \"{n}\" at {} from {} to {new}?", o.place, o.fw.now.as_deref().unwrap_or("a version OvrC does not name")) };
        let says = format!("{what} The house has no Control4 while it runs, often for an hour and more. There is no way back to the old version.");
        let mut warnings = vec![super::first_time("leave the controller its power and its network, wait, then call Control4. Your backup from this hour is on this computer.")];
        warnings.extend(o.warning.clone());
        warnings.push(if o.full { "OvrC keeps no more cloud backups of this controller, so it makes none. The program deletes none for it: your own from this hour is the one that counts.".into() } else { "OvrC makes a cloud backup of its own before it begins.".into() });
        if !o.others.is_empty() {
            warnings.push(format!("{} of its touch screens and other Control4 gear get their new version with it.", o.others.len()));
        }
        self.ask_update(t, &said, &n, &says, warnings)?;
        let _busy = self.begin(id.as_str())?;
        let what = if o.new_way { What::Os { device: id.clone(), version: new.clone(), backup: !o.full, secondaries: o.only_others } } else { What::OsOld { device: id.clone(), version: new.clone(), url, backup: !o.full, secondaries: o.only_others } };
        let r = self.prepared(what)?;
        self.started(id, &n, &o.place, &new, true);
        let went = match self.send(r).await {
            Err(e) => {
                self.engine.takeover.lock().unwrap().updating = None;
                return Err(e);
            }
            Ok(w) => w,
        };
        self.stale(&[&format!("detail:{id}"), &format!("devices:{}", o.at), &format!("firmware:{id}"), &format!("os-run:{id}")]);
        Ok(told(&went, None, "Sent. Leave the controller its power and its network. How far it is stands on its page: ask os_state every five seconds.", json!({ "device": id.as_str(), "name": n, "to": new })))
    }

    async fn os_stop(&self, t: &Todo, id: &Id, said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        let run = self.os_run(id, true).await?;
        let (waits, _) = how(&v);
        let what = match &run {
            Some(Run { id: Some(r), can_stop: true, .. }) => What::OsStop { device: id.clone(), run: r.clone() },
            Some(_) => return Err(AreaError::conflict("OvrC does not offer to stop this update now. Let it end: cutting it off can break the controller.")),
            None if waits && text(&v, "osUpdateFlow").as_deref() != Some("v2") => What::OsOldStop(id.clone()),
            None => return Err(AreaError::conflict("No update of this controller waits that could be stopped.")),
        };
        let n = name(&v);
        let says = format!("Stop the update of the Control4 OS of \"{n}\" at {place}? OvrC decides whether it still can.");
        self.ask_update(t, &said, &n, &says, Vec::new())?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(what)?).await?;
        self.stale(&[&format!("detail:{id}"), &format!("devices:{}", place.id), &format!("os-run:{id}")]);
        Ok(told(&went, None, "Asked for. Look at how far it is: only that says whether it stopped.", json!({ "device": id.as_str() })))
    }
}
