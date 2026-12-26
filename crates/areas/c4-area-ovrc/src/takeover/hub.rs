//! The Pro device of the dealer: finding it, proving that it is his, and putting it into the temporary location. And the
//! devices that OvrC sees in a location and that belong somewhere else.

use super::change::What;
use super::{layer, refused, told, Told, Todo, PRO};
use crate::house::{self, kind, name, rows, text};
use crate::way::Tries;
use crate::wire::{field_names, Call, Id, Kind, Secret, Trouble, CUSTOMERS};
use crate::Desk;
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::time::Duration;
use tokio::time::Instant;

/// Whose a device is, as `find` has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Nobody's yet. It has to be proved that it is his.
    Free,
    Inventory,
    /// At one of his own customers.
    Mine,
    /// Of somebody else.
    Other,
    Unknown,
}
impl Whose {
    fn key(self) -> &'static str {
        match self {
            Whose::Free => "free",
            Whose::Inventory => "inventory",
            Whose::Mine => "yours",
            Whose::Other => "someone_else",
            Whose::Unknown => "unknown",
        }
    }
}

/// What `find` said about one device.
#[derive(Clone, Debug)]
pub struct Found {
    pub device: Option<String>,
    pub name: String,
    pub model: Option<String>,
    pub kind: String,
    pub whose: Whose,
    pub location: Option<String>,
    /// The names of where it is, for the person.
    at: (Option<String>, Option<String>),
    number: bool,
    attempt: Option<String>,
    timeout: Option<i64>,
    /// Ways to prove it that this program does not do, and types it does not know.
    other: Vec<String>,
    /// OvrC's own word on whether it may be moved, and its reason when not.
    can_move: Option<bool>,
    why_not: Option<String>,
}
impl Found {
    fn read(v: &Value) -> Found {
        let v = layer(v);
        let claims: Vec<&Value> = v.get("claimInfo").and_then(Value::as_array).into_iter().flatten().collect();
        let of = |t: &str| claims.iter().find(|c| text(c, "type").as_deref() == Some(t)).copied();
        let (whose, c) = if let Some(c) = of("differentCustomerNoAccess") {
            (Whose::Other, Some(c))
        } else if let Some(c) = of("inventory") {
            (Whose::Inventory, Some(c))
        } else if let Some(c) = of("differentCustomerHasAccess") {
            (Whose::Mine, Some(c))
        } else if ["serviceTag", "serialNumber", "c4ButtonPress", "lanAddress", "lutron"].iter().any(|t| of(t).is_some()) {
            (Whose::Free, None)
        } else {
            (Whose::Unknown, None)
        };
        let known = ["differentCustomerNoAccess", "inventory", "differentCustomerHasAccess", "serviceTag", "serialNumber", "c4ButtonPress"];
        let press = of("c4ButtonPress");
        let field = |k: &str| c.and_then(|c| text(c, k));
        let k = kind(v).0;
        Found {
            device: text(v, "deviceId").or_else(|| field("deviceId")).filter(|d| Id::new(d).is_ok()),
            name: field("deviceName").or_else(|| text(v, "name")).or_else(|| text(v, "model")).unwrap_or_else(|| "Device without a name".into()),
            model: text(v, "model"),
            kind: k,
            whose,
            location: field("locationId").filter(|_| whose == Whose::Mine),
            at: if whose == Whose::Other { (None, None) } else { (field("customerName"), field("location")) },
            number: of("serviceTag").is_some() || of("serialNumber").is_some(),
            attempt: press.and_then(|p| text(p, "attemptId")).or_else(|| press.and_then(|_| text(v, "attemptId"))),
            timeout: press.and_then(|p| p.get("timeoutSeconds")?.as_i64()),
            other: claims.iter().filter_map(|c| text(c, "type")).filter(|t| !known.contains(&t.as_str())).collect(),
            can_move: c.and_then(|c| super::is(c, "canTransfer")),
            why_not: field("canTransferDisabledDescription"),
        }
    }
    fn ways(&self) -> Vec<&'static str> {
        let mut w = Vec::new();
        if self.whose == Whose::Free {
            w.extend(self.number.then_some("number"));
            w.extend(self.attempt.is_some().then_some("button"));
        }
        w
    }
    /// `None`: OvrC did not say what it is.
    fn pro(&self) -> Option<bool> {
        (self.kind != "OTHER").then(|| PRO.contains(&self.kind.as_str()))
    }
    /// `Some(false)`: a hub or something else. `None`: OvrC did not say what it is.
    fn controller(&self) -> Option<bool> {
        (self.kind != "OTHER").then(|| self.kind == "CONTROL4")
    }
    /// Why it cannot be moved out of where it is, in OvrC's words when it has some.
    fn stays(&self) -> Option<String> {
        (self.can_move == Some(false)).then(|| match &self.why_not {
            Some(w) => format!("OvrC does not let this device be moved: {}", w.chars().take(300).collect::<String>()),
            None => "OvrC does not let this device be moved, and gives no reason.".into(),
        })
    }
    fn says(&self) -> String {
        if let Some(s) = self.stays() {
            return s;
        }
        match self.whose {
            Whose::Inventory => "It is in your inventory.".into(),
            Whose::Mine => "It is in a location of yours. If it still works there, that house loses it.".into(),
            Whose::Other => "It belongs to somebody else, so it cannot be used.".into(),
            Whose::Free if self.ways().is_empty() => "OvrC wants a proof for this device that the program cannot give. Add it on OvrC's own page.".into(),
            Whose::Free if self.number => "Type the number on its label: the service tag or the serial number.".into(),
            Whose::Free => "Press the ID button of the controller now.".into(),
            Whose::Unknown => "OvrC does not say whose it is, or how to prove that it is yours.".into(),
        }
    }
    fn told(&self, mac: &str) -> Value {
        json!({
            "mac": mac, "device": self.device, "name": self.name, "model": self.model, "kind": self.kind, "pro": self.pro(), "controller": self.controller(), "can_move": self.can_move, "why_not": self.stays(),
            "whose": self.whose.key(), "where": { "customer": self.at.0, "location": self.at.1, "id": self.location },
            "ways": self.ways(), "attempt": self.attempt, "timeout": self.timeout, "other": self.other, "says": self.says(),
        })
    }
}

