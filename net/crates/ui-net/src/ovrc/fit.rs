//! Does an answer of the engine have every field a window reads? A field that is not there would only stay empty on screen, and
//! nobody would see why. For testing only: in the tests, and in a run with the stand-in for OvrC (feature `ovrc-stand-in`).
use area::Value;
use serde::de::value::Error as Bad;
use serde::de::{DeserializeOwned, DeserializeSeed, Deserializer, IntoDeserializer, MapAccess, SeqAccess, Visitor};
use serde::forward_to_deserialize_any;
use std::cell::RefCell;

/// Not there on purpose: a reason only stands beside a no, what the account says comes with the op `controller` alone, only a command has something to say, and only a Lutron bridge a code.
const KNOWN: &[&str] = &["WhyNot.restart", "Controller.registration", "Went.output", "Went.code"];

/// What `T` reads and `v` does not have, as `Struct.field`, and what has another kind than `T` wants. A null is there: OvrC did not say it.
pub fn missing<T: DeserializeOwned>(v: &Value) -> Vec<String> {
    let gone = RefCell::new(vec![]);
    if let Err(e) = T::deserialize(Look { v, gone: &gone }) { gone.borrow_mut().push(format!("{}: {e}", std::any::type_name::<T>())) }
    let mut all = gone.into_inner();
    all.retain(|m| !KNOWN.contains(&m.as_str()));
    all.sort();
    all.dedup();
    all
}

#[derive(Clone, Copy)]
struct Look<'a> { v: &'a Value, gone: &'a RefCell<Vec<String>> }
struct Fields<'a> { at: &'static str, left: Vec<&'static str>, now: Option<&'a Value>, all: &'a serde_json::Map<String, Value>, gone: &'a RefCell<Vec<String>> }
impl<'de> MapAccess<'de> for Fields<'_> {
    type Error = Bad;
    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, k: K) -> Result<Option<K::Value>, Bad> {
        while let Some(f) = self.left.pop() {
            match self.all.get(f) {
                None => self.gone.borrow_mut().push(format!("{}.{f}", self.at)),
                Some(Value::Null) => {}
                Some(v) => { self.now = Some(v); return k.deserialize(f.into_deserializer()).map(Some) }
            }
        }
        Ok(None)
    }
    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, s: V) -> Result<V::Value, Bad> { s.deserialize(Look { v: self.now.unwrap_or(&Value::Null), gone: self.gone }) }
}
struct Rows<'a> { all: std::slice::Iter<'a, Value>, gone: &'a RefCell<Vec<String>> }
impl<'de> SeqAccess<'de> for Rows<'_> {
    type Error = Bad;
    fn next_element_seed<S: DeserializeSeed<'de>>(&mut self, s: S) -> Result<Option<S::Value>, Bad> { self.all.next().map(|v| s.deserialize(Look { v, gone: self.gone })).transpose() }
}
impl<'de> Deserializer<'de> for Look<'_> {
    type Error = Bad;
    fn deserialize_any<V: Visitor<'de>>(self, o: V) -> Result<V::Value, Bad> {
        match self.v {
            Value::Array(a) => o.visit_seq(Rows { all: a.iter(), gone: self.gone }),
            Value::Object(m) => o.visit_map(serde::de::value::MapDeserializer::new(m.iter().map(|(k, v)| (k.clone(), Look { v, gone: self.gone })))),
            v => v.clone().deserialize_any(o).map_err(|e| serde::de::Error::custom(e)),
        }
    }
    fn deserialize_option<V: Visitor<'de>>(self, o: V) -> Result<V::Value, Bad> { if self.v.is_null() { o.visit_none() } else { o.visit_some(self) } }
    fn deserialize_struct<V: Visitor<'de>>(self, at: &'static str, fields: &'static [&'static str], o: V) -> Result<V::Value, Bad> {
        match self.v { Value::Object(all) => o.visit_map(Fields { at, left: fields.to_vec(), now: None, all, gone: self.gone }), _ => self.deserialize_any(o) }
    }
    forward_to_deserialize_any! { bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf unit unit_struct newtype_struct seq tuple tuple_struct map enum identifier ignored_any }
}
impl<'de> IntoDeserializer<'de, Bad> for Look<'_> { type Deserializer = Self; fn into_deserializer(self) -> Self { self } }

/// In a run with the stand-in: say it once, where the test finds it.
#[cfg(feature = "ovrc-stand-in")]
pub fn tell<T: DeserializeOwned>(v: &Value) {
    static SAID: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
    for m in missing::<T>(v) {
        let mut said = SAID.lock().unwrap();
        if !said.contains(&m) { eprintln!("does not fit: {m}"); said.push(m) }
    }
}

