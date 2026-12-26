//! The gear of a house itself: names and notes, its room, the bell, its web page, the outlets and ports with their names, a
//! restart of what hangs on a port, the tests of the internet (`native/OVRC-FULL.md`, slices 2 and 3). It stands beside the
//! takeover because only this folder can make a [`super::Change`], and every change goes the same way: read, ask, send once,
//! read back.
//!
//! What cuts the house off is for a person only, and has ops of its own for that (`outlet_network`, `port_network`,
//! `unit_restart`): the plain op says so and puts no question.

use super::change::{OutletSet, What};
use super::seen::{web_pages, Port};
use super::{devices as how_many, told, Todo as Any};
use crate::house::{kind, mine, name, number, rows, text, Line};
use crate::power::outlets_in;
use crate::way::Tries;
use crate::wire::{Call, Id};
use crate::{now, Desk, KEY};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    Name { device: Id, name: String },
    Note { device: Id, note: String },
    Room { location: Id, devices: Vec<Id>, room: String },
    Bell { devices: Vec<Id>, on: bool },
    HouseBell { location: Id, on: bool },
    CustomerBell { customer: Id, on: bool },
    Web { device: Id, port: Option<u32> },
    Outlet { device: Id, outlet: u32, name: Option<String>, mode: Option<String>, delay: Option<u32> },
    OutletsBack { device: Id },
    /// The names of the map on a whole WattBox or switch, in one change: outlet number or key of the port, and its name.
    Names { device: Id, names: Vec<(String, String)>, person: bool },
    /// The names of the ports from before the last change.
    PortsBack { device: Id, person: bool },
    /// `person`: it came through the op for persons only.
    PortName { device: Id, port: String, name: String, person: bool },
    PortRestart { device: Id, port: String, person: bool },
    /// Give power to what is plugged into a port, or none until it is switched on again.
    PortPower { device: Id, port: String, on: bool, person: bool },
    Unit { device: Id },
    Test { location: Id, speed: bool },
    Forget { device: Id },
    HubLog { location: Id },
    MapLook { location: Id },
    Seen,
}
impl Todo {
    pub fn op(&self) -> &'static str {
        match self {
            Todo::Name { .. } | Todo::Note { .. } => "device_change",
            Todo::Room { .. } => "device_room",
            Todo::Bell { .. } => "device_bell",
            Todo::HouseBell { .. } | Todo::CustomerBell { .. } => "house_bell",
            Todo::Web { .. } => "device_web",
            Todo::Outlet { .. } => "outlet_change",
            Todo::OutletsBack { .. } => "outlets_back",
            Todo::Names { person: false, .. } => "names_write",
            Todo::PortsBack { person: false, .. } => "ports_back",
            Todo::Names { .. } | Todo::PortsBack { .. } => "names_network",
            Todo::PortName { person: false, .. } => "port_change",
            Todo::PortRestart { person: false, .. } => "port_restart",
            Todo::PortPower { person: false, .. } => "port_power",
            Todo::PortName { .. } | Todo::PortRestart { .. } | Todo::PortPower { .. } => "port_network",
            Todo::Unit { .. } => "unit_restart",
            Todo::Test { .. } => "line_test",
            Todo::Forget { .. } => "device_forget",
            Todo::HubLog { .. } => "hub_log",
            Todo::MapLook { .. } => "map_look",
            Todo::Seen => "notices_seen",
        }
    }
    pub fn ids(&self) -> Vec<(&'static str, String)> {
        match self {
            Todo::Name { device, .. } | Todo::Note { device, .. } | Todo::Web { device, .. } | Todo::OutletsBack { device } | Todo::Names { device, .. } | Todo::PortsBack { device, .. } | Todo::Unit { device } | Todo::Forget { device } => vec![("device", device.to_string())],
            Todo::Outlet { device, outlet, .. } => vec![("device", device.to_string()), ("outlet", outlet.to_string())],
            Todo::PortName { device, port, .. } => vec![("device", device.to_string()), ("port", port.clone()), ("do", "name".into())],
            Todo::PortRestart { device, port, .. } => vec![("device", device.to_string()), ("port", port.clone()), ("do", "restart".into())],
            Todo::PortPower { device, port, on, .. } => vec![("device", device.to_string()), ("port", port.clone()), ("do", if *on { "on" } else { "off" }.into())],
            Todo::Room { location, .. } | Todo::HouseBell { location, .. } | Todo::Test { location, .. } | Todo::HubLog { location } | Todo::MapLook { location } => vec![("location", location.to_string())],
            Todo::Bell { devices, .. } => devices.first().map(|d| ("device", d.to_string())).into_iter().collect(),
            Todo::CustomerBell { customer, .. } => vec![("customer", customer.to_string())],
            Todo::Seen => Vec::new(),
        }
    }
    /// The house or the customer it touches, where the question itself says so. A device is looked at in `gear`.
    pub(super) fn whose(&self) -> (Option<Id>, Option<&Id>) {
        match self {
            Todo::Room { location, .. } | Todo::HouseBell { location, .. } | Todo::Test { location, .. } | Todo::HubLog { location } | Todo::MapLook { location } => (Some(location.clone()), None),
            Todo::CustomerBell { customer, .. } => (None, Some(customer)),
            _ => (None, None),
        }
    }
}

/// The most OvrC's page lets one type.
const NAME: usize = 30;
const OUTLET_NAME: usize = 31;

fn a_name(s: &str, most: usize) -> AreaResult<String> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > most || s.chars().any(char::is_control) {
        return Err(AreaError::bad_request(format!("A name has 1 to {most} characters.")));
    }
    Ok(s.to_string())
}

/// The names OvrC's page gives the modes of an outlet.
fn mode_name(m: &str) -> &str {
    match m {
        "NORMAL" => "Normal",
        "ENABLED" => "Enabled",
        "DISABLED" => "Disabled",
        "RESET_ONLY" => "Restart only",
        other => other,
    }
}

/// Only a person, in the program: the same code the program itself uses for that.
pub(crate) fn for_a_person(why: String) -> AreaError {
    AreaError::new(403, "person_only", format!("{why} Only a person can do this, in the program: OvrC, the page of this device. Nothing was sent."))
}

