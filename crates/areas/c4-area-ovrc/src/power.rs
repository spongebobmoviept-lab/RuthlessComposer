//! Restarting a device, and the outlets of a WattBox. Each change asks first, goes out once, and is
//! read back.

use crate::house::{kind, mine, name, number, rows, text, Line};
use crate::takeover::{carries, for_a_person, On};
use crate::way::Tries;
use crate::wire::{Call, Id, Kind, Switch, Trouble};
use crate::{now, soft, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::collections::HashSet;
use std::time::Duration;
use tokio::time::{sleep, Instant};

/// After a restart the device takes no other for this long, or until it was gone and is back.
const REST: Duration = Duration::from_secs(300);
/// How long an outlet is read back.
const BACK: Duration = Duration::from_secs(15);

const MAYBE: &str = "It may have happened all the same. Look before you repeat it.";
const NEW_SHAPE: &str = "OvrC's answer for this WattBox is new to the program. On the house's own network, use Tools > Power outlets.";

impl Switch {
    /// As the op `outlet_set` calls it.
    pub fn key(self) -> &'static str {
        match self {
            Switch::On => "on",
            Switch::Off => "off",
            Switch::Restart => "restart",
        }
    }
}

/// What an open question is about.
#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    Restart(Id),
    /// `person`: it came through the op for persons only (`outlet_network`).
    Outlet { device: Id, outlet: u32, to: Switch, person: bool },
    /// A step of taking a system over.
    Takeover(crate::takeover::Todo),
}

/// A change without a clear answer is not a change that did not happen.
pub fn unclear(t: Trouble) -> AreaError {
    match t.kind {
        Kind::NoAnswer => AreaError::new(504, "no_clear_answer", format!("No answer from OvrC. {MAYBE}")),
        Kind::Strange => AreaError::new(502, "no_clear_answer", format!("OvrC did not answer clearly. {MAYBE}")).with_detail(t.numbers()),
        _ => t.into(),
    }
}

pub fn why_not_restart(v: &Value) -> Option<&'static str> {
    if crate::takeover::updating(v) {
        return Some(crate::takeover::BUSY);
    }
    if crate::takeover::behind(v) {
        return Some("It hangs behind a controller of its own. OvrC has another restart for it, for a person only.");
    }
    if text(v, "platform").as_deref() == Some("AccessNetworksWAP") && text(v, "rebootAction").is_some_and(|r| r.to_uppercase().contains("ANU")) {
        return Some("OvrC restarts this access point through its Wi-Fi controller, and the program does not know that way yet. Restart the port of the switch it hangs on.");
    }
    if !mine(v) {
        return Some("The hub only saw this device on the network. OvrC cannot restart it.");
    }
    if v.get("canReboot") == Some(&json!(false)) {
        return Some("OvrC cannot restart this kind of device.");
    }
    match Line::of(v) {
        Line::Online | Line::CloudOnly => None,
        Line::HubOnly => Some("It has no line to OvrC right now, so it cannot be restarted from here."),
        Line::Gone => Some("It does not answer, so it cannot be restarted from here."),
        Line::Unknown => Some("OvrC does not know whether it answers. Press Refresh."),
    }
}

/// By its name, does this outlet feed the way to the house? Short words count only as whole words.
pub fn feeds_the_network(name: &str) -> bool {
    let n = name.to_lowercase().replace("wi-fi", "wifi");
    let long = ["modem", "router", "gateway", "firewall", "internet", "switch", "network", "uplink", "fiber", "wifi", "starlink", "wattbox"];
    long.iter().any(|w| n.contains(w)) || n.split(|c: char| !c.is_alphabetic()).any(|p| ["hub", "wan", "ont", "isp", "poe"].contains(&p))
}

/// One outlet of a WattBox.
#[derive(Clone, Debug, PartialEq)]
pub struct Outlet {
    /// Counted from 1. This goes back to OvrC.
    pub number: u32,
    pub name: Option<String>,
    pub on: bool,
    method: Option<String>,
    tripped: Option<bool>,
    watts: Option<f64>,
    amps: Option<f64>,
}

