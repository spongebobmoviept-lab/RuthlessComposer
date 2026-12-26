//! The changes of a takeover as they go over the line, with the fields OvrC's own page sends (`native/OVRC-TAKEOVER.md`, 2,
//! checked against the page's code). Only the files beside this one can make a [`Change`].

use super::accounts::{At, Fix};
use super::pending::Goes;
use super::tidy::{EmptyCustomer, EmptyLocation, NewPlace, Person};
use crate::wire::{colons, Ext, Id, Line, Luma, Part, Rest, Secret, REGISTRATION};
use c4_ctx::{json, Value};

/// A change that a check has made, after the person said yes. Nobody outside of `takeover` can make one.
#[derive(Clone)]
pub struct Change(What);
impl Change {
    pub(super) fn of(w: What) -> Change {
        Change(w)
    }
    pub fn line(&self) -> Line {
        self.0.line()
    }
}

#[derive(Clone)]
pub(super) enum What {
    /// The search. It may already move devices.
    Search { device: Id, location: Id },
    /// The point of no return.
    Finish { temporary: Id, from: Id },
    NewCustomer { who: Box<Person>, place: Box<NewPlace>, dealer: String },
    NewLocation { customer: Id, place: Box<NewPlace> },
    Accept { who: String, into: Goes, notify: bool },
    Deny(Ext),
    /// Only a read of a moment ago makes the value in here.
    DeleteLocation(EmptyLocation),
    DeleteCustomer(EmptyCustomer),
    Unregister(Id),
    /// The number on the label, or the attempt of the ID button.
    Confirm { mac: String, number: Option<Secret>, attempt: Option<String> },
    Claim { location: Id, device: Id, name: String, pro: bool },
    /// Without a location: to the inventory.
    Move { device: Id, to: Option<Id> },
    Scan(Id),
    Resolve { at: Id, kind: Fix },
    ResolveAccount { account: Ext, project: String, kind: Fix },
    HandOff { location: Id, email: String, no_assist: bool, preselect: Option<String> },
    CancelHandOff(Id),
    /// The whole record of him, as it was read a moment ago, with what changes.
    ChangeCustomer { customer: Id, who: Box<Person> },
    ChangePlace { location: Id, place: Box<NewPlace> },
    DirectorOn(Id),
    // The gear itself.
    Name { device: Id, name: String },
    Note { device: Id, note: String },
    Room { location: Id, devices: Vec<Id>, room: String },
    Bell { devices: Vec<Id>, on: bool },
    HouseBell { location: Id, on: bool },
    CustomerBell { customer: Id, on: bool },
    Web { device: Id, through: Option<String>, protocol: String, port: u32 },
    /// All outlets of a WattBox, always in one piece.
    Outlets { device: Id, outlets: Vec<OutletSet> },
    /// All ports, always in one piece.
    Ports { device: Id, lan: Vec<Value>, wan: Vec<Value> },
    /// The power of one port, off and on again.
    PortPower { device: Id, port: u32 },
    Unit(Id),
    SpeedTest(Id),
    PingTest(Id),
    Forget(Id),
    HubLog(Id),
    MapLook(Id),
    Seen,
    // Updates.
    Firmware { device: Id, url: String },
    FirmwareStop(Id),
    /// The Control4 OS. There is no way back.
    Os { device: Id, version: String, backup: bool, secondaries: bool },
    OsStop { device: Id, run: Ext },
    /// The same for a controller that OvrC still updates over its older way.
    OsOld { device: Id, version: String, url: String, backup: bool, secondaries: bool },
    OsOldStop(Id),
    /// A whole piece of settings, as it was read a moment ago with one thing changed. `body` has no id in it.
    Part { part: Part, of: Id, body: Value },
    AutoClaim { location: Id, on: bool },
    /// The power settings of all ports of a switch, always in one piece.
    PortPowers { device: Id, settings: Vec<Value> },
    // The rest of a WattBox.
    /// It restarts outlets by itself when the addresses it pings do not answer.
    SelfRestart { device: Id, on: bool },
    /// Like a finger on the button: it does now what the button is set to do.
    Press { device: Id, button: String },
    /// Its own web page in the house.
    WebPage { device: Id, on: bool },
    // The Wi-Fi of a house. Nothing of it changes in the house before `WifiApply`.
    Radio(Value),
    Net { body: Value, new: bool },
    NetGone(Ext),
    WifiApply(Id),
    /// The network whose name, password and code the owner sees in his Control4 app.
    NetShared { net: Ext, location: Id, family: String },
    BestChannels(Id),
    Pause { profile: Ext, on: bool },
    // Control of a house (`control.rs`).
    RoutineAdd { device: Id, file: String },
    /// Only what changes.
    RoutineChange { device: Id, routine: Ext, name: Option<String>, on: Option<bool> },
    /// One setting of a routine, or one of its buttons.
    RoutineSet { device: Id, routine: Ext, body: Value },
    /// Always with its number: without one it may delete all of them.
    RoutineGone { device: Id, routine: Ext },
    Cec { device: Id, on: bool },
    Program { device: Id, program: String, on: bool },
    LogLevel { device: Id, program: String, level: String },
    CheckIn(Id),
    Sync(Id),
    /// OvrC mails a link.
    Logs(Id),
    /// Out of the list of `control.rs`, and nothing else.
    Command { device: Id, command: String, about: String, goes_on: bool },
    CommandStop { device: Id, run: Ext },
    BackupNow { location: Id, with: Value },
    /// Without `old` the clock of the house, with it the one of the controller.
    BackupClock { of: Id, body: Value, old: bool },
    /// Over the project that runs now.
    BackupBack { location: Id, backup: String },
    HouseRoomNew { location: Id, room: Value },
    HouseRoom { location: Id, room: Value },
    HouseRoomGone { location: Id, room: String },
    // Cameras and recorders (`luma.rs`).
    Luma { what: Luma, of: Id, body: Value },
    /// Your own way to the cameras of a house ends.
    CamerasGiven { location: Id, at: String },
    /// OvrC mails the customer.
    CamerasAsk { location: Id, how_long: String },
    /// Entertainment, the customer's app, your people, your company and the rest. `on`: what stands in the path.
    Rest { what: Rest, on: Vec<String>, body: Value },
}

