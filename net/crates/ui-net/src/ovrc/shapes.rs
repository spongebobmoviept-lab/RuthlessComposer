//! What the OvrC engine answers, as the screen needs it. The shapes are those of section 7.2 of
//! OVRC.md. What OvrC does not know is null there, and stays empty here: never "no", never 0.
use area::{AreaError, AreaResult, Value};
use egui::Color32;
use kit::{Icon, colors};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::time::{Duration, Instant};

/// Read an answer. A field that is null is a field that is missing.
pub fn read<T: DeserializeOwned>(mut v: Value) -> Result<T, AreaError> {
    fn clean(v: &mut Value) {
        match v {
            Value::Object(o) => { o.retain(|_, v| !v.is_null()); o.values_mut().for_each(clean) }
            Value::Array(a) => a.iter_mut().for_each(clean),
            _ => {}
        }
    }
    #[cfg(feature = "ovrc-stand-in")]
    super::fit::tell::<T>(&v);
    clean(&mut v);
    serde_json::from_value(v).map_err(|_| AreaError::new(502, "strange_answer", "OvrC answered in a way this program does not know. It may have changed."))
}

/// One answer that stays on screen: read again when it is old, kept when the next reading fails.
pub struct Kept<T> { pub now: Option<T>, pub error: Option<AreaError>, asked: Option<Instant>, busy: bool, again: bool }
impl<T> Default for Kept<T> { fn default() -> Self { Kept { now: None, error: None, asked: None, busy: false, again: false } } }
impl<T: DeserializeOwned> Kept<T> {
    /// It should be asked for now. `Some(true)`: somebody wants it fresh. What this account may not
    /// see is not asked for again by itself.
    pub fn due(&mut self, age: Duration) -> Option<bool> {
        let barred = self.error.as_ref().is_some_and(|e| e.status == 403);
        if self.busy || !self.again && self.asked.is_some_and(|t| barred || t.elapsed() < age) { return None }
        (self.busy, self.asked) = (true, Some(Instant::now()));
        Some(std::mem::take(&mut self.again))
    }
    pub fn again(&mut self) { self.again = true }
    /// Nobody waits for the answer any more: ask again at the next chance.
    pub fn anew(&mut self) { (self.busy, self.again) = (false, true) }
    /// The answer that came is from before: leave everything as it is.
    pub fn drop(&mut self) { self.busy = false }
    pub fn busy(&self) -> bool { self.busy }
    /// What stands here was read after the last time somebody wanted it fresh.
    pub fn fresh(&self) -> bool { !self.busy && !self.again && self.asked.is_some() }
    pub fn take(&mut self, r: AreaResult) {
        self.busy = false;
        match r.and_then(read) { Ok(v) => (self.now, self.error) = (Some(v), None), Err(e) => self.error = Some(e) }
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Status {
    pub signed_in: bool,
    /// The program signs in again by itself right now.
    pub signing: bool,
    /// OvrC lets only a web browser sign in: the one case in which OvrC's own page is the way.
    pub browser_only: bool,
    /// Restarts and outlets that wait for a person's yes, also those an AI asked for.
    pub questions: Vec<Value>,
    /// The email, also when it is only kept.
    pub user: String,
    pub since: i64,
    /// What is wanted from the person: `code`, `terms`, `other`, `password`, `again`, or nothing.
    pub step: String,
    pub why: String,
    pub kept_in: String,
    /// Where this computer keeps a sign-in: "keyring", or "file" when its password store keeps nothing.
    #[serde(default)]
    pub store_is: String,
    /// This computer has a password store.
    pub store: bool,
    pub unfinished: Option<Unfinished>,
}
/// "Register again" ended between its two calls.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Unfinished { pub device: String }

/// Something that is so, is not so, or is not known.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct State { pub is: String, pub says: String, pub from: String, pub at: i64 }
impl State {
    pub fn yes(&self) -> bool { self.is == "yes" }
    pub fn no(&self) -> bool { self.is == "no" }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Location { pub id: String, pub name: String, pub address: String, pub offline: i64 }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Customer { pub id: String, pub name: String, /** Another dealer's, who lets you in: nothing about him is changed here. */ pub shared: bool, pub locations: Vec<Location>, pub offline: i64 }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Customers { pub at: i64, pub customers: Vec<Customer> }

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Row { pub id: String, pub name: String, pub kind: String, pub kind_name: String, pub brand: String, pub model: String, pub room: String, pub address: String, pub mac: String, pub firmware: String, pub update: bool, pub state: String, pub state_says: String, pub last_seen: i64, /** Only seen by the hub: not one of OvrC's own. Set here. */ #[serde(skip)] pub seen: bool }
impl Row {
    pub fn label(&self) -> &str { [&self.name, &self.model, &self.address, &self.mac].into_iter().find(|s| !s.is_empty()).map_or("No name", |s| s) }
    pub fn is(&self, kind: &str) -> bool { self.kind.eq_ignore_ascii_case(kind) }
    pub fn icon(&self) -> Icon {
        match self.kind.to_ascii_uppercase().as_str() { "WAP" => Icon::Wifi, "WATTBOX" => Icon::Outlet, "SWITCH" => Icon::Network, "CONTROL4" => Icon::Controller, "ROUTER_HUB" => Icon::Hub, "CAMERA" => Icon::Camera, "NVR" => Icon::Film, "DOORBELL" => Icon::Doorstation, "AMPLIFIER" | "TRIADAMP" => Icon::Amplifier, "MATRIX" => Icon::Receiver, _ => Icon::Device }
    }
    /// The words and the colours of the section Devices. Nothing beside one that answers.
    pub fn mark(&self) -> Option<(&'static str, Color32)> {
        let c = colors();
        match self.state.as_str() { "online" => None, "offline" => Some(("No answer", c.warn)), "limited" => Some(("Limited", c.info)), _ => Some(("Not checked", c.grey)) }
    }
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Devices { pub at: i64, pub hub: State, pub devices: Vec<Row>, pub found: Vec<Row> }

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Controller { pub id: String, pub name: String, pub model: String, pub address: String, pub version: String, pub role: String, pub online: State, pub director: State, pub project: State, pub registered: State, /** What the controller itself says about that. */ pub believes: State, /** The two do not say the same. */ pub disagree: String, pub this_one: bool, pub registration: Registration }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Registration { pub account_name: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Controllers { pub controllers: Vec<Controller> }
impl Controller {
    pub fn label(&self) -> &str { [&self.name, &self.model].into_iter().find(|s| !s.is_empty()).map_or("Controller", |s| s) }
    /// "EA-1, 192.0.2.10, OS 3.4.3".
    pub fn facts(&self) -> String {
        let os = if self.version.is_empty() { String::new() } else { format!("OS {}", self.version) };
        [&self.model, &self.address, &os].into_iter().filter(|s| !s.is_empty() && *s != self.label()).cloned().collect::<Vec<_>>().join(", ")
    }
    /// What is known about it: the name of the state, its word, its colour, the state.
    pub fn states(&self) -> [(&'static str, &'static str, Color32, &State); 4] {
        let c = colors();
        let one = |name, s, yes, no, good, bad| { let (word, ink) = if State::yes(s) { (yes, good) } else if State::no(s) { (no, bad) } else { ("Not known", c.grey) }; (name, word, ink, s) };
        [one("Online", &self.online, "Yes", "No", c.ok, c.warn), one("Director", &self.director, "Running", "Not running", c.ok, c.warn), one("Project", &self.project, "Yes", "No", c.ok, c.grey), one("Registered", &self.registered, "Yes", "No", c.ok, c.info)]
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Can { pub restart: bool }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct WhyNot { pub restart: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Hub { pub name: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct One { pub device: Row, pub serial: String, pub first_seen: i64, pub hub: Hub, pub can: Can, pub why_not: WhyNot, pub location: String, pub note: String, /** OvrC tells when it goes down. */ pub bell: Option<bool>, pub room_id: String, /** The rooms of its house. */ pub rooms: Vec<Thing>, /** Its own web pages. */ pub web: Vec<Web>, /** It hangs behind a controller of its own and has another restart. */ pub unit: bool }
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Thing { pub id: String, pub name: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Web { pub port: u32, pub protocol: String }

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Notes { pub items: Vec<Note> }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Note { pub device: String, pub device_name: String, pub down_at: i64, /** Nothing: it is still down. */ pub up_at: Option<i64>, pub times: i64, pub message: String }

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Outlets { pub known: bool, pub outlets: Vec<Outlet>, pub says: String, /** The settings from before the last change are kept. */ pub can_go_back: bool }
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Outlet {
    /// The number, from 1.
    pub outlet: Value,
    pub name: String,
    pub on: Option<bool>,
    /// On and off.
    pub can_switch: bool,
    pub why_not: String,
    pub can_restart: bool,
    pub why_not_restart: String,
    pub tripped: Option<bool>,
    pub watts: Option<f64>,
    /// It looks like the way to the house: only a person switches it, and types its name.
    pub network: bool,
    /// What hangs on it, as OvrC knows it.
    pub plugged: Vec<Thing>,
    pub mode: String,
    pub modes: Vec<String>,
    /// Seconds before it comes on.
    pub delay: Option<i64>,
}
impl Outlet {
    pub fn number(&self) -> String { self.outlet.as_str().map_or(self.outlet.to_string(), str::to_string) }
    pub fn label(&self) -> String { if self.name.is_empty() { format!("Outlet {}", self.number()) } else { self.name.clone() } }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct House { pub project: bool, /** The controller the program is connected to. */ pub controller: Option<Here>, pub found: Option<Found>, pub several: Vec<Found>, pub looked: usize, pub of: usize }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Here { pub mac: String, pub name: String }
/// Ids only: the names are in the list of customers.
#[derive(Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Found { pub customer: String, pub location: String, pub device: String }

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Check { pub can: bool, pub why_not: String, /** `dealer_code`, `account`, or nothing. */ pub needs: String, pub warnings: Vec<String>, pub controller: Controller, /** "Register again" may be offered. */ pub again: bool, pub yes: String }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Accounts { pub dealer_code: bool, pub accounts: Vec<Account> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Account { pub id: String, pub name: String, /** It has a controller already. */ pub taken: bool, /** OvrC names this one for the house. */ pub of_house: bool }
/// What "Register again" would do, and whether it may.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct AgainCheck { pub can: bool, pub why_not: String, pub warnings: Vec<String>, pub controller: Controller, pub backup: Option<Backup>, /** The name that has to be typed. */ #[serde(rename = "type")] pub name: String, pub yes: String }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Backup { pub name: String, pub made: Value }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Registering { pub registered: State, pub done: bool, pub says: String, /** When it was sent. 0: it never was. */ pub sent_at: i64 }

/// Is this the name that has to be typed? Capitals and spaces at the ends do not matter.
pub fn same_name(typed: &str, name: &str) -> bool { !name.trim().is_empty() && typed.trim().to_lowercase() == name.trim().to_lowercase() }

/// An error in plain words with the next step: a title, and what to say below it.
pub fn trouble(e: &AreaError) -> (&'static str, String) {
    let and = |more: &str| format!("{} {more}", e.message.trim());
    match (e.code.as_str(), e.status) {
        ("area_missing", _) => ("OvrC is not in this build of the program", "The part that talks to OvrC is missing here, so nothing was asked. It comes with an update of the program.".into()),
        ("refused_here", _) => ("OvrC did not answer this one", e.message.clone()),
        (_, 403) => ("Your OvrC account may not do this", and("Whoever looks after your company's OvrC account can give you the right to.")),
        ("no_answer" | "timeout" | "offline", _) | (_, 429 | 502..=504) if e.code != "strange_answer" => ("OvrC does not answer", and("Nothing was changed. Try again in a minute.")),
        _ => ("This could not be read from OvrC", e.message.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use area::json;
    #[test]
    fn what_is_not_known_is_empty() {
        let d: Devices = read(json!({ "at": 5, "hub": null, "devices": [{ "id": "a", "name": "Lamp", "model": null, "last_seen": null, "update": null, "state": null }], "found": null })).unwrap();
        assert_eq!((d.devices[0].label(), d.devices[0].last_seen, d.found.len()), ("Lamp", 0, 0));
        assert_eq!(d.devices[0].mark().unwrap().0, "Not checked");
        assert!(!d.hub.yes() && !d.hub.no());
        let c: Controller = read(json!({ "name": "EA-1", "project": { "is": "unknown" } })).unwrap();
        assert!(c.states().iter().all(|s| s.1 == "Not known"));
        assert_eq!(read::<Devices>(json!({ "devices": "none" })).err().unwrap().code, "strange_answer");
    }
    #[test]
    fn old_answers_stay_when_the_next_reading_fails() {
        let mut k: Kept<Notes> = Kept::default();
        assert_eq!((k.due(Duration::from_secs(60)), k.due(Duration::from_secs(60))), (Some(false), None));
        k.take(Ok(json!({ "items": [{}] })));
        assert_eq!(k.due(Duration::from_secs(60)), None, "it is not old yet");
        k.again();
        assert_eq!(k.due(Duration::from_secs(60)), Some(true));
        k.take(Err(AreaError::new(403, "forbidden", "No.")));
        assert!(k.now.is_some() && k.error.is_some());
        assert_eq!(k.due(Duration::ZERO), None, "what one may not see is not asked for again and again");
    }
    #[test]
    fn errors_say_what_to_do() {
        let say = |status, code: &str| trouble(&AreaError::new(status, code, "It said no.")).0;
        assert_eq!(say(404, "area_missing"), "OvrC is not in this build of the program");
        assert_eq!(say(403, "forbidden"), "Your OvrC account may not do this");
        assert_eq!(say(504, "no_answer"), "OvrC does not answer");
        assert_eq!(say(502, "strange_answer"), "This could not be read from OvrC");
    }
}