pub(super) fn from(op: &str, a: &Args) -> AreaResult<Option<Todo>> {
    let id = |k: &str| Id::new(a.str(k)?);
    let device = || id("device");
    let list = || -> AreaResult<Vec<Id>> {
        let mut all: Vec<Id> = Vec::new();
        for v in a.value("devices")?.as_array().ok_or_else(|| AreaError::bad_request("\"devices\" is a list of ids."))? {
            let d = Id::new(v.as_str().unwrap_or(""))?;
            if !all.contains(&d) {
                all.push(d);
            }
        }
        if all.is_empty() { Err(AreaError::bad_request("Choose at least one device.")) } else { Ok(all) }
    };
    let port = || -> AreaResult<String> { Ok(a.str("port")?.trim().to_ascii_lowercase()) };
    Ok(Some(match op {
        "device_change" => match (a.opt_str("name")?, a.opt_str("note")?) {
            (Some(n), None) => Todo::Name { device: device()?, name: a_name(n, NAME)? },
            (None, Some(n)) => Todo::Note { device: device()?, note: n.trim().to_string() },
            _ => return Err(AreaError::bad_request("Give a name or a note, one at a time.")),
        },
        "device_room" => Todo::Room { location: id("location")?, devices: list()?, room: a.str("room")?.to_string() },
        "device_bell" => Todo::Bell { devices: list()?, on: a.bool("on")? },
        "house_bell" => match (a.opt_str("location")?, a.opt_str("customer")?) {
            (Some(l), None) => Todo::HouseBell { location: Id::new(l)?, on: a.bool("on")? },
            (None, Some(c)) => Todo::CustomerBell { customer: Id::new(c)?, on: a.bool("on")? },
            _ => return Err(AreaError::bad_request("Give a location or a customer.")),
        },
        "device_web" => Todo::Web { device: device()?, port: a.opt_i64("port")?.and_then(|p| u32::try_from(p).ok()) },
        "outlet_change" => {
            let outlet = u32::try_from(a.i64("outlet")?).map_err(|_| AreaError::bad_request("\"outlet\" is the number of the outlet, from 1."))?;
            let name = a.opt_str("name")?.map(|n| a_name(n, OUTLET_NAME)).transpose()?;
            name.as_deref().map(an_outlet_name).transpose()?;
            let delay = a.opt_i64("delay")?.map(|d| u32::try_from(d).ok().filter(|d| (1..=600).contains(d)).ok_or_else(|| AreaError::bad_request("The wait is 1 to 600 seconds."))).transpose()?;
            Todo::Outlet { device: device()?, outlet, name, mode: a.opt_str("mode")?.map(|m| m.trim().to_ascii_uppercase()), delay }
        }
        "outlets_back" => Todo::OutletsBack { device: device()? },
        "names_write" => Todo::Names { device: device()?, names: a_list_of_names(a)?, person: false },
        "ports_back" => Todo::PortsBack { device: device()?, person: false },
        // Without names: the old ones.
        "names_network" => match a.get("names") {
            Some(v) if !v.is_null() => Todo::Names { device: device()?, names: a_list_of_names(a)?, person: true },
            _ => Todo::PortsBack { device: device()?, person: true },
        },
        "port_change" => Todo::PortName { device: device()?, port: port()?, name: a_name(a.str("name")?, NAME)?, person: false },
        "port_restart" => Todo::PortRestart { device: device()?, port: port()?, person: false },
        "port_power" => Todo::PortPower { device: device()?, port: port()?, on: a.bool("on")?, person: false },
        "port_network" => match a.str("do")? {
            "on" | "off" => Todo::PortPower { device: device()?, port: port()?, on: a.str("do")? == "on", person: true },
            "name" => Todo::PortName { device: device()?, port: port()?, name: a_name(a.str("name")?, NAME)?, person: true },
            "restart" => Todo::PortRestart { device: device()?, port: port()?, person: true },
            _ => return Err(AreaError::bad_request("\"do\" is name, restart, on or off.")),
        },
        "unit_restart" => Todo::Unit { device: device()? },
        "line_test" => match a.str("do")? {
            "speed" => Todo::Test { location: id("location")?, speed: true },
            "ping" => Todo::Test { location: id("location")?, speed: false },
            _ => return Err(AreaError::bad_request("\"do\" is speed or ping.")),
        },
        "device_forget" => Todo::Forget { device: device()? },
        "hub_log" => Todo::HubLog { location: id("location")? },
        "map_look" => Todo::MapLook { location: id("location")? },
        "notices_seen" => Todo::Seen,
        _ => return Ok(None),
    }))
}

/// `[{ at, name }]`: `at` is the number of an outlet, or the key of a port.
fn a_list_of_names(a: &Args) -> AreaResult<Vec<(String, String)>> {
    let mut out: Vec<(String, String)> = Vec::new();
    for v in a.value("names")?.as_array().ok_or_else(|| AreaError::bad_request("\"names\" is a list of { at, name }."))? {
        let at = v["at"].as_str().map(|s| s.trim().to_ascii_lowercase()).or_else(|| v["at"].as_u64().map(|n| n.to_string())).filter(|s| !s.is_empty());
        let (Some(at), Some(n)) = (at, v["name"].as_str()) else { return Err(AreaError::bad_request("Each name needs \"at\" and \"name\".")) };
        if out.iter().any(|o| o.0 == at) {
            return Err(AreaError::bad_request(format!("{at} is in the list twice.")));
        }
        out.push((at, a_name(n, OUTLET_NAME)?));
    }
    if out.is_empty() { Err(AreaError::bad_request("There is no name in the list.")) } else { Ok(out) }
}
fn an_outlet_name(n: &str) -> AreaResult<()> {
    if n.contains(['\'', '"', ';', '/', '\\']) { Err(AreaError::bad_request(format!("The name of an outlet cannot have ' \" ; / or \\ in it: {n}"))) } else { Ok(()) }
}

fn already(says: &str) -> AreaResult {
    Ok(json!({ "sent": false, "done": true, "says": says }))
}

/// `false`: a read afterwards shows that it is not so.
fn outcome(there: Option<bool>, yes: String, no: &str) -> (Option<bool>, String) {
    match there {
        Some(true) => (Some(true), yes),
        Some(false) => (Some(false), no.to_string()),
        None => (None, "It was sent. OvrC did not show afterwards whether it took. Look again in a moment.".into()),
    }
}

const NOT_TAKEN: &str = "OvrC took it and still shows the old one. Look again in a moment before you repeat it.";
const NEW_OUTLETS: &str = "OvrC did not show the whole settings of this WattBox, so the program does not change them. On the house's own network, use Tools > Power outlets.";

/// The outlets as a change sends them back: exactly the four fields of OvrC's own page.
fn outlet_sets(v: &Value) -> Option<Vec<OutletSet>> {
    let list = v.get("outlets")?.as_array().filter(|l| !l.is_empty())?;
    list.iter().map(|o| Some(OutletSet { number: number(o, "number").filter(|n| *n > 0)?, name: o.get("name")?.as_str()?.to_string(), delay: number(o, "powerOnDelay")?, method: text(o, "outletMethod")? })).collect()
}