/// The four fields of an outlet that OvrC's page sends, and nothing else of what it read.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct OutletSet {
    pub number: i64,
    pub name: String,
    pub delay: i64,
    pub method: String,
}

impl What {
    fn line(&self) -> Line {
        match self {
            What::Search { device, location } => Line::put("v1/devices/takeover", json!({ "deviceId": device.as_str(), "locationId": location.as_str() })),
            // A list, but the page only ever sends one.
            What::Finish { temporary, from } => Line::put("v1/locations/takeoverfinish", json!({ "locationId": temporary.as_str(), "fromLocationIds": [from.as_str()] })),
            What::NewCustomer { who, place, dealer } => {
                let mut b = who.body();
                b["dealerId"] = json!(dealer);
                b["location"] = place.body("timeZoneId");
                Line::post("v3/customers", b)
            }
            What::NewLocation { customer, place } => {
                // It is spelled `timezoneId` here, and `timeZoneId` above. Both as the page has them.
                let mut b = place.body("timezoneId");
                b["customerId"] = json!(customer.as_str());
                Line::post("v3/locations", b)
            }
            What::Accept { who, into, notify } => {
                let mut b = json!({ "externalId": who });
                match into {
                    Goes::Existing(c) => b["customer"] = json!({ "id": c.as_str(), "firstName": "", "lastName": "", "displayAs": "" }),
                    Goes::New { first, last, display } => {
                        b["customer"] = json!({ "id": "", "firstName": first, "lastName": last, "displayAs": display });
                        b["notifyMe"] = json!(notify);
                    }
                }
                Line::post("v1/pending-customers", b)
            }
            What::Deny(who) => Line::delete(format!("v1/pending-customers/{who}"), None),
            // `unclaimDevices=false`: should a device be in it after all, it goes to the inventory and is not given up.
            What::DeleteLocation(l) => Line::delete(format!("v2/locations?locationId={}&unclaimDevices=false&confirmDelete=DELETE+LOCATION", l.id()), None),
            What::DeleteCustomer(c) => Line::delete(format!("v2/customers?customerId={}&unclaimDevices=false&confirmDelete=DELETE+CUSTOMER", c.id()), None),
            What::Unregister(d) => Line::delete(REGISTRATION, Some(json!({ "deviceId": d.as_str() }))),
            What::Confirm { mac, number: Some(n), .. } => Line::post("v1/devices/confirm", json!({ "macAddress": colons(mac), "serviceTag": n.as_str(), "serialNumber": n.as_str() })),
            What::Confirm { mac, attempt, .. } => Line::post("v1/devices/confirm", json!({ "macAddress": colons(mac), "attemptId": attempt })),
            // Never by force: there is no way to say anything else here.
            What::Claim { location, device, name, pro } => Line::post("v1/devices/claim", json!({ "locationId": location.as_str(), "items": [{ "deviceId": device.as_str(), "name": name, "notes": "", "forceClaim": false, "isProDevice": pro }] })),
            What::Move { device, to: Some(l) } => Line::post("v1/devices/transfer", json!({ "deviceId": device.as_str(), "locationId": l.as_str() })),
            What::Move { device, to: None } => Line::post("v1/devices/transfer", json!({ "deviceId": device.as_str() })),
            What::Scan(l) => Line::post("v1/locations/scan", json!({ "locationId": l.as_str() })),
            What::Resolve { at, kind } => Line::post(format!("v1/locations/{at}/account/required-action"), json!({ "requiredActionType": kind.key() })),
            What::ResolveAccount { account, project, kind } => Line::post(format!("v1/control4/customers/{account}/required-action"), json!({ "projectType": project, "resolutionType": kind.key() })),
            What::HandOff { location, email, no_assist, preselect } => {
                let mut b: Value = json!({ "locationId": location.as_str(), "email": email, "excludeAssist": no_assist });
                if let Some(p) = preselect {
                    b["preselectedSubscription"] = json!(p);
                }
                Line::post("v1/accounts/automation/handoff", b)
            }
            What::ChangeCustomer { customer, who } => {
                let mut b = who.body();
                b["customerId"] = json!(customer.as_str());
                // Here the field is always there: left out, nobody knows whether OvrC keeps the old one.
                b["email"] = json!(who.email.as_deref().unwrap_or(""));
                Line::put("v3/customers", b)
            }
            What::ChangePlace { location, place } => {
                let mut b = place.body("timeZoneId");
                b["locationId"] = json!(location.as_str());
                Line::put("v2/locations", b)
            }
            What::DirectorOn(d) => Line::post("v1/control4/enabledirector", json!({ "deviceId": d.as_str() })),
            What::CancelHandOff(l) => Line::delete("v2/accounts/automation/handoff", Some(json!({ "locationId": l.as_str() }))),
            What::Name { device, name } => Line::put("v1/devices", json!({ "deviceId": device.as_str(), "name": name })),
            What::Note { device, note } => Line::put("v1/devices", json!({ "deviceId": device.as_str(), "notes": note })),
            What::Room { location, devices, room } => Line::put("v1/devices/room", json!({ "locationId": location.as_str(), "ids": ids(devices), "roomId": room })),
            What::Bell { devices, on } => Line::put("v2/devices/notifications", json!({ "ids": ids(devices), "enable": on })),
            What::HouseBell { location, on } => Line::put("v1/locations/notifications", json!({ "locationId": location.as_str(), "enable": on })),
            What::CustomerBell { customer, on } => Line::put("v1/customers/notifications", json!({ "customerId": customer.as_str(), "enable": on })),
            What::Web { device, through, protocol, port } => {
                let mut b = json!({ "targetDeviceId": device.as_str(), "protocol": protocol, "port": port });
                // The page leaves a field out that the device does not have.
                if let Some(t) = through {
                    b["proxyDeviceId"] = json!(t);
                }
                Line::post("v1/devices/webconnect", b)
            }
            What::Outlets { device, outlets } => {
                let all: Vec<Value> = outlets.iter().map(|o| json!({ "number": o.number, "name": o.name, "powerOnDelay": o.delay, "outletMethod": o.method })).collect();
                Line::put("v1/wattbox/alloutletsconfig", json!({ "deviceId": device.as_str(), "outlets": all }))
            }
            What::Ports { device, lan, wan } => Line::put("v1/networking/portconfig", json!({ "deviceId": device.as_str(), "lanPorts": lan, "wanPorts": wan })),
            What::PortPower { device, port } => Line::post("v1/networking/cycleportpower", json!({ "deviceId": device.as_str(), "ports": [port] })),
            What::Unit(d) => Line::post("v1/moip/rebootdevice", json!({ "deviceId": d.as_str() })),
            What::SpeedTest(l) => Line::post("v1/locations/speedtest", json!({ "locationId": l.as_str() })),
            What::PingTest(l) => Line::post("v1/locations/pingtest", json!({ "locationId": l.as_str() })),
            What::Forget(d) => Line::post("v1/hub/forgetdevice", json!({ "deviceId": d.as_str() })),
            // It looks like a read and makes the hub work: it goes out as a change.
            What::HubLog(d) => Line { method: "GET", target: format!("v1/hub/getlogs?deviceId={d}"), body: None },
            What::MapLook(l) => Line::post(format!("v1/locations/{l}/relationship-sync"), json!({})),
            What::Seen => Line::put("v2/users/notifications/ack?all", json!({})),
            What::Firmware { device, url } => Line::post("v1/devices/firmwareupdate", json!({ "deviceId": device.as_str(), "url": url })),
            What::FirmwareStop(d) => Line::delete("v1/devices/firmwareupdate", Some(json!({ "deviceId": d.as_str() }))),
            What::Os { device, version, backup, secondaries } => Line::post(format!("v1/control4/{device}/osupdates"), json!({ "targetVersion": version, "backup": backup, "includeSecondaries": secondaries })),
            What::OsStop { device, run } => Line::post(format!("v1/control4/{device}/osupdates/{run}/cancel"), json!({})),
            What::OsOld { device, version, url, backup, secondaries } => {
                let mut b = json!({ "deviceId": device.as_str(), "backupProject": backup, "osVersion": version, "url": url });
                // The page has the field only when the others are the ones that need it.
                if *secondaries {
                    b["updateSecondaries"] = json!(true);
                }
                Line::post("v1/control4/update", b)
            }
            What::OsOldStop(d) => Line::delete("v1/control4/update", Some(json!({ "deviceId": d.as_str() }))),
            What::Part { part, of, body } => {
                let mut b = body.clone();
                b[part.of()] = json!(of.as_str());
                Line::put(part.path(), b)
            }
            What::AutoClaim { location, on } => Line::put(format!("v1/locations/{location}/disable-auto-claim"), json!({ "disable": !on })),
            What::PortPowers { device, settings } => Line::put("v1/switch/poesettings", json!({ "deviceId": device.as_str(), "settings": settings })),
            What::SelfRestart { device, on } => Line::post(if *on { "v1/wattbox/autoreboot/enable" } else { "v1/wattbox/autoreboot/disable" }, json!({ "deviceId": device.as_str() })),
            What::Press { device, button } => Line::put("v1/wattbox/executebutton", json!({ "button": button, "deviceId": device.as_str(), "version": "1" })),
            What::WebPage { device, on } => Line::put("v1/wattbox/webserver", json!({ "deviceId": device.as_str(), "enabled": on })),
            What::Radio(b) => Line::put("v2/cloudsettings/radios/ax", b.clone()),
            What::Net { body, new: false } => Line::put("v2/cloudsettings/ssid/ax", body.clone()),
            What::Net { body, new: true } => Line::post("v2/cloudsettings/ssid/ax", body.clone()),
            What::NetGone(n) => Line::delete("v1/cloudsettings/ssid", Some(json!({ "cloudSsidTemplateId": n.to_string() }))),
            What::WifiApply(l) => Line::post("v1/cloudsettings/ssid/push", json!({ "locationId": l.as_str() })),
            What::NetShared { net, location, family } => Line::put("v1/cloudsettings/c4shared", json!({ "ssidId": net.to_string(), "locationId": location.as_str(), "deviceFamily": family })),
            What::BestChannels(l) => Line::post("v1/wap/channeloptimization", json!({ "locationId": l.as_str() })),
            What::Pause { profile, on } => Line::post("v1/wirelessprofiles/runaction", json!({ "action": if *on { "pause" } else { "resume" }, "wirelessProfileId": profile.to_string() })),
            What::RoutineAdd { device, file } => Line::post(format!("v1/control4/routines/{device}"), json!({ "routines": [{ "fileName": file }] })),
            What::RoutineChange { device, routine, name, on } => {
                let mut b = json!({});
                if let Some(n) = name {
                    b["name"] = json!(n);
                }
                if let Some(on) = on {
                    b["enabled"] = json!(on);
                }
                Line { method: "PATCH", target: format!("v1/control4/routines/{device}/{routine}"), body: Some(b) }
            }
            What::RoutineSet { device, routine, body } => Line::post(format!("v1/control4/routines/{device}/{routine}"), body.clone()),
            What::RoutineGone { device, routine } => Line::delete(format!("v1/control4/routines/{device}/{routine}"), None),
            What::Cec { device, on } => Line::put(format!("v1/control4/{device}/cec-enable"), json!({ "enable": on })),
            What::Program { device, program, on } => Line::post("v1/control4/services", json!({ "deviceId": device.as_str(), "serviceName": program, "status": if *on { "enabled" } else { "disabled" } })),
            What::LogLevel { device, program, level } => Line::post("v1/control4/servicelog", json!({ "deviceId": device.as_str(), "serviceName": program, "logLevel": level })),
            // These three look like reads and make the controller work: they go out as changes.
            What::CheckIn(d) => Line { method: "GET", target: format!("v1/control4/checkin?deviceId={d}"), body: None },
            What::Sync(d) => Line { method: "GET", target: format!("v1/control4/refresh?deviceId={d}"), body: None },
            What::Logs(d) => Line { method: "GET", target: format!("v1/control4/snapshot?deviceId={d}&async=true"), body: None },
            What::Command { device, command, about, goes_on } => Line::post(if *goes_on { "v1/control4/terminalcommand/subscription/start" } else { "v1/control4/terminalcommand" }, json!({ "deviceId": device.as_str(), "command": command, "param": about })),
            What::CommandStop { device, run } => Line::delete("v1/control4/terminalcommand/subscription/cancel", Some(json!({ "subscriptionId": run.to_string(), "deviceId": device.as_str() }))),
            What::BackupNow { location, with } => Line::post("v1/control4/location-backup", owned(with, "locationId", location)),
            What::BackupClock { of, body, old: true } => Line::post("v1/control4/backupschedule", owned(body, "deviceId", of)),
            What::BackupClock { of, body, old: false } => Line::post("v1/control4/location-backup/scheduled", owned(body, "locationId", of)),
            What::BackupBack { location, backup } => Line::post("v1/control4/location-backup/restore", json!({ "locationId": location.as_str(), "backupId": backup })),
            What::HouseRoomNew { location, room } => Line::post("v1/locations/rooms", json!({ "locationId": location.as_str(), "room": room })),
            What::HouseRoom { location, room } => Line::put("v1/locations/rooms", json!({ "locationId": location.as_str(), "room": room })),
            What::HouseRoomGone { location, room } => Line::delete("v1/locations/rooms", Some(json!({ "locationId": location.as_str(), "roomId": room }))),
            What::Rest { what, on, body } => what.line(on, &[], if body.is_null() { None } else { Some(body.clone()) }),
            What::Luma { what, of, body } => Line { method: what.change(), target: what.path().into(), body: Some(owned(body, what.of(), of)) },
            What::CamerasGiven { location, at } => Line::put("v1/luma/handoff", json!({ "locationId": location.as_str(), "handoffStartDate": at })),
            What::CamerasAsk { location, how_long } => Line::put("v1/luma/reversehandoff", json!({ "locationId": location.as_str(), "duration": how_long })),
        }
    }