/// As long as OvrC's page lets the name of a device be.
const DEVICE_NAME: usize = 31;

/// How a claim is proved.
pub struct Proof<'a> {
    pub number: Option<&'a Secret>,
    pub attempt: Option<&'a str>,
    pub name: Option<&'a str>,
}

fn no_mapping(t: &Trouble) -> bool {
    t.raw.0.as_ref().is_some_and(|v| v["message"].to_string().to_lowercase().contains("dealer mapping does not exist"))
}
fn mac(a: &Args) -> AreaResult<String> {
    house::mac(a.str("mac")?).ok_or_else(|| AreaError::bad_request("This is not a MAC address. It has twelve digits, 0 to 9 and A to F."))
}
fn attempt(s: &str) -> AreaResult<String> {
    let s = s.trim();
    if s.is_empty() || s.len() > 200 || s.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(AreaError::bad_request("\"attempt\" is what hub_find answered."));
    }
    Ok(s.to_string())
}

impl Desk {
    pub(super) async fn inventory(&self) -> AreaResult {
        let g = self.got("inventory", 60, true, Call::Inventory, Tries::Patient).await?;
        let all = rows(&g.v, &["items", "devices", "data"])?;
        let list: Vec<Value> = all
            .iter()
            .map(|d| {
                let (k, kind_name) = kind(d);
                // OvrC's page shows no kind in this list. Without one it is not known, and `find` tells it later.
                let pro = (k != "OTHER").then(|| PRO.contains(&k.as_str()));
                json!({ "id": text(d, "deviceId"), "name": name(d), "brand": text(d, "brandName").or_else(|| text(d, "brand")), "model": text(d, "model"), "mac": text(d, "macAddress"), "pro": pro, "kind": k, "kind_name": kind_name })
            })
            .collect();
        let whole = all.len() < CUSTOMERS && house::all_there(&g.v, all.len());
        Ok(json!({ "at": g.at, "devices": list, "more": !whole }))
    }

    /// Ask what OvrC knows of a MAC address. A device that is claimed comes back as an error with the answer inside.
    async fn find(&self, mac: &str, origin: Option<&Id>) -> AreaResult<Found> {
        let r = self.ask(Call::Find { mac: mac.into(), origin: origin.cloned() }, Tries::Once).await;
        let f = match r {
            Ok(v) => Found::read(&v),
            Err(t) => match t.raw.0.as_ref().filter(|v| layer(v).get("claimInfo").is_some_and(Value::is_array)) {
                Some(v) => Found::read(v),
                None if no_mapping(&t) => return Err(self.read_refused(t)),
                None if matches!(t.kind, Kind::NotThere | Kind::BadQuestion) => return Err(AreaError::new(409, "not_found", "OvrC does not know a device with this MAC address. Look at the label again.").with_detail(t.numbers())),
                None => return Err(self.read_refused(t)),
            },
        };
        self.engine.takeover.lock().unwrap().finds.insert(format!("{mac} {}", origin.map_or("", Id::as_str)), (Instant::now(), f.clone()));
        Ok(f)
    }
    /// A read that OvrC said no to, in the words of [`refused`] where they say more.
    pub(super) fn read_refused(&self, t: Trouble) -> AreaError {
        if no_mapping(&t) { refused(t, &Told { call: String::new(), fields: Vec::new(), expect: None, strict: false }) } else { t.into() }
    }