/// What is different, in words.
fn outlet_words(old: &OutletSet, new: &OutletSet) -> Vec<String> {
    let mut w = Vec::new();
    if old.name != new.name {
        w.push(format!("its name from \"{}\" to \"{}\"", old.name, new.name));
    }
    if old.method != new.method {
        w.push(format!("its mode from {} to {}", mode_name(&old.method), mode_name(&new.method)));
    }
    if old.delay != new.delay {
        w.push(format!("its wait before it comes on from {} to {} seconds", old.delay, new.delay));
    }
    w
}

impl Desk {
    pub(super) async fn gear(&self, t: &Todo, said: Option<String>) -> AreaResult {
        match t {
            Todo::Name { device, name } => self.describe(t, device, Some(name), None, said).await,
            Todo::Note { device, note } => self.describe(t, device, None, Some(note), said).await,
            Todo::Room { location, devices, room } => self.to_room(t, location, devices, room, said).await,
            Todo::Bell { devices, on } => self.bell(t, devices, *on, said).await,
            Todo::HouseBell { location, on } => self.house_bell(t, Some(location), None, *on, said).await,
            Todo::CustomerBell { customer, on } => self.house_bell(t, None, Some(customer), *on, said).await,
            Todo::Web { device, port } => self.web(t, device, *port, said).await,
            Todo::Outlet { device, outlet, name, mode, delay } => self.outlet_change(t, device, *outlet, (name.as_deref(), mode.as_deref(), *delay), said).await,
            Todo::OutletsBack { device } => self.outlets_back(t, device, said).await,
            Todo::Names { device, names, person } => self.names(t, device, names, *person, said).await,
            Todo::PortsBack { device, person } => self.ports_back(t, device, *person, said).await,
            Todo::PortName { device, port, name, person } => self.port_name(t, device, port, name, *person, said).await,
            Todo::PortRestart { device, port, person } => self.port_restart(t, device, port, *person, said).await,
            Todo::PortPower { device, port, on, person } => self.port_power(t, device, port, *on, *person, said).await,
            Todo::Unit { device } => self.unit_restart(t, device, said).await,
            Todo::Test { location, speed } => self.line_test(t, location, *speed, said).await,
            Todo::Forget { device } => self.forget(t, device, said).await,
            Todo::HubLog { location } => self.hub_log(t, location, said).await,
            Todo::MapLook { location } => self.map_look(t, location, said).await,
            Todo::Seen => self.notices_seen(t, said).await,
        }
    }

    fn ask_gear(&self, t: &Todo, said: &Option<String>, name: &str, says: &str, warnings: Vec<String>, typed: Option<String>) -> AreaResult<()> {
        self.asked(&Any::Gear(Box::new(t.clone())), said, name, says, warnings, typed)
    }

    /// The device now, and its house. Not in the house of another dealer.
    pub(super) async fn his_device(&self, id: &Id, fresh: bool) -> AreaResult<(Value, crate::house::Place)> {
        let d = self.details(id, true).await?;
        let place = self.place_of(&d.v).await?;
        self.refuse_shared(Some(&Id::new(&place.id)?), None, fresh).await?;
        Ok((d.v.clone(), place))
    }

    fn device_changed(&self, id: &Id, place: &str) {
        self.stale(&[&format!("detail:{id}"), &format!("devices:{place}")]);
    }

    // --------------------------------------------------------------- name, note, room, bell

    async fn describe(&self, t: &Todo, id: &Id, new_name: Option<&String>, note: Option<&String>, said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        let n = name(&v);
        let (field, old, new) = match (new_name, note) {
            (Some(x), _) => ("name", text(&v, "name").unwrap_or_default(), x),
            (_, Some(x)) => ("notes", text(&v, "notes").unwrap_or_default(), x),
            _ => return Err(AreaError::bad_request("Give a name or a note.")),
        };
        if old == *new {
            return already("OvrC has it like this already.");
        }
        let says = match (field, old.is_empty(), new.is_empty()) {
            ("name", ..) => format!("Rename \"{n}\" at {place} to \"{new}\" in OvrC?"),
            (_, _, true) => format!("Take the note off \"{n}\" at {place}? It says: \"{old}\"."),
            (_, true, _) => format!("Write a note on \"{n}\" at {place}? \"{new}\""),
            _ => format!("Change the note on \"{n}\" at {place}? Old: \"{old}\". New: \"{new}\"."),
        };
        self.ask_gear(t, &said, &n, &says, Vec::new(), None)?;
        let _busy = self.begin(id.as_str())?;
        let what = if field == "name" { What::Name { device: id.clone(), name: new.clone() } } else { What::Note { device: id.clone(), note: new.clone() } };
        let went = self.send(self.prepared(what)?).await?;
        self.device_changed(id, &place.id);
        let after = self.details(id, true).await.ok().map(|d| text(&d.v, field).unwrap_or_default() == *new);
        let (done, says) = outcome(after, if field == "name" { format!("It is \"{new}\" in OvrC now.") } else { "The note is in OvrC now.".into() }, NOT_TAKEN);
        Ok(told(&went, done, says, json!({ "device": id.as_str(), "name": if field == "name" { new } else { &n }, "old": old })))
    }

    /// Rooms of a location: id and name.
    pub async fn room_list(&self, l: &Id) -> AreaResult<Vec<(String, String)>> {
        let mut all: Vec<(String, String)> = self.rooms(l).await?.into_iter().collect();
        all.sort_by_key(|r| r.1.to_lowercase());
        Ok(all)
    }

    async fn to_room(&self, t: &Todo, l: &Id, ids: &[Id], room: &str, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        let rooms = self.room_list(l).await?;
        let to = rooms.iter().find(|r| r.0 == room).ok_or_else(|| AreaError::not_found("OvrC has no such room in this house. Press Refresh."))?;
        let list = self.device_rows(l, true).await?;
        let gear = rows(&list.v, &["items"])?;
        let mut names = Vec::new();
        for id in ids {
            let d = gear.iter().find(|d| text(d, "deviceId").as_deref() == Some(id.as_str())).ok_or_else(|| AreaError::not_found("One of these devices is not in this house any more. Press Refresh."))?;
            if text(d, "roomId").as_deref() != Some(room) {
                names.push((id.clone(), name(d)));
            }
        }
        if names.is_empty() {
            return already("They are in this room already.");
        }
        let which = names.iter().map(|n| format!("\"{}\"", n.1)).collect::<Vec<_>>().join(", ");
        let says = format!("Put {which} into the room \"{}\" at {place} in OvrC?", to.1);
        self.ask_gear(t, &said, &to.1, &says, Vec::new(), None)?;
        let _busy = self.begin(l.as_str())?;
        let moved: Vec<Id> = names.into_iter().map(|n| n.0).collect();
        let went = self.send(self.prepared(What::Room { location: l.clone(), devices: moved.clone(), room: room.into() })?).await?;
        for id in &moved {
            self.device_changed(id, l.as_str());
        }
        let after = self.device_rows(l, true).await.ok().and_then(|g| Some(rows(&g.v, &["items"]).ok()?.iter().filter(|d| moved.iter().any(|m| text(d, "deviceId").as_deref() == Some(m.as_str()))).all(|d| text(d, "roomId").as_deref() == Some(room))));
        let (done, says) = outcome(after, format!("{} in \"{}\" now.", if moved.len() == 1 { "It is".into() } else { format!("The {} are", how_many(moved.len())) }, to.1), NOT_TAKEN);
        Ok(told(&went, done, says, json!({ "room": to.1 })))
    }