    /// It cannot be undone and it cannot be done twice. An error of OvrC counts as a no here only when it proves that nothing
    /// was done (`Trouble::nothing_done`); after any other one the note stays and reading tells.
    pub(super) fn no_way_back(&self) -> bool {
        matches!(self, What::Search { .. } | What::Finish { .. } | What::Firmware { .. } | What::Os { .. } | What::OsOld { .. } | What::BackupBack { .. } | What::Luma { what: Luma::FormatDisk | Luma::FormatCard | Luma::Raid | Luma::RaidSets | Luma::RaidSetGone | Luma::UsersAgain, .. } | What::Rest { what: Rest::OwnerNew | Rest::PlanUpSend | Rest::PlanFour | Rest::PersonGone | Rest::GroupGone, .. })
    }

    /// What the page reads out of the answer. The others it does not read, so nobody knows what is in them.
    pub(super) fn expect(&self) -> Option<&'static [&'static str]> {
        match self {
            What::NewCustomer { .. } => Some(&["customerId", "locationId"]),
            What::NewLocation { .. } => Some(&["locationId"]),
            What::Confirm { .. } => Some(&["deviceId"]),
            What::Web { .. } => Some(&["url"]),
            // It says for each WattBox whether it took it.
            What::Press { .. } | What::Part { part: Part::Buttons, .. } => Some(&["devicesResponse[].deviceName", "devicesResponse[].error"]),
            What::Command { goes_on: false, .. } => Some(&["result"]),
            What::Command { .. } => Some(&["subscriptionId"]),
            What::HouseRoomNew { .. } => Some(&["id"]),
            _ => None,
        }
    }
}