/// The outlets in the two answers. The numbers count from 1, the lists of the status from 0. When
/// anything does not fit together, nothing is understood, and nothing can be switched.
pub fn outlets_in(status: &Value, settings: &Value) -> Option<Vec<Outlet>> {
    let list = |v: &Value, k: &str| v.get(k).and_then(Value::as_array).cloned();
    let on: Vec<bool> = list(status, "outletStatus")?.iter().map(Value::as_bool).collect::<Option<_>>()?;
    let extra = |k: &str| list(status, k).unwrap_or_default();
    let (power, current, trips) = (extra("outletPower"), extra("outletCurrent"), extra("ocpTriggered"));
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    for o in &list(settings, "outlets")? {
        // A number 0 means that the counting is not what we think.
        let number = o.get("number")?.as_u64().filter(|n| *n > 0 && seen.insert(*n)).and_then(|n| u32::try_from(n).ok())?;
        let i = number as usize - 1;
        out.push(Outlet {
            number,
            name: text(o, "name"),
            on: *on.get(i)?,
            method: text(o, "outletMethod").map(|m| m.to_ascii_uppercase()),
            tripped: trips.get(i).and_then(Value::as_bool),
            watts: power.get(i).and_then(Value::as_f64),
            amps: current.get(i).and_then(Value::as_f64).map(|a| a / 10.0),
        });
    }
    out.sort_by_key(|o| o.number);
    (!out.is_empty()).then_some(out)
}

/// What stands in the settings of an outlet beside its name.
#[derive(Default)]
struct Extra {
    modes: Vec<String>,
    delay: Option<i64>,
}
fn extra_of(settings: &Value, outlet: u32) -> Extra {
    let o = settings.get("outlets").and_then(Value::as_array).into_iter().flatten().find(|o| number(o, "number") == Some(i64::from(outlet)));
    o.map(|o| Extra { modes: o["methodOptions"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(str::to_string)).collect(), delay: number(o, "powerOnDelay") }).unwrap_or_default()
}

impl Outlet {
    pub fn network(&self) -> bool {
        self.name.as_deref().is_some_and(feeds_the_network)
    }
    /// Why this outlet of the WattBox `v` cannot be restarted right now.
    pub fn why_not_restart(&self, v: &Value) -> Option<&'static str> {
        self.why_not(Switch::Restart, why_not_switch(v))
    }
    /// The rules of OvrC's own page. `down`: why nothing on this WattBox can be switched.
    fn why_not(&self, to: Switch, down: Option<&'static str>) -> Option<&'static str> {
        if down.is_some() {
            return down;
        }
        if self.name.is_none() {
            return Some(NO_NAME);
        }
        match (self.method.as_deref(), to) {
            (None, _) => Some("OvrC does not say how this outlet may be used."),
            (Some("DISABLED"), _) => Some("This outlet is disabled in the settings of the WattBox."),
            (Some("RESET_ONLY"), Switch::On | Switch::Off) => Some("This outlet is set to restart only."),
            (_, Switch::Restart) if self.tripped == Some(true) => Some("This outlet has tripped. Look at what is plugged into it first."),
            (_, Switch::Restart) if !self.on => Some("This outlet is off, so there is nothing to restart."),
            _ => None,
        }
    }
    fn told(&self, down: Option<&'static str>, extra: &Extra, on: &[On]) -> Value {
        let (switch, restart) = (self.why_not(Switch::On, down), self.why_not(Switch::Restart, down));
        json!({
            "outlet": self.number, "name": self.name, "on": self.on,
            "can_switch": switch.is_none(), "why_not": switch,
            "can_restart": restart.is_none(), "why_not_restart": restart,
            "tripped": self.tripped, "watts": self.watts, "amps": self.amps,
            "network": self.network() || on.iter().any(|o| carries(&o.kind)), "plugged": On::told(on),
            "mode": self.method, "modes": extra.modes, "delay": extra.delay,
        })
    }
}

impl Desk {
    /// Both answers, always of the same age.
    pub(crate) async fn read_outlets(&self, id: &Id, fresh: bool) -> AreaResult<(u64, Option<Vec<Outlet>>)> {
        let s = soft(self.got(&format!("outlets:{id}"), 30, fresh, Call::OutletStatus(id.clone()), Tries::Patient).await)?;
        let n = soft(self.got(&format!("outlet-names:{id}"), 30, fresh, Call::OutletNames(id.clone()), Tries::Patient).await)?;
        Ok(match (&s, &n) {
            (Some(s), Some(n)) => (s.at.min(n.at), outlets_in(&s.v, &n.v)),
            _ => (now(), None),
        })
    }