    async fn bell(&self, t: &Todo, ids: &[Id], on: bool, said: Option<String>) -> AreaResult {
        let (mut all, mut place) = (Vec::new(), None);
        for id in ids {
            let (v, p) = self.his_device(id, said.is_some()).await?;
            if place.as_ref().is_some_and(|x: &crate::house::Place| x.id != p.id) {
                return Err(AreaError::bad_request("Only devices of one house at a time."));
            }
            place = Some(p);
            // OvrC takes the bell only for a device with a name of its own.
            let Some(n) = text(&v, "name") else { return Err(AreaError::conflict("One of these devices has no name yet. Name it first, then switch its notifications on.")) };
            if v.get("hasNotificationsEnabled") != Some(&json!(on)) {
                all.push((id.clone(), n));
            }
        }
        let Some(place) = place.filter(|_| !all.is_empty()) else { return already(if on { "Their notifications are on already." } else { "Their notifications are off already." }) };
        let which = all.iter().map(|n| format!("\"{}\"", n.1)).collect::<Vec<_>>().join(", ");
        let says = if on { format!("Switch the notifications of {which} at {place} on? OvrC then tells you when it goes down.") } else { format!("Switch the notifications of {which} at {place} off? OvrC then does not tell you any more when it goes down.") };
        self.ask_gear(t, &said, &all[0].1, &says, Vec::new(), None)?;
        let _busy = self.begin(all[0].0.as_str())?;
        let ids: Vec<Id> = all.into_iter().map(|a| a.0).collect();
        let went = self.send(self.prepared(What::Bell { devices: ids.clone(), on })?).await?;
        let mut after = Some(true);
        for id in &ids {
            self.device_changed(id, &place.id);
            let now = self.details(id, true).await.ok().and_then(|d| super::is(&d.v, "hasNotificationsEnabled"));
            after = match (after, now) {
                (Some(false), _) => Some(false),
                (a, Some(n)) if n == on => a,
                (_, Some(_)) => Some(false),
                (_, None) => None,
            };
        }
        let (done, says) = outcome(after, format!("Notifications are {} now.", if on { "on" } else { "off" }), NOT_TAKEN);
        Ok(told(&went, done, says, json!({ "on": on })))
    }

    async fn house_bell(&self, t: &Todo, l: Option<&Id>, c: Option<&Id>, on: bool, said: Option<String>) -> AreaResult {
        let all = self.all_customers(said.is_some()).await?;
        let gone = || AreaError::not_found("OvrC does not show this in your account.");
        let (who, houses, key) = match (l, c) {
            (Some(l), _) => (self.place(l).await?.to_string(), vec![l.clone()], l),
            (_, Some(c)) => {
                let x = all.list.iter().find(|x| x.id == c.as_str()).ok_or_else(gone)?;
                (x.name.clone(), x.locations.iter().filter_map(|l| Id::new(&l.id).ok()).collect(), c)
            }
            _ => return Err(gone()),
        };
        let mut n = 0;
        for h in &houses {
            n += rows(&self.device_rows(h, true).await?.v, &["items"])?.iter().filter(|d| mine(d)).count();
        }
        let what = if l.is_some() { "this house".to_string() } else { format!("this customer, {} house{}", houses.len(), if houses.len() == 1 { "" } else { "s" }) };
        let says = format!("Switch the notifications of {who} {}? It is for {what} with {}.", if on { "on" } else { "off" }, how_many(n));
        let warnings = if on { Vec::new() } else { vec!["OvrC then tells you nothing when something there goes down.".into()] };
        self.ask_gear(t, &said, &who, &says, warnings, None)?;
        let _busy = self.begin(key.as_str())?;
        let what = match l {
            Some(l) => What::HouseBell { location: l.clone(), on },
            None => What::CustomerBell { customer: key.clone(), on },
        };
        let went = self.send(self.prepared(what)?).await?;
        for h in &houses {
            self.stale(&[&format!("record:{h}"), &format!("devices:{h}")]);
        }
        // Only the record of a location says it.
        let mut after = Some(true);
        for h in &houses {
            after = match self.place_record(h).await.ok().and_then(|r| r.told()["notify"].as_bool()) {
                Some(b) if b == on => after,
                Some(_) => Some(false),
                None => after.filter(|a| !a),
            };
        }
        let (done, says) = outcome(after, format!("Notifications are {} now.", if on { "on" } else { "off" }), NOT_TAKEN);
        Ok(told(&went, done, says, json!({ "on": on, "devices": n })))
    }

    // --------------------------------------------------------------- its own web page