/// A body with whose it is.
fn owned(body: &Value, k: &str, of: &Id) -> Value {
    let mut b = body.clone();
    b[k] = json!(of.as_str());
    b
}

fn ids(all: &[Id]) -> Vec<&str> {
    all.iter().map(Id::as_str).collect()
}

/// `At` of a question as the change it becomes.
pub(super) fn resolve(at: &At, project: String, kind: Fix) -> c4_ctx::AreaResult<What> {
    Ok(match at {
        At::Location(l) => What::Resolve { at: l.clone(), kind },
        At::Account(x) => What::ResolveAccount { account: Ext::new(x)?, project, kind },
    })
}

#[cfg(test)]
pub(super) fn samples() -> Vec<Change> {
    use crate::testing::{EA1, HOME, LAKE, MAIN};
    let id = |s: &str| Id::new(s).unwrap();
    let place = || Box::new(NewPlace::from(&json!({ "name": "A&B/?", "country": "United States", "country_code": "US", "timezone": "America/Chicago" })).unwrap());
    let who = || Box::new(Person::from(&c4_ctx::Args::new(json!({ "first": "A", "last": "B" }))).unwrap());
    vec![
        What::Search { device: id(EA1), location: id(MAIN) },
        What::Finish { temporary: id(MAIN), from: id(HOME) },
        What::NewCustomer { who: who(), place: place(), dealer: "x".into() },
        What::NewLocation { customer: id(LAKE), place: place() },
        What::Accept { who: "../x?y".into(), into: Goes::Existing(id(LAKE)), notify: false },
        What::Deny(Ext::new("made-up-0001").unwrap()),
        What::DeleteLocation(EmptyLocation::sample(MAIN)),
        What::DeleteCustomer(EmptyCustomer::sample(LAKE)),
        What::Unregister(id(EA1)),
        What::Confirm { mac: "000FFF000001".into(), number: Some(Secret::new("1")), attempt: None },
        What::Claim { location: id(MAIN), device: id(EA1), name: "x".into(), pro: true },
        What::Move { device: id(EA1), to: None },
        What::Scan(id(MAIN)),
        What::Resolve { at: id(MAIN), kind: Fix::LinkLocation },
        What::ResolveAccount { account: Ext::new("made-up-0001").unwrap(), project: "C4".into(), kind: Fix::LinkAccount },
        What::HandOff { location: id(MAIN), email: "owner@example.invalid".into(), no_assist: false, preselect: None },
        What::CancelHandOff(id(MAIN)),
        What::ChangeCustomer { customer: id(LAKE), who: who() },
        What::ChangePlace { location: id(MAIN), place: place() },
        What::DirectorOn(id(EA1)),
        What::Name { device: id(EA1), name: "x".into() },
        What::Room { location: id(MAIN), devices: vec![id(EA1)], room: "x".into() },
        What::Bell { devices: vec![id(EA1)], on: true },
        What::HouseBell { location: id(MAIN), on: true },
        What::CustomerBell { customer: id(LAKE), on: true },
        What::Web { device: id(EA1), through: None, protocol: "HTTP".into(), port: 80 },
        What::Outlets { device: id(EA1), outlets: vec![OutletSet { number: 1, name: "x".into(), delay: 1, method: "NORMAL".into() }] },
        What::Ports { device: id(EA1), lan: Vec::new(), wan: Vec::new() },
        What::PortPower { device: id(EA1), port: 1 },
        What::Unit(id(EA1)),
        What::SpeedTest(id(MAIN)),
        What::PingTest(id(MAIN)),
        What::Forget(id(EA1)),
        What::HubLog(id(EA1)),
        What::MapLook(id(MAIN)),
        What::Seen,
        What::Firmware { device: id(EA1), url: "https://made-up.example.invalid/x?y=1".into() },
        What::FirmwareStop(id(EA1)),
        What::Os { device: id(EA1), version: "x".into(), backup: true, secondaries: false },
        What::OsStop { device: id(EA1), run: Ext::new("run-1").unwrap() },
        What::OsOld { device: id(EA1), version: "x".into(), url: "x".into(), backup: true, secondaries: true },
        What::OsOldStop(id(EA1)),
        What::AutoClaim { location: id(MAIN), on: true },
        What::PortPowers { device: id(EA1), settings: Vec::new() },
        What::SelfRestart { device: id(EA1), on: true },
        What::SelfRestart { device: id(EA1), on: false },
        What::Press { device: id(EA1), button: "button1".into() },
        What::WebPage { device: id(EA1), on: true },
        What::Radio(json!({})),
        What::Net { body: json!({}), new: false },
        What::Net { body: json!({}), new: true },
        What::NetGone(Ext::new("net-1").unwrap()),
        What::WifiApply(id(MAIN)),
        What::NetShared { net: Ext::new("net-1").unwrap(), location: id(MAIN), family: "AX".into() },
        What::BestChannels(id(MAIN)),
        What::Pause { profile: Ext::new("group-1").unwrap(), on: true },
        What::RoutineAdd { device: id(EA1), file: "x".into() },
        What::RoutineChange { device: id(EA1), routine: Ext::new("4").unwrap(), name: None, on: Some(true) },
        What::RoutineSet { device: id(EA1), routine: Ext::new("4").unwrap(), body: json!({}) },
        What::RoutineGone { device: id(EA1), routine: Ext::new("4").unwrap() },
        What::Cec { device: id(EA1), on: true },
        What::Program { device: id(EA1), program: "x".into(), on: true },
        What::LogLevel { device: id(EA1), program: "x".into(), level: "info".into() },
        What::CheckIn(id(EA1)),
        What::Sync(id(EA1)),
        What::Logs(id(EA1)),
        What::Command { device: id(EA1), command: "df".into(), about: String::new(), goes_on: false },
        What::Command { device: id(EA1), command: "traceroute".into(), about: "x".into(), goes_on: true },
        What::CommandStop { device: id(EA1), run: Ext::new("run-1").unwrap() },
        What::BackupNow { location: id(MAIN), with: json!({}) },
        What::BackupClock { of: id(EA1), body: json!({}), old: true },
        What::BackupClock { of: id(MAIN), body: json!({}), old: false },
        What::BackupBack { location: id(MAIN), backup: "x".into() },
        What::HouseRoomNew { location: id(MAIN), room: json!({}) },
        What::HouseRoom { location: id(MAIN), room: json!({}) },
        What::HouseRoomGone { location: id(MAIN), room: "x".into() },
        What::CamerasGiven { location: id(MAIN), at: "x".into() },
        What::CamerasAsk { location: id(MAIN), how_long: "24h".into() },
    ]
    .into_iter()
    .chain(Luma::ALL.iter().filter(|l| !l.change().is_empty()).map(|l| What::Luma { what: *l, of: id(EA1), body: json!({}) }))
    .chain(Rest::ALL.iter().filter(|r| r.changes()).map(|r| What::Rest { what: *r, on: vec![EA1.into()], body: json!({}) }))
    .chain([Part::Reservations, Part::Ranges, Part::Vlans, Part::Firewall, Part::Forwards, Part::Internet, Part::AutoRestart, Part::Address, Part::HubPorts, Part::HubVlans, Part::Filter, Part::Pro, Part::Hosts, Part::HostTimes, Part::Timers, Part::Battery, Part::BatteryAlarm, Part::Voltage, Part::Local, Part::Buttons, Part::Sensors, Part::Alarms].map(|part| What::Part { part, of: id(EA1), body: json!({}) }))
    .map(Change::of)
    .collect()
}
