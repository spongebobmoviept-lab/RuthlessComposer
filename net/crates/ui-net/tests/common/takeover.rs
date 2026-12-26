//! Made-up answers about taking a system over, in the shapes of the engine (`c4-area-ovrc/src/takeover`). Two customers wait,
//! one Pro device lies in the inventory, and the house that is searched has two locations of another dealer. Everybody and
//! everything in here is invented.
use super::{asked_as, id, no, now, row, t};
use area::record::Recording;
use area::{AreaError, AreaResult, Value, json};
use std::sync::{Arc, Mutex};

const MIN: i64 = 60_000;
/// The temporary customer with his location, the house that comes over, and the new owner with his.
pub const TEMP: (u32, u32) = (0x70, 0x71);
pub const HOUSE: (u32, u32) = (0x80, 0x81);
pub const NEW: (u32, u32) = (0x90, 0x91);
/// The Pro device in the inventory, and one by its label.
pub const HUB: u32 = 0x301;
pub const HUB_MAC: &str = "00:0F:FF:00:03:01";
pub const JOB: &str = "job-1";

#[derive(Default)]
pub struct World {
    /// Somebody waits, and there is something to put right.
    pub busy: bool,
    asked: usize,
    questions: Vec<Value>,
    job: bool,
    display: String,
    device: String,
    /// How often the state was read since the last step.
    reads: usize,
    searched: bool,
    finished: bool,
    tidy: [bool; 4],
    /// The Pro device stays in the house.
    stays: bool,
    accepted: Vec<String>,
    denied: Vec<String>,
    unregistered: bool,
    owner: Option<String>,
    moved: Vec<String>,
    old_gone: bool,
    registered: bool,
    hand: &'static str,
    fixed: bool,
}
fn customer(n: (u32, u32), name: &str, place: &str) -> Value { json!({ "id": id(n.0), "name": name, "online": 0, "offline": 0, "locations": [{ "id": id(n.1), "name": place, "address": "", "offline": 0 }] }) }
impl World {
    pub fn new(busy: bool) -> World { World { busy, ..Default::default() } }
    pub fn customers(&self, all: &mut Value) {
        let v = all["customers"].as_array_mut().unwrap();
        if self.old_gone { v.retain(|c| c["id"] != id(2)) }
        if self.job && !self.tidy[3] { let mut c = customer(TEMP, &self.display, "Temporary"); if self.tidy[2] { c["locations"] = json!([]) } v.push(c) }
        if self.finished { v.push(customer(HOUSE, "Cedar House", "Main House")) }
        if let Some(n) = &self.owner { v.push(customer(NEW, n, "Main House")) }
        for (i, w) in self.accepted.iter().enumerate() { v.push(customer((0xa0 + i as u32, 0xb0 + i as u32), w, "Main House")) }
    }
    /// What is in the locations of these stories.
    pub fn devices(&self, location: &str, old: Vec<Value>) -> Vec<Value> {
        let gone = |d: &Value| self.moved.iter().any(|m| *m == t(d, "id"));
        if location == id(HOUSE.1) { return (0..20).map(|n| row(0x800 + n, &format!("House device {}", n + 1), if n == 0 { ("CONTROL4", "Control4") } else { ("SWITCH", "Switch") }, "Example", "EX-1", "", "online", "")).collect() }
        if location == id(NEW.1) { return super::devices(&id(0x21)).0.into_iter().filter(gone).collect() }
        old.into_iter().filter(|d| !gone(d)).collect()
    }
    pub fn controllers(&self, location: &str, old: Vec<Value>, state: fn(&str, &str) -> Value) -> Vec<Value> {
        let gone = |d: &Value| self.moved.iter().any(|m| *m == t(d, "id"));
        let set = |mut c: Value, yes: bool| { if c["role"] == "primary" { c["registered"] = state(if yes { "yes" } else { "no" }, "") } c };
        if location == id(0x21) { return old.into_iter().filter(|c| !gone(c)).map(|c| set(c, !self.unregistered)).collect() }
        old
    }
    /// Those that were moved to the new owner.
    pub fn new_controllers(&self, all: Vec<Value>, state: fn(&str, &str) -> Value) -> Vec<Value> {
        all.into_iter().filter(|c| self.moved.iter().any(|m| *m == t(c, "id"))).map(|mut c| { if c["role"] == "primary" { c["registered"] = state(if self.registered { "yes" } else { "no" }, "") } c }).collect()
    }
    fn yes(&mut self, q: &Value, typed: &str) -> AreaResult {
        let done = |says: &str, more: Value| { let mut v = json!({ "sent": true, "clear": true, "done": true, "says": says, "note": null, "answer": [] }); for (k, x) in more.as_object().unwrap() { v[k.as_str()] = x.clone() } Ok(v) };
        assert!(q["type"].is_null() || typed.eq_ignore_ascii_case(t(q, "type")), "the engine takes no yes without the word");
        self.reads = 0;
        let a = &q["args"];
        match (t(q, "op"), t(a, "do")) {
            ("customer_new", _) if a["temporary"] == true => { (self.job, self.display) = (true, t(a, "display").into()); done("Done. The customer is on your list.", json!({ "job": JOB, "customer": { "id": id(TEMP.0), "name": self.display }, "location": { "id": id(TEMP.1), "name": "Temporary" } })) }
            ("customer_new", _) => { let n = format!("{} {}", t(a, "first"), t(a, "last")); self.owner = Some(n.clone()); done("Done. The customer is on your list.", json!({ "job": null, "customer": { "id": id(NEW.0), "name": n }, "location": { "id": id(NEW.1), "name": a["place"]["name"] } })) }
            ("hub_claim", _) => { self.device = id(HUB); done("Done. OvrC shows it there.", json!({ "device": { "id": id(HUB), "name": "OvrC-300" } })) }
            ("takeover_start", _) => { self.searched = true; let s = self.state(); done("The search is running. This can take up to 20 minutes.", json!({ "job": JOB, "state": s })) }
            ("takeover_finish", _) => { self.finished = true; done("Done. Main House is on your list, under Cedar House, with 20 devices.", json!({ "job": JOB, "house": house(), "devices": 20, "expected": 20, "needs": [] })) }
            ("takeover_cleanup", d) => { self.tidy[match d { "device" => 0, "scan" => 1, "location" => 2, _ => 3 }] = true; done(if d == "device" { "Done. OvrC shows it there." } else { "Done. It is not on your list any more." }, json!({})) }
            ("pending_accept", _) => { self.accepted.push(t(q, "name").into()); done("Done. He is on your list.", json!({ "who": a["who"], "customer": { "id": id(0xa0), "name": q["name"] }, "location": { "id": id(0xb0), "name": "Main House" } })) }
            ("pending_deny", _) => { self.denied.push(t(q, "name").into()); done("Done. He is off the waiting list.", json!({ "who": a["who"], "name": q["name"] })) }
            ("account_resolve", _) => { self.fixed = true; done("Done. Control4 wants nothing more here.", json!({ "need": null })) }
            ("unregister", _) => { self.unregistered = true; done("Done. The controller is not registered any more.", json!({})) }
            ("device_move", _) => { self.stays |= t(a, "device") == id(HUB); self.moved.push(t(a, "device").into()); done("Done. OvrC shows it there.", json!({})) }
            ("location_delete", _) => { self.old_gone = true; done("Done. It is not on your list any more.", json!({})) }
            ("location_scan", _) => done("The hub is looking over the network now.", json!({})),
            ("register_new", _) => { self.registered = true; Ok(json!({ "sent": true, "done": null, "sent_at": now(), "says": "OvrC took it." })) }
            ("handoff_send", _) => { self.hand = "PENDING"; done("Done. OvrC says that he is invited.", json!({ "state": hand("PENDING") })) }
            ("handoff_cancel", _) => { self.hand = "NOT_SENT"; done("Done. No invitation is open.", json!({ "state": hand("NOT_SENT") })) }
            (op, _) => panic!("nobody told the made-up engine about {op}"),
        }
    }
    pub fn state(&mut self) -> Value {
        self.reads += 1;
        let some = json!([found("Main House", 14, 20)]);
        let (step, says, list) = if self.finished { ("finished", "Main House is on your list, under Cedar House.", json!([])) }
            else if self.searched { match self.reads { 0..=1 => ("searching", LOOKING, json!([])), 2 => ("searching", LOOKING, some), _ => ("found", "Choose the location you take over.", json!([found("Main House", 14, 20), found("Guest House", 3, 20)])) } }
            else if self.device.is_empty() { ("device", "There is no Pro device of yours in the temporary location yet.", json!([])) }
            else if self.reads <= 1 { ("plug_in", "Your Pro device is not online yet. Plug it into the customer's network.", json!([])) } else { ("ready", "Your Pro device is online. Is it plugged in at the customer's house now?", json!([])) };
        json!({ "job": JOB, "at": now(), "temporary": true, "step": step, "says": says, "place": if self.tidy[2] { Value::Null } else { json!({ "id": id(TEMP.1), "name": "Temporary", "customer": self.display }) }, "device": if self.device.is_empty() { Value::Null } else { json!(self.device) }, "chosen": if self.finished { json!(id(HOUSE.1)) } else { Value::Null },
            "running": step == "searching", "searched_at": if self.searched { json!(now() - 7 * MIN - 5000) } else { Value::Null }, "slow": false, "found": list, "total": null, "house": if self.finished { house() } else { Value::Null }, "new_shape": null, "online_at": { "public": "198.51.100.7", "lan": "192.0.2.77" }, "moved": null, "arrived": [], "tidy": { "device": self.tidy[0], "scan": self.tidy[1], "can_scan": self.stays, "location": self.tidy[2], "customer": self.tidy[3] } })
    }
}
const LOOKING: &str = "Looking through the house. This can take up to 20 minutes. You can close this window; it goes on.";
pub fn house() -> Value { json!({ "temporary": false, "customer": { "id": id(HOUSE.0), "name": "Cedar House" }, "id": id(HOUSE.1), "name": "Main House" }) }
pub fn found(name: &str, n: i64, of: i64) -> Value {
    let can = n * 100 / of >= 30;
    json!({ "id": id(if name == "Main House" { HOUSE.1 } else { 0x82 }), "name": name, "found": n, "of": of, "share": n * 100 / of, "can": can, "why_not": if can { Value::Null } else { json!(format!("Only {n} of {of} found. OvrC wants at least 30%. Switch more devices on and search again.")) },
        "devices": (0..n).map(|k| json!({ "model": format!("EX-{}", k + 1), "mac": format!("00:0F:FF:00:09:{k:02X}") })).collect::<Vec<_>>() })
}
fn hand(status: &str) -> Value {
    let (can, says) = match status { "PENDING" => (json!(["cancel"]), "He is invited and has not answered. To invite him again, withdraw this invitation first."), _ => (json!(["send"]), "Not handed over yet.") };
    json!({ "status": status, "kind": null, "ready": true, "can": can, "says": says, "fields": null, "email": null, "customer_email": "ann@example.com" })
}
pub fn need(kind: &str, says: &str, op: &str) -> Value { json!({ "type": kind, "says": says, "op": op, "typed": null, "only_by_location": false, "title": null, "ovrc_says": null, "info": null, "data": null }) }
pub fn chose(n: u32, first: &str, last: &str) -> Value { json!({ "who": format!("made-up-{n}"), "name": format!("{first} {last}"), "first": first, "last": last, "location": "Main House", "phone": format!("555-01{n:02}"), "email": format!("{}@example.com", first.to_lowercase()) }) }
/// Yes or no to a question of this job. `None`: it is none of them.
pub fn answer(w: &mut World, a: &Value) -> Option<AreaResult> {
    let i = w.questions.iter().position(|q| q["ask"] == a["ask"])?;
    let q = w.questions.remove(i);
    Some(if a["yes"] == true { w.yes(&q, t(a, "typed")) } else { Ok(json!({ "sent": false })) })
}