    async fn web(&self, t: &Todo, id: &Id, port: Option<u32>, said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        let n = name(&v);
        if !matches!(Line::of(&v), Line::Online | Line::CloudOnly | Line::HubOnly) {
            return Err(AreaError::conflict("It does not answer, so its page cannot be opened from here."));
        }
        let pages = web_pages(&v);
        let page = match port {
            Some(p) => pages.iter().find(|w| w.port == p),
            // The safe one first.
            None => pages.iter().find(|w| w.protocol == "HTTPS").or(pages.first()),
        };
        let page = page.ok_or_else(|| AreaError::conflict("OvrC knows no web page of this device."))?;
        let says = format!("Open the web page of \"{n}\" at {place} (port {})? OvrC makes a line to it that lasts about 15 minutes.", page.port);
        self.ask_gear(t, &said, &n, &says, Vec::new(), None)?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::Web { device: id.clone(), through: page.through.clone(), protocol: page.protocol.clone(), port: page.port })?).await?;
        // As OvrC's page makes the address: `raw://` goes away, and without a scheme it gets the one of the page.
        let link = text(went.answer(), "url").map(|u| u.strip_prefix("raw://").map(str::to_string).unwrap_or(u)).map(|u| if u.contains("://") { u } else { format!("{}://{u}", page.protocol.to_lowercase()) });
        let link = link.filter(|u| (u.starts_with("https://") || u.starts_with("http://")) && !u.contains(char::is_whitespace));
        let says = if link.is_some() { "The line is open for about 15 minutes." } else { "OvrC gave no address for the page." };
        Ok(told(&went, Some(link.is_some()), says, json!({ "link": link, "name": n })))
    }

    // --------------------------------------------------------------- outlets

    /// The whole settings of a WattBox, read now, with what OvrC sent.
    async fn whole_outlets(&self, id: &Id) -> AreaResult<(Vec<OutletSet>, Value)> {
        let g = self.got(&format!("outlet-names:{id}"), 0, true, Call::OutletNames(id.clone()), Tries::Patient).await?;
        Ok((outlet_sets(&g.v).ok_or_else(|| AreaError::unsupported(NEW_OUTLETS))?, g.v.clone()))
    }

    async fn outlet_change(&self, t: &Todo, id: &Id, outlet: u32, (new_name, mode, delay): (Option<&str>, Option<&str>, Option<u32>), said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        if kind(&v).0 != "WATTBOX" {
            return Err(AreaError::bad_request("Only a WattBox has outlets."));
        }
        let (all, record) = self.whole_outlets(id).await?;
        let no = || AreaError::not_found("This WattBox has no such outlet.");
        let at = all.iter().position(|o| o.number == i64::from(outlet)).ok_or_else(no)?;
        let mut new = all.clone();
        if let Some(n) = new_name {
            new[at].name = n.into();
        }
        if let Some(d) = delay {
            new[at].delay = i64::from(d);
            if let Some(o) = all.iter().enumerate().find(|(i, o)| *i != at && o.delay == i64::from(d)) {
                return Err(AreaError::conflict(format!("Outlet {} waits {d} seconds already. Each outlet needs its own wait, so that they do not all come on at once.", o.1.number)));
            }
        }
        if let Some(m) = mode {
            let may: Vec<String> = record["outlets"][at]["methodOptions"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(str::to_string)).collect();
            if !may.iter().any(|x| x == m) {
                return Err(AreaError::conflict(format!("This outlet cannot be set to {}.", mode_name(m))));
            }
            let status = self.got(&format!("outlets:{id}"), 0, true, Call::OutletStatus(id.clone()), Tries::Patient).await?;
            let now = outlets_in(&status.v, &record).and_then(|l| l.into_iter().find(|o| o.number == outlet)).ok_or_else(|| AreaError::unsupported(NEW_OUTLETS))?;
            if m == "RESET_ONLY" && !now.on {
                return Err(AreaError::conflict("This outlet is off. Switch it on first: set to restart only, nobody can switch it on any more."));
            }
            let plugged = self.wiring(&place.id, false).await.on_outlet(id.as_str(), outlet);
            if m == "DISABLED" && (now.network() || plugged.iter().any(|o| super::seen::carries(&o.kind))) {
                return Err(AreaError::conflict("It looks like the way to this house, so it is not disabled from here. \"Restart only\" is the mode that protects it."));
            }
            new[at].method = m.into();
        }
        let words = outlet_words(&all[at], &new[at]);
        if words.is_empty() {
            return already("The outlet is like this already.");
        }
        let n = all[at].name.clone();
        let says = format!("Change outlet {outlet}, \"{n}\", of \"{}\" at {place}: {}? The power stays as it is.", name(&v), words.join(", "));
        let warnings = vec!["OvrC takes the settings of all outlets in one piece. The program sends the others back as they are, and keeps the old list.".into()];
        self.ask_gear(t, &said, &n, &says, warnings, None)?;
        self.send_outlets(id, new, record, says_done(outlet, &words)).await
    }

    /// Send the whole list, once, and compare.
    async fn send_outlets(&self, id: &Id, new: Vec<OutletSet>, record: Value, done_says: String) -> AreaResult {
        let _busy = self.begin(id.as_str())?;
        let r = self.prepared(What::Outlets { device: id.clone(), outlets: new.clone() })?;
        self.keep_record("outlets", id, record)?;
        let went = self.send(r).await?;
        self.stale(&[&format!("outlets:{id}"), &format!("outlet-names:{id}")]);
        let now = self.whole_outlets(id).await.ok().map(|x| x.0);
        let off: Vec<i64> = now.iter().flatten().zip(&new).filter(|(a, b)| a != b).map(|(_, b)| b.number).collect();
        let (done, says) = outcome(now.map(|n| n.len() == new.len() && off.is_empty()), done_says, NOT_TAKEN);
        Ok(told(&went, done, says, json!({ "device": id.as_str(), "different": off, "can_go_back": true })))
    }

    /// The settings from before the last change made here.
    async fn outlets_back(&self, t: &Todo, id: &Id, said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        let kept = self.kept_record("outlets", id).ok_or_else(|| AreaError::not_found("This computer kept no older settings of this WattBox."))?;
        let old = outlet_sets(&kept.1).ok_or_else(|| AreaError::unsupported(NEW_OUTLETS))?;
        let (all, record) = self.whole_outlets(id).await?;
        if all.len() != old.len() || all.iter().zip(&old).any(|(a, b)| a.number != b.number) {
            return Err(AreaError::conflict("The WattBox has other outlets than it had then."));
        }
        let words: Vec<String> = all.iter().zip(&old).filter(|(a, b)| a != b).map(|(a, b)| format!("outlet {}: {}", a.number, outlet_words(a, b).join(", "))).collect();
        if words.is_empty() {
            return already("The outlets are as they were already.");
        }
        let n = name(&v);
        let says = format!("Put the outlets of \"{n}\" at {place} back as they were before the last change? {}.", words.join("; "));
        self.ask_gear(t, &said, &n, &says, vec!["The power stays as it is.".into()], None)?;
        self.send_outlets(id, old, record, "The outlets are as they were.".into()).await
    }

    // --------------------------------------------------------------- ports

    async fn one_port(&self, id: &Id, key: &str, fresh: bool) -> AreaResult<(String, crate::house::Place, Vec<Port>, Port, Value)> {
        let (d, place, ports, raw) = self.ports_of(id, true).await?;
        self.refuse_shared(Some(&Id::new(&place.id)?), None, fresh).await?;
        let ports = ports.ok_or_else(|| AreaError::unsupported("OvrC did not show the ports of this device in a way the program knows, so nothing can be changed here."))?;
        let p = ports.iter().find(|p| p.key == key).cloned().ok_or_else(|| AreaError::not_found("This device has no such port."))?;
        Ok((name(&d.v), place, ports, p, raw))
    }

    async fn port_name(&self, t: &Todo, id: &Id, key: &str, new: &str, person: bool, said: Option<String>) -> AreaResult {
        let (n, place, _, p, raw) = self.one_port(id, key, said.is_some()).await?;
        if p.name.as_deref() == Some(new) {
            return already("The port has this name already.");
        }
        let label = p.label();
        let why = p.feeds.clone();
        if let (Some(why), false) = (&why, person) {
            return Err(for_a_person(format!("The house needs {label} to stay online: {why}.")));
        }
        let body = port_body(&raw, &[(p.key.clone(), new.to_string())])?;
        let mut says = format!("Rename {label} of \"{n}\" at {place} to \"{new}\"?");
        let mut warnings = vec!["OvrC takes the settings of all ports in one piece. The program sends speed and duplex back as they are, and keeps the old list.".to_string()];
        if let Some(why) = &why {
            says += &format!(" The house needs this port to stay online: {why}. Type its name to go on.");
            warnings.push("If the switch starts its ports anew for this, the house is off the internet for a moment.".into());
        }
        self.ask_gear(t, &said, &label, &says, warnings, why.map(|_| label.clone()))?;
        self.send_ports(id, raw, body, &[(key.to_string(), new.to_string())], format!("The port is \"{new}\" now.")).await
    }

    /// Send all ports, once, and compare the names.
    async fn send_ports(&self, id: &Id, raw: Value, (lan, wan): (Vec<Value>, Vec<Value>), names: &[(String, String)], done_says: String) -> AreaResult {
        let _busy = self.begin(id.as_str())?;
        let r = self.prepared(What::Ports { device: id.clone(), lan, wan })?;
        self.keep_record("ports", id, raw)?;
        let went = self.send(r).await?;
        self.stale(&[&format!("ports:{id}")]);
        let now = match self.ports_of(id, true).await {
            Ok((_, _, Some(l), _)) => Some(l),
            _ => None,
        };
        let off: Vec<&str> = names.iter().filter(|(k, n)| now.iter().flatten().any(|p| p.key == *k && p.name.as_deref().unwrap_or("") != n)).map(|n| n.0.as_str()).collect();
        let (done, says) = outcome(now.is_some().then_some(off.is_empty()), done_says, NOT_TAKEN);
        Ok(told(&went, done, says, json!({ "device": id.as_str(), "different": off, "can_go_back": true })))
    }

    /// The names of the map, on a whole WattBox or switch: asked once for all of them.
    async fn names(&self, t: &Todo, id: &Id, names: &[(String, String)], person: bool, said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        if kind(&v).0 != "WATTBOX" {
            return self.port_names(t, id, names, person, said, false).await;
        }
        let (all, record) = self.whole_outlets(id).await?;
        let mut new = all.clone();
        for (at, n) in names {
            an_outlet_name(n)?;
            let o = new.iter_mut().find(|o| o.number.to_string() == *at).ok_or_else(|| AreaError::not_found(format!("This WattBox has no outlet {at}.")))?;
            o.name = n.clone();
        }
        let words = renamed(all.iter().zip(&new).filter(|(a, b)| a != b).map(|(a, b)| (format!("outlet {}", a.number), a.name.clone(), b.name.clone())));
        if words.is_empty() {
            return already("The outlets have these names already.");
        }
        let n = name(&v);
        let says = format!("Write {} of the outlets of \"{n}\" at {place}? {}. The power stays as it is.", how_many_names(words.len()), words.join("; "));
        let warnings = vec!["OvrC takes the settings of all outlets in one piece. The program sends the others back as they are, and keeps the old list.".into()];
        self.ask_gear(t, &said, &n, &says, warnings, None)?;
        self.send_outlets(id, new, record, "The names are on the outlets now.".into()).await
    }

    async fn port_names(&self, t: &Todo, id: &Id, names: &[(String, String)], person: bool, said: Option<String>, back: bool) -> AreaResult {
        let (d, place, ports, raw) = self.ports_of(id, true).await?;
        self.refuse_shared(Some(&Id::new(&place.id)?), None, said.is_some()).await?;
        let ports = ports.ok_or_else(|| AreaError::unsupported("OvrC did not show the ports of this device in a way the program knows, so nothing can be changed here."))?;
        let n = name(&d.v);
        let (mut change, mut words, mut feeds) = (Vec::new(), Vec::new(), None);
        for (at, new) in names {
            if new.chars().count() > NAME {
                return Err(AreaError::bad_request(format!("The name of a port has at most {NAME} characters: {new}")));
            }
            let p = ports.iter().find(|p| p.key == *at).ok_or_else(|| AreaError::not_found(format!("This device has no port {at}.")))?;
            let old = p.name.clone().unwrap_or_default();
            if old == *new {
                continue;
            }
            words.push((format!("{} {}", if p.wan { "WAN" } else { "port" }, p.at + 1), old, new.clone()));
            change.push((at.clone(), new.clone()));
            feeds = feeds.or(p.feeds.as_ref().map(|w| format!("{}: {w}", p.label())));
        }
        if change.is_empty() {
            return already("The ports have these names already.");
        }
        if let (Some(why), false) = (&feeds, person) {
            return Err(for_a_person(format!("The house needs one of these ports to stay online. {why}.")));
        }
        let body = port_body(&raw, &change)?;
        let words = renamed(words.into_iter());
        let mut says = if back { format!("Put the old names of the ports of \"{n}\" at {place} back? {}.", words.join("; ")) } else { format!("Write {} of the ports of \"{n}\" at {place}? {}.", how_many_names(words.len()), words.join("; ")) };
        let mut warnings = vec!["OvrC takes the settings of all ports in one piece. The program sends speed and duplex back as they are, and keeps the old list.".to_string()];
        if let Some(why) = &feeds {
            says += &format!(" The house needs one of them to stay online. {why}. Type the name of the device to go on.");
            warnings.push("If the device starts its ports anew for this, the house is off the internet for a moment.".into());
        }
        self.ask_gear(t, &said, &n, &says, warnings, feeds.map(|_| n.clone()))?;
        self.send_ports(id, raw, body, &change, if back { "The old names are back.".into() } else { "The names are on the ports now.".into() }).await
    }

    async fn ports_back(&self, t: &Todo, id: &Id, person: bool, said: Option<String>) -> AreaResult {
        self.his_device(id, said.is_some()).await?;
        let kept = self.kept_record("ports", id).ok_or_else(|| AreaError::not_found("This computer kept no older names of these ports."))?;
        let list = |k: &str, key: &str| kept.1.get(k).and_then(Value::as_array).into_iter().flatten().enumerate().map(|(i, p)| (format!("{key}-{}", i + 1), text(p, "name").unwrap_or_default())).collect::<Vec<_>>();
        let names = [list("wanPorts", "wan"), list("lanPorts", "lan")].concat();
        self.port_names(t, id, &names, person, said, true).await
    }

    async fn port_restart(&self, t: &Todo, id: &Id, key: &str, person: bool, said: Option<String>) -> AreaResult {
        let (n, place, _, p, _) = self.one_port(id, key, said.is_some()).await?;
        let number = p.cycle.ok_or_else(|| AreaError::conflict("This port gives no power to what is plugged into it, so there is nothing to restart."))?;
        let label = p.label();
        let why = match (&p.feeds, p.unsure) {
            (Some(w), _) => Some(format!("the house needs it to stay online: {w}")),
            (_, true) => Some("OvrC does not know what is plugged into it".into()),
            _ => None,
        };
        if let (Some(why), false) = (&why, person) {
            return Err(for_a_person(format!("{label} of \"{n}\": {why}.")));
        }
        let what = if p.on.is_empty() { "What is plugged into it".to_string() } else { p.on_words() };
        let mut says = format!("Take the power off {label} of \"{n}\" at {place} for a moment? {what} loses its power and starts again.");
        if let Some(why) = &why {
            says += &format!(" Careful: {why}. If it does not come back, nobody may reach the house from here. Type the name of the port to go on.");
        }
        self.ask_gear(t, &said, &label, &says, Vec::new(), why.map(|_| label.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::PortPower { device: id.clone(), port: number })?).await?;
        self.stale(&[&format!("ports:{id}"), &format!("port-power:{id}"), &format!("devices:{}", place.id)]);
        // Nothing OvrC answers proves a restart: the device has to come back.
        let says = format!("Sent. {what} should be back in a minute or two. Look at its state then.");
        Ok(told(&went, None, says, json!({ "device": id.as_str(), "port": key, "on": super::seen::On::told(&p.on) })))
    }

    /// The power settings of all ports, with this one switched, as OvrC's page sends them.
    async fn port_power(&self, t: &Todo, id: &Id, key: &str, on: bool, person: bool, said: Option<String>) -> AreaResult {
        let (n, place, _, p, _) = self.one_port(id, key, said.is_some()).await?;
        let number_of = p.cycle.ok_or_else(|| AreaError::conflict("This port gives no power to what is plugged into it."))?;
        let label = p.label();
        let why = match (&p.feeds, p.unsure) {
            _ if on => None,
            (Some(w), _) => Some(format!("the house needs it to stay online: {w}")),
            (_, true) => Some("OvrC does not know what is plugged into it".into()),
            _ => None,
        };
        if let (Some(why), false) = (&why, person) {
            return Err(for_a_person(format!("{label} of \"{n}\": {why}.")));
        }
        let whole = |v: &Value| v.get("settings").and_then(Value::as_array).filter(|l| !l.is_empty() && l.iter().all(|s| s.get("maxPowerAllocation").is_some() && number(s, "number").is_some())).cloned();
        let slot = format!("port-power:{id}");
        let read = || self.got(&slot, 0, true, Call::PortPower(id.clone()), Tries::Patient);
        let mut all = whole(&read().await?.v).ok_or_else(|| AreaError::unsupported("OvrC did not show the power settings of these ports whole, so the program does not change them."))?;
        let s = all.iter_mut().find(|s| number(s, "number") == Some(i64::from(number_of))).ok_or_else(|| AreaError::not_found("This device has no such port."))?;
        let off = text(s, "maxPowerAllocation").is_some_and(|m| m.eq_ignore_ascii_case("DISABLED"));
        if off != on {
            return already(if on { "The port gives power already." } else { "The port gives no power already." });
        }
        s["maxPowerAllocation"] = json!(if on { "AUTO" } else { "DISABLED" });
        let what = if p.on.is_empty() { "What is plugged into it".to_string() } else { p.on_words() };
        let mut says = if on { format!("Let {label} of \"{n}\" at {place} give power again? {what} starts with it.") } else { format!("Let {label} of \"{n}\" at {place} give no power any more? {what} stays off until somebody switches it on again.") };
        if let Some(why) = &why {
            says += &format!(" Careful: {why}. Nobody may reach the house from here after that. Type the name of the port to go on.");
        }
        let warnings = vec!["OvrC takes the power settings of all ports in one piece. The program sends the others back as they are.".into()];
        self.ask_gear(t, &said, &label, &says, warnings, why.map(|_| label.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::PortPowers { device: id.clone(), settings: all })?).await?;
        self.stale(&[&format!("ports:{id}"), &slot, &format!("devices:{}", place.id)]);
        let after = read().await.ok().and_then(|g| whole(&g.v)).and_then(|l| l.iter().find(|s| number(s, "number") == Some(i64::from(number_of))).and_then(|s| text(s, "maxPowerAllocation")).map(|m| m.eq_ignore_ascii_case("DISABLED") != on));
        let (done, says) = outcome(after, format!("The port {} now.", if on { "gives power" } else { "gives no power" }), NOT_TAKEN);
        Ok(told(&went, done, says, json!({ "device": id.as_str(), "port": key, "on": on })))
    }

    /// Restart one unit that hangs behind a controller of its own (video over IP). OvrC has another call for those.
    async fn unit_restart(&self, t: &Todo, id: &Id, said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        if !behind(&v) {
            return Err(AreaError::bad_request("This device is restarted with the usual Restart."));
        }
        let n = name(&v);
        let says = format!("Restart \"{n}\" at {place}? Picture and sound there are gone for some minutes. Type its name to go on.");
        self.ask_gear(t, &said, &n, &says, vec!["Nobody here has seen yet whether OvrC restarts this one unit only, or the others behind the same controller too.".into()], Some(n.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::Unit(id.clone()))?).await?;
        self.device_changed(id, &place.id);
        Ok(told(&went, None, "Sent. It should be back in a few minutes. Look at its state then.", json!({ "device": id.as_str() })))
    }

    // --------------------------------------------------------------- the house

    async fn line_test(&self, t: &Todo, l: &Id, speed: bool, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        if self.header(l, true).await?.hub["is"] != "yes" {
            return Err(AreaError::conflict("The hub of this house does not answer, so it cannot test anything."));
        }
        let says = if speed { format!("Test the speed of the internet at {place}? The line is full for about a minute.") } else { format!("Ping the network and the internet at {place}?") };
        self.ask_gear(t, &said, &place.name, &says, Vec::new(), None)?;
        let _busy = self.begin(&format!("test:{l}"))?;
        let went = self.send(self.prepared(if speed { What::SpeedTest(l.clone()) } else { What::PingTest(l.clone()) })?).await?;
        self.stale(&[&format!("overview:{l}")]);
        let v = went.answer();
        let n = |v: &Value, k: &str| v.get(k).and_then(|x| x.as_f64().or_else(|| x.as_str()?.trim().parse().ok()));
        if speed {
            let (down, up) = (n(v, "downloadSpeed"), n(v, "uploadSpeed"));
            let says = match (down, up) {
                (Some(d), Some(u)) => format!("{d:.0} Mbps down, {u:.0} Mbps up."),
                _ => "OvrC gave no numbers. Look again in a minute: the last test stands with the house.".into(),
            };
            return Ok(told(&went, Some(down.is_some()), says, json!({ "down": down, "up": up, "provider": text(v, "serviceProvider") })));
        }
        let one = |k: &str| v.get(k).and_then(|x| x.get(0)).and_then(|x| Some((n(x, "result")?, text(x, "host").unwrap_or_default())));
        let (lan, wan) = (one("lan"), one("wan"));
        let part = |what: &str, x: &Option<(f64, String)>| x.as_ref().map_or_else(|| format!("{what}: no answer"), |(ms, h)| format!("{what}: {ms:.0} ms{}", if h.is_empty() { String::new() } else { format!(" ({h})") }));
        let says = format!("{}. {}.", part("In the house", &lan), part("Internet", &wan));
        Ok(told(&went, Some(lan.is_some() || wan.is_some()), says, json!({ "house_ms": lan.map(|x| x.0), "internet_ms": wan.map(|x| x.0) })))
    }

    async fn forget(&self, t: &Todo, id: &Id, said: Option<String>) -> AreaResult {
        let (v, place) = self.his_device(id, said.is_some()).await?;
        let n = name(&v);
        if mine(&v) {
            return Err(AreaError::conflict("This is OvrC's own gear and not only something its hub saw. It is moved or released, not hidden."));
        }
        let mut warnings = Vec::new();
        if Line::of(&v) != Line::Gone {
            warnings.push("The hub sees it right now, so it will probably come back into the list.".into());
        }
        let says = format!("Take \"{n}\" out of OvrC's list at {place}? The device itself is not touched. When the hub sees it again, it comes back.");
        self.ask_gear(t, &said, &n, &says, warnings, None)?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.prepared(What::Forget(id.clone()))?).await?;
        let l = Id::new(&place.id)?;
        self.device_changed(id, &place.id);
        let after = self.device_rows(&l, true).await.ok().and_then(|g| Some(!rows(&g.v, &["items"]).ok()?.iter().any(|d| text(d, "deviceId").as_deref() == Some(id.as_str()))));
        let (done, says) = outcome(after, "It is out of the list.".into(), "OvrC took it, and it still stands in the list.");
        Ok(told(&went, done, says, json!({ "device": id.as_str() })))
    }

    async fn hub_log(&self, t: &Todo, l: &Id, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        let h = self.header(l, true).await?;
        let hub = Id::new(&h.hub_device.ok_or_else(|| AreaError::conflict("OvrC does not say which device is the hub of this house."))?)?;
        if h.hub["is"] != "yes" {
            return Err(AreaError::conflict("The hub of this house does not answer, so it gives no log."));
        }
        let says = format!("Get the log of the hub at {place}? OvrC collects it and sends a mail with a link to it.");
        self.ask_gear(t, &said, &place.name, &says, vec!["The mail goes to the address of your OvrC sign-in, as OvrC's page says it.".into()], None)?;
        let _busy = self.begin(hub.as_str())?;
        let went = self.send(self.prepared(What::HubLog(hub))?).await?;
        Ok(told(&went, None, "Asked for. Look into your mail for the link.", json!({})))
    }

    async fn map_look(&self, t: &Todo, l: &Id, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        let says = format!("Let OvrC look again what is plugged in where at {place}? Nothing in the house changes.");
        self.ask_gear(t, &said, &place.name, &says, Vec::new(), None)?;
        let _busy = self.begin(l.as_str())?;
        let went = self.send(self.prepared(What::MapLook(l.clone()))?).await?;
        self.stale(&[&format!("links:{l}")]);
        Ok(told(&went, None, "OvrC looks now. Refresh the map in a minute.", json!({})))
    }

    async fn notices_seen(&self, t: &Todo, said: Option<String>) -> AreaResult {
        let says = "Mark all notifications of OvrC as seen? Only for you: your colleagues keep theirs. The list stays, only the count goes to zero.";
        self.ask_gear(t, &said, "All notifications", says, Vec::new(), None)?;
        let _busy = self.begin("notices")?;
        let went = self.send(self.prepared(What::Seen)?).await?;
        self.stale(&["unseen", "notices"]);
        let clear = went.clear();
        Ok(told(&went, clear.then_some(true), if clear { "All are marked as seen." } else { "Look at the count in a moment." }, json!({})))
    }

    /// The last record of this kind that was kept before a change.
    pub(super) fn kept_record(&self, what: &str, id: &Id) -> Option<(u64, Value)> {
        let file = self.ctx.data_dir(KEY).ok()?.join("before-changes.json");
        let all: Vec<Value> = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        all.iter().rev().find(|r| r["what"] == what && r["id"] == id.as_str()).map(|r| (r["at"].as_u64().unwrap_or_else(now), r["record"].clone()))
    }
    /// Is there something to put back? `outlets` or `ports`.
    pub fn has_kept(&self, what: &str, id: &Id) -> bool {
        self.kept_record(what, id).is_some()
    }
}