    pub(super) async fn hub_find(&self, a: &Args) -> AreaResult {
        let mac = mac(a)?;
        let origin = match (a.opt_str("job")?, a.opt_str("location")?) {
            (Some(j), _) => Some(self.job(j)?.place()?),
            (None, Some(l)) => Some(Id::new(l)?),
            _ => None,
        };
        Ok(self.find(&mac, origin.as_ref()).await?.told(&mac))
    }

    pub(super) async fn hub_button(&self, a: &Args) -> AreaResult {
        let (mac, attempt) = (mac(a)?, attempt(a.str("attempt")?)?);
        let v = self.ask(Call::ConfirmStatus { mac, attempt }, Tries::Patient).await.map_err(|t| self.read_refused(t))?;
        let status = text(layer(&v), "status");
        let ready = status.as_deref().map(|s| s == "READY");
        let says = match ready {
            Some(true) => "The button was pressed.".to_string(),
            Some(false) => "Not yet. Press the ID button of the controller.".to_string(),
            None => format!("OvrC's answer has no status in it. It has: {}.", super::top_names(&v).join(", ")),
        };
        Ok(json!({ "ready": ready, "status": status, "says": says }))
    }

    pub(super) fn claim_from(&self, a: &Args) -> AreaResult<Todo> {
        let mac = mac(a)?;
        let job = a.opt_str("job")?.map(|j| self.job(j)).transpose()?;
        let to = match (&job, a.opt_str("location")?) {
            (Some(j), _) => j.place()?,
            (None, Some(l)) => Id::new(l)?,
            _ => return Err(AreaError::bad_request("\"job\" or \"location\" is missing.")),
        };
        let number = a.opt_str("number")?.map(|n| n.trim().to_uppercase()).filter(|n| !n.is_empty());
        if number.as_ref().is_some_and(|n| n.len() > 64 || n.chars().any(char::is_control)) {
            return Err(AreaError::bad_request("This is not the number of a label."));
        }
        let name = a.opt_str("name")?.map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
        // As OvrC's page has it.
        if name.as_ref().is_some_and(|n| n.chars().count() > DEVICE_NAME) {
            return Err(AreaError::bad_request(format!("The name of a device has {DEVICE_NAME} letters at most.")));
        }
        if name.as_ref().is_some_and(|n| n.contains(['\'', '"', ';', '/', '\\']) || n.chars().any(char::is_control)) {
            return Err(AreaError::bad_request("The name of a device cannot have ' \" ; / or \\ in it."));
        }
        Ok(Todo::Claim { mac, to, job: job.map(|j| j.job), number: number.map(Secret::new), attempt: a.opt_str("attempt")?.map(attempt).transpose()?, name })
    }