/// Every op the windows call, answered by the real engine with its stand-in, and read by what the windows read it with.
#[cfg(test)]
mod tests {
    use super::missing;
    use crate::ovrc::{cameras as cam, care, control as k, gear, network as n, newjob, newjob_ask::Went, newjob_form, updates as u, shapes as s, takeover::shapes as t};
    use area::{AreaResult, Ctx, Value, json};
    use c4_area_ovrc::testing as made_up;
    use made_up::{ACCOUNT, EA1, EA1_NAME, HOUSE, LAKE, MAIN, NEW_CUSTOMER, NEW_LOCATION, OTHER, SWITCH, WATTBOX};

    struct Run { ctx: Ctx, rt: tokio::runtime::Runtime, stand: std::sync::Arc<made_up::Stand>, bad: Vec<String>, _dir: tempfile::TempDir }
    impl Run {
        fn new() -> Run {
            let dir = tempfile::tempdir().unwrap();
            let mut c = c4_ctx::CtxConfig::default();
            c.data_dir = dir.path().into();
            let ctx = Ctx::new(c);
            let stand = made_up::install(&ctx, made_up::Start { signed_in: true, dealer_code: true });
            made_up::connected(&ctx, Some((EA1_NAME, "Lake House", 40)));
            made_up::backup(&ctx, 5);
            Run { ctx, rt: tokio::runtime::Runtime::new().unwrap(), stand, bad: vec![], _dir: dir }
        }
        fn ask(&self, op: &str, a: Value) -> AreaResult { self.rt.block_on(c4_area_ovrc::dispatch(op, a, &self.ctx)) }
        /// A read, and what of it a window would miss.
        fn read<T: serde::de::DeserializeOwned>(&mut self, op: &str, a: Value) -> Value {
            let v = self.ask(op, a).unwrap_or_else(|e| panic!("{op}: {} {}", e.code, e.message));
            self.bad.extend(missing::<T>(&v).into_iter().map(|m| format!("{op}: {m}")));
            v
        }
        /// A change, from its question to what came of it.
        fn change<T: serde::de::DeserializeOwned>(&mut self, op: &str, a: Value) -> Value {
            let q = match self.ask(op, a) { Err(e) if e.code == "needs_yes" => e.detail.unwrap(), Err(e) => panic!("{op}: {} {} {:?}", e.code, e.message, e.detail), Ok(v) => panic!("{op} asked nothing: {v}") };
            for k in ["ask", "op", "says", "warnings", "type"] { if q.get(k).is_none() { self.bad.push(format!("the question of {op}: {k}")) } }
            let mut yes = json!({ "ask": q["ask"], "yes": true });
            if q["type"].is_string() { yes["typed"] = q["type"].clone() }
            let v = self.ask("answer", yes).unwrap_or_else(|e| panic!("the yes to {op}: {} {}", e.code, e.message));
            self.bad.extend(missing::<T>(&v).into_iter().map(|m| format!("{op}, answered: {m}")));
            // What stands on the page after every change is read out of it.
            if s::read::<Went>(v.clone()).is_err() { self.bad.push(format!("{op}, answered: it cannot be shown")) }
            v
        }
        fn end(self) { assert!(self.bad.is_empty(), "the windows read what the engine does not say:\n{}", self.bad.join("\n")) }
    }
    /// What every change says.
    #[derive(serde::Deserialize)]
    #[serde(default)]
    #[derive(Default)]
    struct Change { #[allow(dead_code)] sent: bool, #[allow(dead_code)] done: Option<bool>, #[allow(dead_code)] says: String, #[allow(dead_code)] note: String }
    fn place(name: &str) -> Value { json!({ "name": name, "address1": "4 Example Street", "city": "Example", "postal": "00000", "country": "United States", "country_code": "US", "timezone": "America/Chicago", "lat": 1.5, "lng": 2.5 }) }