/// Exactly the three fields OvrC's page sends for each port, of all ports: LAN and WAN, with these names changed.
fn port_body(raw: &Value, names: &[(String, String)]) -> AreaResult<(Vec<Value>, Vec<Value>)> {
    let all = |k: &str, key: &str| -> AreaResult<Vec<Value>> {
        raw.get(k)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, x)| {
                let [Some(old), Some(speed), Some(duplex)] = ["name", "setSpeed", "duplex"].map(|f| x.get(f)) else {
                    return Err(AreaError::unsupported("OvrC did not show the whole settings of these ports, so the program does not change them."));
                };
                let here = format!("{key}-{}", i + 1);
                let name = names.iter().find(|n| n.0 == here).map_or_else(|| old.clone(), |n| json!(n.1));
                Ok(json!({ "name": name, "setSpeed": speed, "duplex": duplex }))
            })
            .collect()
    };
    Ok((all("lanPorts", "lan")?, all("wanPorts", "wan")?))
}

fn renamed(all: impl Iterator<Item = (String, String, String)>) -> Vec<String> {
    all.map(|(at, old, new)| {
        let show = |s: String| if s.is_empty() { "no name".to_string() } else { format!("\"{s}\"") };
        format!("{at}: {} becomes {}", show(old), show(new))
    })
    .collect()
}
fn how_many_names(n: usize) -> String {
    if n == 1 { "1 name".into() } else { format!("{n} names") }
}

fn says_done(outlet: u32, words: &[String]) -> String {
    format!("Outlet {outlet} is changed: {}.", words.join(", "))
}

/// It hangs behind a controller of its own, and OvrC restarts it with another call.
pub fn behind(v: &Value) -> bool {
    text(v, "class").is_some_and(|c| c.eq_ignore_ascii_case("PROXY"))
}