    pub(super) async fn claim(&self, t: &Todo, mac: &str, to: &Id, job: Option<&str>, how: Proof<'_>, said: Option<String>) -> AreaResult {
        let p = self.place(to).await?;
        // With the ID button the last answer has to do: a new one could begin the time anew.
        let kept = how.attempt.and_then(|a| {
            let all = self.engine.takeover.lock().unwrap();
            all.finds.get(&format!("{mac} {to}")).filter(|(at, f)| at.elapsed() < Duration::from_secs(900) && f.attempt.as_deref() == Some(a)).map(|(_, f)| f.clone())
        });
        let f = match kept {
            Some(f) => f,
            None => self.find(mac, Some(to)).await?,
        };
        let detail = || json!({ "found": f.told(mac) });
        if job.is_some() && f.pro() == Some(false) {
            return Err(AreaError::new(409, "not_a_pro_device", "This is no Pro device, so it cannot search a house. Nothing was sent.").with_detail(detail()));
        }
        let device = f.device.as_deref().map(Id::new).transpose()?;
        match (f.whose, &device) {
            (Whose::Other, _) => return Err(AreaError::new(409, "someone_else", "This device belongs to somebody else, so it cannot be used. Nothing was sent.")),
            (Whose::Unknown, _) => return Err(AreaError::new(409, "unclear", "OvrC does not say whose this device is, or how to prove that it is yours. Nothing was sent.").with_detail(detail())),
            (Whose::Inventory | Whose::Mine, _) if f.can_move == Some(false) => return Err(AreaError::new(409, "cannot_move", "OvrC does not let this device be moved. Nothing was sent.").with_detail(detail())),
            (Whose::Inventory | Whose::Mine, None) => return Err(AreaError::new(409, "unclear", "OvrC gave no number for this device. Nothing was sent.").with_detail(detail())),
            (Whose::Inventory | Whose::Mine, Some(d)) => {
                let r = self.carry(t, d, Some(to), None, false, Some(&f), said).await?;
                if let (Some(j), true) = (job, r["done"] != json!(false)) {
                    self.edit_job(j, |j| (j.device, j.device_home) = (Some(d.to_string()), false))?;
                }
                return Ok(r);
            }
            (Whose::Free, _) => {}
        }
        let proof = match (how.number, how.attempt) {
            (Some(n), _) if f.number => What::Confirm { mac: mac.into(), number: Some(n.clone()), attempt: None },
            (_, Some(a)) if f.attempt.is_some() => What::Confirm { mac: mac.into(), number: None, attempt: Some(a.into()) },
            _ => return Err(AreaError::new(409, "needs_proof", format!("{} Nothing was sent.", f.says())).with_detail(detail())),
        };
        let n = how.name.unwrap_or(&f.name).replace(['\'', '"', ';', '/', '\\'], " ").chars().take(DEVICE_NAME).collect::<String>().trim().to_string();
        let says = format!("Claim \"{n}\" as yours and put it into {p}?");
        self.asked(t, &said, &n, &says, Vec::new(), None)?;
        let _busy = self.begin(mac)?;
        let r = self.prepared(proof)?;
        let first = self.send(r).await?;
        let here = |device: Option<&str>| json!({ "device": { "id": device, "name": n }, "location": { "id": p.id, "name": p.name, "customer": p.customer } });
        if !first.clear() {
            return Ok(told(&first, None, "It is not known whether OvrC took the proof. The device was not put into the location. Look it up again.", here(device.as_ref().map(Id::as_str))));
        }
        let Some(device) = text(layer(first.answer()), "deviceId").and_then(|d| Id::new(&d).ok()).or(device) else {
            return Ok(told(&first, None, "OvrC took the proof, but gave no number for the device, so it was not put into the location.", here(None)));
        };
        let r = self.prepared(What::Claim { location: to.clone(), device: device.clone(), name: n.clone(), pro: f.pro().unwrap_or(false) })?;
        // The proof was taken, so "nothing was changed" would be wrong whatever comes back now.
        let went = self.send(r).await.map_err(|e| {
            let why = e.message.replace(" Nothing was changed, as far as OvrC says.", "").replace(" Nothing was sent.", "");
            let mut d = e.detail.clone().unwrap_or_else(|| json!({}));
            d["proof_taken"] = json!(true);
            AreaError { message: format!("OvrC took the proof that this device is yours, but it is not in the location yet. The second step did not work: {why} Look it up again, then add it once more."), ..e }.with_detail(d)
        })?;
        self.stale(&[&format!("devices:{to}"), &format!("detail:{device}"), &format!("header:{to}"), "inventory"]);
        let list = self.device_rows(to, true).await.ok();
        let done = list.and_then(|g| Some(rows(&g.v, &["items"]).ok()?.iter().any(|d| text(d, "deviceId").as_deref() == Some(device.as_str()))));
        if let (Some(j), true) = (job, done != Some(false)) {
            self.edit_job(j, |j| (j.device, j.device_home) = (Some(device.to_string()), false))?;
        }
        let says = match done {
            Some(true) => "Done. OvrC shows it in the location.",
            Some(false) => "OvrC does not show it in the location yet. Look again in a minute.",
            None => "It is not known whether it took: the location could not be read afterwards.",
        };
        Ok(told(&went, done, says, here(Some(device.as_str()))))
    }

    pub(super) async fn other_devices(&self, l: Id) -> AreaResult {
        let p = self.place(&l).await?;
        let g = self.got(&format!("discovered:{l}"), 60, true, Call::Discovered(l.clone()), Tries::Patient).await?;
        let list: Vec<Value> = rows(&g.v, &["items", "data"])?
            .iter()
            .map(|d| json!({ "id": text(d, "deviceId"), "model": text(d, "model"), "mac": text(d, "macAddress"), "at": text(d, "locationName"), "claimed": super::is(d, "isClaimed") }))
            .collect();
        let fields = if list.iter().all(|d| d["id"].is_null()) && !list.is_empty() { Some(field_names(&g.v)) } else { None };
        Ok(json!({
            "at": g.at, "location": { "id": p.id, "name": p.name }, "devices": list, "new_shape": fields,
            "says": "Moving single devices over is not built yet. OvrC's own page does it. Names, notes and logs do not come along.",
        }))
    }
}
