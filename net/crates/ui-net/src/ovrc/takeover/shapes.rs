//! What the engine answers about a takeover (`c4-area-ovrc/src/takeover`), as the windows need it. What OvrC does not
//! say is null there and `None` or empty here: never "no", never 0.
use area::Value;
use serde::Deserialize;

macro_rules! shapes { ($($(#[$m:meta])* $name:ident { $($(#[$f:meta])* $field:ident: $t:ty),* $(,)? })*) => { $($(#[$m])* #[derive(Clone, Default, Deserialize)] #[serde(default)] pub struct $name { $($(#[$f])* pub $field: $t),* })* } }
shapes! {
    /// A location, with the name of its customer.
    Spot { id: String, name: String, customer: String }
    Named { id: String, name: String }
    /// The house that was taken over, as it stands on his list.
    House { id: String, name: String, customer: Named, /** That customer was only made for the takeover. */ temporary: bool }
    Arrived { id: String, name: String, customer: Named }
    /// One takeover that this computer remembers.
    JobRow { job: String, temporary: bool, place: Option<Spot>, searched_at: i64, finished_at: i64, proven: bool, waits: bool }
    AllJobs { jobs: Vec<JobRow> }
    /// How far one is. `step`: place, device, plug_in, update, scanning, running, ready, searching, unclear, nothing, found, finishing, finished, over.
    State { job: String, temporary: bool, step: String, says: String, place: Option<Spot>, device: String, /** The location that was asked for. */ chosen: String, /** Where OvrC sees the Pro device. */ online_at: OnlineAt, /** What the search itself put into the temporary location. */ moved: Vec<Named>, /** New on his list since the house was asked for, under another name. */ arrived: Vec<Arrived>, searched_at: i64, slow: bool, found: Vec<Found>, house: Option<House>, tidy: Tidied }
    /// The address on the internet, and the one in the house.
    OnlineAt { public: String, lan: String }
    Tidied { device: bool, scan: bool, /** Is there a Pro device in the house that could look. */ can_scan: Option<bool>, location: bool, customer: bool }
    /// A location of another dealer that the search found.
    Found { id: String, name: String, found: i64, of: i64, can: bool, why_not: String, devices: Vec<Seen> }
    Seen { model: String, mac: String }
    Ready { company: bool, /** Its name as OvrC writes it. Empty: OvrC does not say. */ company_name: String, certified: Option<bool>, certified_says: String }
    Advice { road: String, why: String }
    Inventory { devices: Vec<Own> }
    Own { id: String, name: String, model: String, mac: String, /** Nothing: OvrC's list does not say what it is. */ pro: Option<bool> }
    /// What OvrC knows of a MAC address.
    Hub { mac: String, name: String, model: String, pro: Option<bool>, /** `Some(false)`: OvrC does not let it go. */ can_move: Option<bool>, why_not: String, whose: String, #[serde(rename = "where")] at: At, ways: Vec<String>, attempt: String, timeout: i64, says: String }
    At { customer: String, location: String }
    Button { ready: Option<bool>, says: String }
    Waiting { waiting: Vec<Chose>, more: bool }
    /// A customer who chose him as his dealer.
    Chose { who: String, name: String, first: String, last: String, location: String, phone: String, email: String }
    Needs { needs: Vec<Need>, /** `Some(false)`: his account hangs on another location. */ tied_ok: Option<bool>, tied_says: String, says: String }
    /// `op`: what helps, or nothing.
    Need { #[serde(rename = "type")] kind: String, says: String, op: String, title: String, ovrc_says: String }
    AllNeeds { needs: Vec<Wants>, says: String }
    Wants { account: String, name: String, location: Named, need: Need }
    Handing { status: String, can: Vec<String>, says: String, /** The customer's own address. */ customer_email: String }
    Others { devices: Vec<Other>, says: String }
    Other { model: String, mac: String, at: String }
    /// The answer to a yes. `done`: what the read afterwards proved. `None`: not known.
    Told { sent: bool, done: Option<bool>, says: String, note: String, ovrc_says: String, job: String, customer: Named, location: Named, house: Option<House>, devices: Option<i64>, expected: Option<i64>, state: Value }
}
impl Need {
    /// It belongs to another dealer.
    pub fn takeover(&self) -> bool { self.op == "takeover_advice" }
    /// OvrC does it by itself after a yes.
    pub fn fixable(&self) -> bool { self.op == "account_resolve" }
}

/// "Lake House, Main House".
pub fn title(customer: &str, name: &str) -> String { if name.is_empty() || name == customer { customer.into() } else if customer.is_empty() { name.into() } else { format!("{customer}, {name}") } }