    pub async fn outlets(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let d = self.details(&id, false).await?;
        if kind(&d.v).0 != "WATTBOX" {
            return Err(AreaError::bad_request("Only a WattBox has outlets."));
        }
        let (at, list) = self.read_outlets(&id, false).await?;
        let Some(list) = list else { return Ok(json!({ "at": at, "known": false, "outlets": [], "says": NEW_SHAPE })) };
        let down = why_not_switch(&d.v);
        let settings = self.got(&format!("outlet-names:{id}"), 30, false, Call::OutletNames(id.clone()), Tries::Patient).await?;
        let map = self.wiring(&text(&d.v, "locationId").unwrap_or_default(), false).await;
        let rows: Vec<Value> = list.iter().map(|o| o.told(down, &extra_of(&settings.v, o.number), &map.on_outlet(id.as_str(), o.number))).collect();
        Ok(json!({ "at": at, "known": true, "can_go_back": self.has_kept("outlets", &id), "outlets": rows, "says": format!("{} outlets", rows.len()) }))
    }

    /// Is this device the way to its house? Then nobody may be left to switch it on again.
    async fn is_the_way(&self, v: &Value, id: &Id) -> AreaResult<Option<&'static str>> {
        match kind(v).0.as_str() {
            "ROUTER_HUB" => return Ok(Some("the router of this house")),
            "SWITCH" => return Ok(Some("a network switch")),
            _ => {}
        }
        if let Some(l) = text(v, "locationId").and_then(|l| Id::new(&l).ok()) {
            let list = soft(self.device_rows(&l, false).await)?;
            let parent = list.as_ref().and_then(|g| rows(&g.v, &["items"]).ok()).is_some_and(|r| r.iter().any(|d| text(d, "deviceId").as_deref() != Some(id.as_str()) && text(d, "parentHubDeviceId").as_deref() == Some(id.as_str())));
            if parent || self.header(&l, false).await?.hub_device.as_deref() == Some(id.as_str()) {
                return Ok(Some("the hub of this house"));
            }
        }
        Ok(None)
    }

    /// `said`: the question a person said yes to. Without it, or when the question is another one by now, it asks.
    pub async fn restart(&self, id: Id, said: Option<String>) -> AreaResult {
        let d = self.details(&id, true).await?;
        let v = &d.v;
        if let Some(why) = why_not_restart(v) {
            return Err(AreaError::conflict(why));
        }
        {
            let mut all = self.engine.restarted.lock().unwrap();
            all.retain(|_, r| r.0.elapsed() < REST);
            if all.contains_key(id.as_str()) {
                return Err(AreaError::conflict("It was restarted a moment ago. Wait until it was gone and is back, five minutes at most."));
            }
        }
        let place = self.place_of(v).await?;
        let n = name(v);
        let (what, then) = match kind(v).0.as_str() {
            "CONTROL4" => ("controller", "Lights by app, remotes and schedules stand still for some minutes."),
            "SWITCH" => ("switch", "It is off for some minutes, and everything that is plugged into it too."),
            "ROUTER_HUB" => ("router", "The house has no internet for some minutes."),
            "WATTBOX" => ("WattBox", "What it does with its outlets meanwhile is not known: what is plugged into it may lose power."),
            "WAP" => ("access point", "Its Wi-Fi is gone for some minutes."),
            "NVR" => ("recorder", "It records nothing for some minutes."),
            _ => ("device", "It is off for some minutes."),
        };
        let says = format!("Restart the {what} \"{n}\" at {place}? {then}");
        let mut warnings = Vec::new();
        if let Some(w) = self.is_the_way(v, &id).await? {
            warnings.push(format!("It is {w}. If it does not come back, nobody can reach the house from here."));
        }
        if !self.ctx.is_practice() && said.as_ref() != Some(&says) {
            return Err(self.question(Todo::Restart(id), &n, &says, warnings, false, said.is_some()));
        }
        let _busy = self.begin(id.as_str())?;
        self.ctx.before_change("OvrC v1/devices/reset", &format!("deviceId={id}"))?;
        // Written down before it goes out: also after a missing answer there is no quick second one.
        self.engine.restarted.lock().unwrap().insert(id.to_string(), (Instant::now(), false));
        if let Err(t) = self.ask(Call::Restart(id.clone()), Tries::Once).await {
            if t.clear() {
                self.engine.restarted.lock().unwrap().remove(id.as_str());
            }
            return Err(unclear(t));
        }
        self.stale(&[&format!("detail:{id}"), &format!("devices:{}", place.id)]);
        Ok(json!({ "sent": true, "device": id.as_str(), "name": n, "was": Line::of(v).key() }))
    }

    /// `person`: the op that no AI can run.
    pub async fn ask_outlet(&self, a: &Args, person: bool) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let number = u32::try_from(a.i64("outlet")?).map_err(|_| AreaError::bad_request("\"outlet\" is the number of the outlet, from 1."))?;
        let to = match a.str("do")? {
            "on" => Switch::On,
            "off" => Switch::Off,
            "restart" => Switch::Restart,
            _ => return Err(AreaError::bad_request("\"do\" is on, off or restart.")),
        };
        self.outlet_set(id, number, to, person, None).await
    }

    /// `said`: as for [`Desk::restart`].
    pub async fn outlet_set(&self, id: Id, number: u32, to: Switch, person: bool, said: Option<String>) -> AreaResult {
        let d = self.details(&id, true).await?;
        if kind(&d.v).0 != "WATTBOX" {
            return Err(AreaError::bad_request("Only a WattBox has outlets."));
        }
        let (_, list) = self.read_outlets(&id, true).await?;
        let list = list.ok_or_else(|| AreaError::unsupported(NEW_SHAPE))?;
        let o = list.iter().find(|o| o.number == number).ok_or_else(|| AreaError::not_found("This WattBox has no such outlet."))?;
        if let Some(why) = o.why_not(to, why_not_switch(&d.v)) {
            return Err(AreaError::conflict(why));
        }
        let n = o.name.clone().ok_or_else(|| AreaError::conflict(NO_NAME))?;
        if (to == Switch::On && o.on) || (to == Switch::Off && !o.on) {
            return Ok(json!({ "sent": false, "done": true, "outlet": number, "name": n, "on": o.on }));
        }
        let place = self.place_of(&d.v).await?;
        // Off and restart of what feeds the network: there may be nobody left to switch it on again.
        let plugged = self.wiring(&place.id, true).await.on_outlet(id.as_str(), number);
        let network = to != Switch::On && (o.network() || plugged.iter().any(|p| carries(&p.kind)));
        if network && !person {
            return Err(for_a_person(format!("Outlet {number}, \"{n}\", looks like the way to this house.")));
        }
        let what = format!("outlet {number}, \"{n}\", at {place}?");
        let says = match to {
            Switch::On => format!("Switch on {what}"),
            Switch::Off if network => format!("Switch off {what} It looks like the way to this house. After that nobody can switch it on again from here. Type its name to go on."),
            Switch::Off => format!("Switch off {what}"),
            Switch::Restart if network => format!("Restart {what} It looks like the way to this house. If it does not come back, nobody can reach the house from here. Type its name to go on."),
            Switch::Restart => format!("Restart {what} It loses power for a moment and comes on again."),
        };
        if !self.ctx.is_practice() && said.as_ref() != Some(&says) {
            return Err(self.question(Todo::Outlet { device: id, outlet: number, to, person }, &n, &says, Vec::new(), network, said.is_some()));
        }
        let _busy = self.begin(id.as_str())?;
        let call = Call::Outlet { device: id.clone(), outlet: number, to };
        self.ctx.before_change(&format!("OvrC {}", call.line().target), &format!("deviceId={id} outlet={number}"))?;
        let sent = self.ask(call, Tries::Once).await;
        self.stale(&[&format!("outlets:{id}"), &format!("outlet-names:{id}")]);
        sent.map_err(|t| match t.code {
            2004 => AreaError::conflict("This outlet is set so that it cannot be switched off (disabled, or restart only)."),
            _ => unclear(t),
        })?;
        // Done is only what was read back. A restart: seen off, and on again.
        let (started, mut on, mut was_off) = (Instant::now(), None, false);
        let done = loop {
            sleep(Duration::from_secs(2)).await;
            // It was sent: whatever goes wrong with the reading now, the answer has to say that.
            on = match self.read_outlets(&id, true).await {
                Ok((_, l)) => l.and_then(|l| l.iter().find(|o| o.number == number).map(|o| o.on)),
                Err(_) => break false,
            }
            .or(on);
            was_off |= on == Some(false);
            let there = match to {
                Switch::On => on == Some(true),
                Switch::Off => on == Some(false),
                Switch::Restart => was_off && on == Some(true),
            };
            if there || started.elapsed() >= BACK {
                break there;
            }
        };
        Ok(json!({ "sent": true, "done": done, "outlet": number, "name": n, "on": on }))
    }
}

const NO_NAME: &str = "This outlet has no name, so nobody can tell what hangs on it. Name it first.";

fn why_not_switch(v: &Value) -> Option<&'static str> {
    match Line::of(v) {
        Line::Online | Line::CloudOnly => None,
        Line::Unknown => Some("OvrC does not know whether this WattBox answers. Press Refresh."),
        _ => Some("This WattBox has no line to OvrC right now, so nothing on it can be switched from here."),
    }
}