    #[test]
    fn the_tab() {
        let mut r = Run::new();
        r.read::<s::Status>("status", json!({}));
        r.read::<s::Customers>("customers", json!({}));
        r.read::<s::House>("this_house", json!({ "look": true }));
        r.read::<s::Devices>("devices", json!({ "location": MAIN }));
        r.read::<s::One>("device", json!({ "id": WATTBOX }));
        r.read::<s::Outlets>("outlets", json!({ "device": WATTBOX }));
        r.read::<s::Notes>("notifications", json!({ "location": MAIN }));
        r.read::<gear::Ports>("ports", json!({ "device": SWITCH }));
        r.read::<gear::Happened>("activities", json!({ "device": SWITCH }));
        r.read::<gear::Overview>("overview", json!({ "location": MAIN }));
        r.read::<gear::Clients>("clients", json!({ "location": MAIN }));
        r.read::<gear::Links>("links", json!({ "location": MAIN }));
        r.read::<gear::Totals>("totals", json!({}));
        r.read::<s::Controllers>("controllers", json!({ "location": MAIN }));
        r.read::<s::Controller>("controller", json!({ "device": EA1, "location": MAIN }));
        r.read::<s::Accounts>("accounts", json!({ "location": MAIN }));
        r.read::<s::Check>("register_check", json!({ "device": EA1, "location": MAIN, "account": ACCOUNT }));
        r.read::<s::AgainCheck>("register_again_check", json!({ "device": EA1, "location": MAIN, "account": ACCOUNT }));
        r.read::<s::Registering>("register_state", json!({ "device": EA1, "location": MAIN }));
        r.end();
    }
    #[test]
    fn updates_and_the_network() {
        let mut r = Run::new();
        for d in [EA1, SWITCH] { r.stand.device(d, |v| v["isFirmwareUpdateAvailable"] = json!(true)) }
        r.stand.change(|w| w.controller["registered"] = json!(true));
        r.read::<u::List>("updates", json!({ "location": MAIN }));
        r.read::<u::Firmware>("update", json!({ "device": SWITCH }));
        r.stand.device(EA1, |v| v["osUpdateFlow"] = json!("v2"));
        r.read::<n::Fixed>("reservations", json!({ "location": MAIN }));
        r.read::<n::Rules>("router", json!({ "device": made_up::ROUTER }));
        r.read::<n::Hub>("hub_care", json!({ "location": MAIN }));
        r.read::<n::Own>("device_net", json!({ "device": SWITCH }));
        r.change::<Change>("reserve", json!({ "location": MAIN, "mac": "000FFF000008" }));
        r.change::<Change>("firewall_change", json!({ "device": made_up::ROUTER, "what": "blockWAN", "on": false }));
        r.change::<Change>("os_update", json!({ "device": EA1 }));
        assert!(r.read::<u::Os>("os_state", json!({ "device": EA1, "again": true }))["run"].is_object());
        r.end();
    }
    #[test]
    fn control_and_rooms() {
        let mut r = Run::new();
        r.stand.os_four();
        r.stand.change(|w| w.rooms = json!([{ "id": "room-1", "name": "Rack", "isDefault": true }]));
        made_up::connected(&r.ctx, Some((EA1_NAME, "Lake House", 9)));
        made_up::project_rooms(&r.ctx, &["Kitchen"]);
        r.read::<k::Config>("control", json!({ "device": EA1 }));
        r.read::<k::Routines>("routines", json!({ "device": EA1 }));
        r.read::<k::Inside>("routine", json!({ "device": EA1, "routine": "4" }));
        r.read::<k::Programs>("programs", json!({ "device": EA1 }));
        r.read::<k::Log>("program_log", json!({ "device": EA1, "program": "Director" }));
        r.read::<k::Backups>("cloud_backups", json!({ "location": MAIN }));
        r.read::<k::Rooms>("room_setup", json!({ "location": MAIN }));
        r.change::<Change>("rooms_take", json!({ "location": MAIN }));
        r.change::<Change>("cloud_backup_clock", json!({ "location": MAIN, "hour": 4 }));
        assert_eq!(r.change::<Value>("controller_command", json!({ "device": EA1, "command": "df" }))["output"], "said df -h");
        r.end();
    }
    #[test]
    fn cameras_and_recorders() {
        use made_up::{BRIDGE, CAMERA, RECORDER};
        let mut r = Run::new();
        r.stand.cameras();
        r.read::<cam::List>("cameras", json!({ "location": MAIN }));
        for (d, more) in [(CAMERA, 23), (RECORDER, 3), (BRIDGE, 1)] {
            let v = r.read::<cam::One>("camera", json!({ "device": d }));
            let pages: Vec<String> = v["pages"].as_array().unwrap().iter().map(|p| p["page"].as_str().unwrap().into()).collect();
            assert_eq!(pages.len(), more);
            for p in pages { r.read::<cam::Page>("camera_page", json!({ "device": d, "page": p })); }
        }
        r.read::<cam::Turn>("camera_ptz", json!({ "device": CAMERA }));
        r.read::<cam::Shot>("camera_picture", json!({ "device": CAMERA }));
        r.read::<cam::Recorder>("recorder", json!({ "device": RECORDER }));
        r.read::<cam::Recorder>("recorder", json!({ "device": CAMERA }));
        r.read::<cam::SignIns>("recorder_sign_in", json!({ "device": RECORDER }));
        r.read::<cam::Areas>("bridge_areas", json!({ "device": BRIDGE }));
        r.read::<cam::OneArea>("bridge_areas", json!({ "device": BRIDGE, "stream": 0, "area": 0 }));
        r.change::<Change>("camera_move", json!({ "device": CAMERA, "to": "Left" }));
        r.change::<Change>("cameras_hand_over", json!({ "location": MAIN }));
        r.change::<Change>("cameras_ask_access", json!({ "location": MAIN, "how_long": "24h" }));
        r.end();
    }
    #[test]
    fn the_wifi_after_a_change() {
        let mut r = Run::new();
        r.change::<Change>("wifi_net_change", json!({ "location": MAIN, "network": made_up::NET, "name": "Lake 2" }));
        r.change::<Change>("wifi_apply", json!({ "location": MAIN }));
        r.end();
    }
    #[test]
    fn a_takeover_on_site() {
        let mut r = Run::new();
        r.read::<t::AllJobs>("takeover_state", json!({}));
        r.read::<t::Advice>("takeover_advice", json!({ "mine": false, "new_owner": false, "control4": true, "customer_can": false }));
        r.read::<t::Ready>("takeover_ready", json!({}));
        let v = r.change::<Change>("customer_new", json!({ "first": "Old House", "last": "Takeover", "temporary": true, "place": place("Old House") }));
        assert!(missing::<t::Named>(&v["customer"]).is_empty() && missing::<t::Named>(&v["location"]).is_empty());
        let job = v["job"].as_str().expect("a job").to_string();
        r.read::<t::AllJobs>("takeover_state", json!({}));
        r.read::<t::Inventory>("inventory", json!({}));
        r.read::<t::Hub>("hub_find", json!({ "mac": made_up::HUB_MAC, "job": job }));
        r.change::<Change>("hub_claim", json!({ "mac": made_up::HUB_MAC, "job": job }));
        r.read::<t::State>("takeover_state", json!({ "job": job }));
        let v = r.change::<Change>("takeover_start", json!({ "job": job }));
        assert!(missing::<t::State>(&v["state"]).is_empty());
        for _ in 0..8 { if r.read::<t::State>("takeover_state", json!({ "job": job }))["step"] == "found" { break } }
        let v = r.change::<Change>("takeover_finish", json!({ "job": job, "location": HOUSE }));
        assert_eq!((v["done"].clone(), missing::<t::House>(&v["house"])), (json!(true), vec![]), "{v}");
        assert!(v["devices"].is_number() && v.get("expected").is_some());
        assert_eq!(r.read::<t::State>("takeover_state", json!({ "job": job }))["step"], "finished");
        r.read::<t::Needs>("account_needs", json!({ "location": HOUSE }));
        r.change::<Change>("takeover_cleanup", json!({ "job": job, "do": "device" }));
        r.change::<Change>("takeover_cleanup", json!({ "job": job, "do": "location" }));
        r.end();
    }
    #[test]
    fn customers_who_chose_him_and_what_control4_wants() {
        let mut r = Run::new();
        r.stand.change(|w| { w.needs.insert(MAIN.into(), made_up::need("LINK_LOCATION_TO_ACCOUNT", json!({}))); w.control4 = vec![json!({ "externalAccountId": "made-up-9", "name": "Lake House", "locationId": MAIN, "requiredAction": made_up::need("LINK_LOCATION_TO_ACCOUNT", json!({})) })]; });
        r.read::<t::Waiting>("pending", json!({}));
        r.read::<t::Needs>("account_needs", json!({ "location": MAIN }));
        r.read::<t::AllNeeds>("account_needs", json!({}));
        r.read::<t::Others>("other_devices", json!({ "location": MAIN }));
        let v = r.change::<Change>("pending_accept", json!({ "who": made_up::WAITING, "customer": LAKE }));
        assert!(missing::<t::Named>(&v["customer"]).is_empty() && missing::<t::Named>(&v["location"]).is_empty(), "{v}");
        r.change::<Change>("pending_deny", json!({ "who": made_up::WAITING_2 }));
        r.change::<Change>("account_resolve", json!({ "location": MAIN, "type": "LINK_LOCATION_TO_ACCOUNT" }));
        r.end();
    }
    #[test]
    fn customers_and_locations() {
        let mut r = Run::new();
        r.read::<care::Person>("customer_details", json!({ "customer": LAKE }));
        r.read::<newjob_form::Where>("location_details", json!({ "location": MAIN }));
        r.read::<newjob_form::Spotted>("map_find", json!({ "address1": "4 Example Street", "city": "Example", "state": "", "postal": "", "country": "United States" }));
        assert_eq!(r.read::<newjob_form::Spotted>("map_find", json!({ "pasted": "41.88, -87.63" }))["lat"], 41.88);
        r.change::<Change>("customer_change", json!({ "customer": LAKE, "phone": "555-0177" }));
        r.change::<Change>("location_change", json!({ "location": MAIN, "place": { "name": "Big House", "notify": true, "commercial": true } }));
        let v = r.change::<Change>("location_new", json!({ "customer": LAKE, "place": place("Barn") }));
        let new = v["location"]["id"].as_str().expect("the new one").to_string();
        let v = r.change::<Change>("location_delete", json!({ "location": new }));
        assert!(v.get("customer").is_some(), "whether the customer went with it: {v}");
        r.end();
    }
    #[test]
    fn a_new_job_and_the_road_back() {
        let mut r = Run::new();
        let v = r.change::<Change>("customer_new", json!({ "first": "Oak", "last": "Hill", "business": "", "phone": "", "place": place("Home") }));
        assert_eq!((&v["customer"]["id"], &v["location"]["id"]), (&json!(NEW_CUSTOMER), &json!(NEW_LOCATION)));
        r.read::<newjob_form::Where>("location_details", json!({ "location": NEW_LOCATION }));
        r.change::<Change>("location_change", json!({ "location": NEW_LOCATION, "place": { "address1": "5 Example Street" } }));
        r.stand.change(|w| w.button = true);
        let f = r.read::<newjob::Found>("hub_find", json!({ "mac": made_up::EA5_MAC, "location": NEW_LOCATION }));
        r.read::<newjob::Press>("hub_button", json!({ "mac": made_up::EA5_MAC, "attempt": f["attempt"] }));
        r.change::<Change>("hub_claim", json!({ "mac": made_up::EA5_MAC, "location": NEW_LOCATION, "attempt": f["attempt"], "name": "EA-5" }));
        made_up::connected(&r.ctx, None);
        let id = json!({ "device": made_up::FREE_EA5, "location": NEW_LOCATION });
        r.read::<s::Controllers>("controllers", json!({ "location": NEW_LOCATION }));
        r.stand.change(|w| w.director = json!({ "director": "disabled", "role": "primary" }));
        r.change::<Change>("director_on", id.clone());
        for _ in 0..5 { if r.read::<newjob::Awake>("director_state", id.clone())["on"] == true { break } }
        made_up::connected(&r.ctx, Some(("control4_ea5_000FFF000034", "New", 0)));
        r.read::<newjob::Box_>("box_state", id.clone());
        let v = r.change::<Value>("register_new", id.clone());
        assert!(v["sent_at"].is_number() && v["says"].is_string(), "{v}");
        r.read::<s::Registering>("register_state", id.clone());
        r.read::<t::Handing>("handoff_state", json!({ "location": NEW_LOCATION }));
        r.read::<newjob::HandOff>("handoff_state", json!({ "location": NEW_LOCATION }));
        r.change::<Change>("handoff_send", json!({ "location": NEW_LOCATION, "email": "owner@example.invalid" }));
        r.change::<Change>("handoff_cancel", json!({ "location": NEW_LOCATION }));
        r.change::<Change>("unregister", id.clone());
        r.change::<Change>("device_move", json!({ "device": made_up::FREE_EA5 }));
        // To another account, in one step.
        made_up::connected(&r.ctx, Some((EA1_NAME, "Lake House", 40)));
        r.stand.change(|w| { w.director = json!({ "director": "connected", "role": "primary" }); w.controller["registered"] = json!(true); w.account["hasRegisteredController"] = json!(true); w.account["commonName"] = json!(EA1_NAME); });
        let v = r.change::<Value>("account_move", json!({ "device": EA1, "location": MAIN, "account": OTHER }));
        assert!(v["sent_at"].is_number() && v["says"].is_string(), "{v}");
        r.end();
    }
}