/// The ops of the job. `of`: where the world of this file is in the one of `ovrc.rs`.
pub fn ops<W: Send + 'static>(mut rec: Recording, w: &Arc<Mutex<W>>, of: fn(&mut W) -> &mut World) -> Recording {
    fn put<W: Send + 'static>(rec: Recording, w: &Arc<Mutex<W>>, of: fn(&mut W) -> &mut World, op: &'static str, f: impl Fn(&Value, &mut World) -> AreaResult + Send + Sync + 'static) -> Recording { let w = w.clone(); rec.on("ovrc", op, move |a| f(a, of(&mut w.lock().unwrap()))) }
    // A question: its name, its sentence, its warnings, and what has to be typed.
    type Said = (String, String, Vec<&'static str>, Option<String>);
    let asks: &[(&'static str, fn(&Value, &World) -> Said)] = &[
        ("customer_new", |a, _| if a["temporary"] == true { (t(a, "display").into(), format!("Make the temporary customer \"{}\" with the location \"{}\"? It is only for your Pro device. Nobody gets a mail.", t(a, "display"), t(&a["place"], "name")), vec![], None) } else { let n = format!("{} {}", t(a, "first"), t(a, "last")); (n.clone(), format!("Make the customer \"{n}\" with the location \"{}\"?", t(&a["place"], "name")), vec!["It is not known whether OvrC sends him a mail."], None) }),
        ("hub_claim", |_, w| ("OvrC-300".into(), format!("Take \"OvrC-300\" out of your inventory and put it into {}, Temporary?", w.display), vec![], None)),
        ("takeover_start", |_, w| (w.display.clone(), format!("Search this house and take its gear from the other dealer? Customer: {}. Your device: OvrC-300. OvrC looks for everything another dealer has on this network. How many devices is not known yet. OvrC says it may start moving them during the search. We cannot undo this. The other dealer is told. Make sure the owner asked you to do this.", w.display), vec!["First time from this program. If OvrC says no, nothing has changed.", "Is this the network of another customer of yours? Then stop: OvrC may take his devices too."], Some(w.display.clone()))),
        ("takeover_finish", |_, _| ("Main House".into(), "Make Main House yours? Location: Main House. Your customer for now: Takeover, Cedar House. Devices: 14 found of 20. All 20 should come over. The other dealer loses it and is told. We cannot undo this.".into(), vec!["First time from this program. Afterwards it looks whether the house is on your list, and tells you what it finds."], Some("Main House".into()))),
        ("takeover_cleanup", |a, w| ("x".into(), match t(a, "do") { "device" => format!("Take \"OvrC-300\" out of {}, Temporary and put it into your inventory?", w.display), "scan" => "Let the hub of Cedar House, Main House look over the network once?".into(), "location" => format!("Delete the temporary location \"Temporary\" of \"{}\"? There is no device in it. It cannot be brought back.", w.display), _ => format!("Delete the temporary customer \"{}\"? There is no location left. It cannot be brought back.", w.display) }, vec![], None)),
        ("pending_accept", |a, _| { let n = waiting().iter().find(|c| c["who"] == a["who"]).map(|c| t(c, "name").to_string()).unwrap(); (n.clone(), if a["customer"].is_null() { format!("Accept {n} as the new customer \"{}\"? You become the dealer for Main House.", t(a, "display")) } else { format!("Accept {n} into your customer \"Maple Lane\"? You become the dealer for Main House.") }, vec![], None) }),
        ("pending_deny", |a, _| { let n = waiting().iter().find(|c| c["who"] == a["who"]).map(|c| t(c, "name").to_string()).unwrap(); (n.clone(), format!("Decline {n}? He gets a mail that he has to choose another dealer. You can't take that back."), vec![], Some(n)) }),
        ("account_resolve", |_, _| ("Lake House".into(), "Tell Control4 that you are the dealer of Lake House, Main House now? The dealer Control4 has for it loses it.".into(), vec!["First time from this program."], Some("RESOLVE".into()))),
        ("unregister", |_, _| ("Maple Controller".into(), "Take \"Maple Controller\" at Maple Lane off its Control4 account? Remote access stops for everybody until it is registered again. The programming stays on the controller.".into(), vec![], Some("Maple Controller".into()))),
        ("device_move", |a, _| { let n = super::devices(&id(0x21)).0.iter().find(|d| d["id"] == a["device"]).map_or("OvrC-300".to_string(), |d| t(d, "name").into()); (n.clone(), format!("Move \"{n}\" from Maple Lane to Ann Sample, Main House?"), vec![], Some(n)) }),
        ("location_delete", |_, _| ("Maple Lane".into(), "Delete the location \"Maple Lane\" of \"Maple Lane\"? There is no device in it. It cannot be brought back.".into(), vec![], Some("Maple Lane".into()))),
        ("location_scan", |_, _| ("Main House".into(), "Let the hub of Ann Sample, Main House look over the network once?".into(), vec![], None)),
        ("register_new", |_, _| ("Maple Controller".into(), "Create a new Control4 account in the name of \"Ann Sample\" and register \"Maple Controller\" at Ann Sample, Main House to it? You hold the account until you hand it over. The project on the controller is not touched.".into(), vec!["First time from this program."], None)),
        ("handoff_send", |a, _| ("Ann Sample".into(), format!("Send the invitation for Ann Sample, Main House to {}? The customer gets a mail from Control4. In it he takes over his account and chooses his own password.", t(a, "email")), vec![], None)),
        ("handoff_cancel", |_, _| ("Ann Sample".into(), "Withdraw the invitation for Ann Sample, Main House? The link in his mail does not work any more after that.".into(), vec![], None)),
    ];
    for (op, says) in asks {
        rec = put(rec, w, of, op, move |a, w| {
            let (name, says, warnings, typed) = says(a, w);
            w.asked += 1;
            let mut q = asked_as(&format!("t{}", w.asked), op, &name, &says, warnings, typed);
            let shown = q.clone();
            q["args"] = a.clone();
            w.questions.push(q);
            Err(AreaError::new(409, "needs_yes", "Nothing was sent. A person has to say yes to this first.").with_detail(shown))
        });
    }
    let rec = put(rec, w, of, "takeover_state", |a, w| {
        if a["job"].is_null() {
            let jobs = if w.job { json!([{ "job": JOB, "at": now(), "temporary": true, "place": { "id": id(TEMP.1), "name": "Temporary", "customer": w.display }, "searched_at": if w.searched { json!(now() - 7 * MIN) } else { Value::Null }, "finished_at": if w.finished { json!(now()) } else { Value::Null }, "proven": w.finished, "waits": w.searched && !w.finished }]) } else { json!([]) };
            return Ok(json!({ "jobs": jobs }));
        }
        if !w.job { return no(404, "not_found", "This takeover is not remembered on this computer any more.") }
        Ok(w.state())
    });
    let rec = put(rec, w, of, "takeover_forget", |_, w| { (w.job, w.searched, w.finished) = (false, false, false); Ok(json!({ "forgotten": true })) });
    let rec = put(rec, w, of, "takeover_use", |_, w| { (w.job, w.display) = (true, "Harbor Loft".into()); Ok(json!({ "job": JOB, "location": { "id": id(0x41), "name": "Harbor Loft" }, "customer": { "name": "Harbor Loft" } })) });
    let rec = put(rec, w, of, "takeover_ready", |_, _| Ok(json!({ "company": true, "certified": true, "certified_says": "OvrC knows your Control4 certification.", "ready": null, "step": null, "says": null, "device": null, "online": null })));
    // The same table as the engine's.
    let rec = put(rec, w, of, "takeover_advice", |a, _| {
        let y = |k: &str| a[k] == true;
        let (road, why) = match (y("mine"), y("new_owner"), y("control4")) {
            (false, false, true) if y("customer_can") => ("anywhere", "The customer can choose you himself at Control4, so nobody has to drive there. It only works when the old dealer handed him his account. If not, on site still works."),
            (false, true, true) => ("site_then_owner", "First the takeover on site. The old owner's Control4 account does not pass to the new one, so the controller gets a new account after that."),
            (false, ..) => ("site", "Another dealer has it. You bring a Pro device of yours, and OvrC finds the old dealer's gear on the network."),
            (true, true, true) => ("owner", "It is yours already, so there is no takeover. The controller needs an account for the new owner."),
            (true, true, false) => ("details", "It is yours already. Only the customer's details change; if he has more locations, move this one's devices to a new customer."),
            _ => ("nothing", "It is yours already, and the owner is the same. There is nothing to take over."),
        };
        Ok(json!({ "road": road, "why": why, "steps": [] }))
    });
    let rec = put(rec, w, of, "inventory", |_, _| Ok(json!({ "at": now(), "devices": [{ "id": id(HUB), "name": "OvrC-300", "model": "OVRC-300-PRO", "mac": HUB_MAC, "pro": true, "kind": "HUB", "kind_name": "Hub" }, { "id": id(0x302), "name": "Spare Switch", "model": "AN-210", "mac": "00:0F:FF:00:03:02", "pro": false, "kind": "SWITCH", "kind_name": "Switch" }] })));
    let rec = put(rec, w, of, "hub_find", |a, _| {
        let hub = |whose: &str, pro: bool, ways: Value, at: Value, says: &str| Ok(json!({ "mac": a["mac"], "device": id(HUB), "name": if pro { "OvrC-300" } else { "Spare Switch" }, "model": null, "kind": "HUB", "pro": pro, "whose": whose, "where": at, "ways": ways, "attempt": if ways[0] == "button" { json!("try-1") } else { Value::Null }, "timeout": null, "other": [], "says": says }));
        let nowhere = json!({ "customer": null, "location": null, "id": null });
        // The last two digits say what it is.
        match t(a, "mac").to_uppercase().chars().rev().take(2).collect::<String>().as_str() {
            "10" => hub("inventory", true, json!([]), nowhere, "It is in your inventory."),
            "20" => hub("free", true, json!(["number"]), nowhere, "Type the number on its label: the service tag or the serial number."),
            "30" => hub("free", true, json!(["button"]), nowhere, "Press the ID button of the controller now."),
            "40" => hub("yours", true, json!([]), json!({ "customer": "Birch Corner", "location": "Birch Corner", "id": id(0x31) }), "It is in a location of yours. If it still works there, that house loses it."),
            "50" => hub("someone_else", true, json!([]), nowhere, "It belongs to somebody else, so it cannot be used."),
            "60" => hub("inventory", false, json!([]), nowhere, "It is in your inventory."),
            _ => no(404, "not_found", "OvrC does not know a device with this MAC address. Look at the label again."),
        }
    });
    let rec = put(rec, w, of, "hub_button", |_, _| Ok(json!({ "ready": true, "status": "READY", "says": "The button was pressed." })));
    let rec = put(rec, w, of, "pending", |_, w| {
        let all: Vec<Value> = if w.busy { waiting().into_iter().filter(|c| !w.accepted.iter().chain(&w.denied).any(|n| n == t(c, "name"))).collect() } else { vec![] };
        Ok(json!({ "at": now(), "more": false, "says": "", "waiting": all }))
    });
    let rec = put(rec, w, of, "account_needs", |a, w| {
        let dealer = need("DEALER_OF_RECORD_CHANGE", "Control4 still has another dealer for it.", "account_resolve");
        if a["location"].is_null() {
            return Ok(json!({ "at": now(), "accounts": 9, "says": "Something is still to do for 2 of 9 Control4 accounts.", "needs": [
                { "account": "made-up-a", "name": "Lake House", "active": true, "project_type": "C4", "location": { "id": id(0x11), "name": "Main House" }, "customer": id(1), "need": dealer },
                { "account": "made-up-b", "name": "Quarry House", "active": true, "project_type": "C4", "location": { "id": null, "name": null }, "customer": null, "need": need("TAKEOVER", "It belongs to another dealer. Take the system over, on site.", "takeover_advice") }] }))
        }
        let needs = if a["location"] == id(HOUSE.1) || a["location"] == id(0x11) && w.busy && !w.fixed { json!([dealer]) } else { json!([]) };
        let needs = if w.fixed { json!([]) } else { needs };
        let says = if needs == json!([]) { "Control4 wants nothing more for this location." } else { "Something is still to do for Control4." };
        Ok(json!({ "at": now(), "location": { "id": a["location"] }, "needs": needs, "tied": "ACCOUNT_MAPPED", "tied_says": "The location and its Control4 account are tied together.", "says": says }))
    });
    let rec = put(rec, w, of, "handoff_state", |_, w| Ok(hand(if w.hand.is_empty() { "NOT_SENT" } else { w.hand })));
    put(rec, w, of, "other_devices", |_, _| Ok(json!({ "at": now(), "devices": [{ "id": id(0x400), "model": "AN-310", "mac": "00:0F:FF:00:04:00", "at": "Cedar House", "claimed": true }], "new_shape": null, "says": "" })))
}
fn waiting() -> Vec<Value> { vec![chose(1, "Ann", "Sample"), chose(2, "Ben", "Example")] }
