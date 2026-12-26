//! Making a customer or a location, moving a device, searching once more, and taking the temporary things away again.

use super::change::What;
use super::hub::Found;
use super::{is, layer, told, Job, Todo, PRO};
use crate::house::{self, is_controller, kind, mine, name, rows, text, Place};
use crate::way::Tries;
use crate::wire::{Call, Id, Kind, Trouble, CUSTOMERS};
use crate::{now, soft, word, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::collections::HashSet;

/// As long as OvrC's own page lets a name be. Also the name a customer is shown with.
pub(super) const NAME: usize = 40;

fn field(v: &Value, k: &str, most: usize) -> AreaResult<String> {
    let s = match v.get(k) {
        None | Some(Value::Null) => "",
        Some(Value::String(s)) => s.trim(),
        _ => return Err(AreaError::bad_request(format!("\"{k}\" has to be a text."))),
    };
    if s.chars().count() > most || s.chars().any(char::is_control) {
        return Err(AreaError::bad_request(format!("\"{k}\" is too long, or has something in it that is no text. {most} letters at most.")));
    }
    Ok(s.to_string())
}
fn needed(v: &Value, k: &str, most: usize) -> AreaResult<String> {
    field(v, k, most).and_then(|s| if s.is_empty() { Err(AreaError::bad_request(format!("\"{k}\" is missing."))) } else { Ok(s) })
}

/// Something with an at sign and a dot after it. Whether it is the right one only the person knows.
pub fn email(s: &str) -> AreaResult<String> {
    let s = s.trim();
    let good = s.len() <= 254 && !s.contains(|c: char| c.is_whitespace() || c.is_control()) && s.split_once('@').is_some_and(|(a, b)| !a.is_empty() && !b.contains('@') && b.contains('.') && !b.starts_with('.') && !b.ends_with('.'));
    if good { Ok(s.to_string()) } else { Err(AreaError::bad_request("This is not an email address.")) }
}

/// A new customer.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub(super) first: String,
    pub(super) last: String,
    pub(super) business: String,
    pub(super) display: String,
    pub(super) email: Option<String>,
    pub(super) phone: String,
}
impl Person {
    pub fn from(a: &Args) -> AreaResult<Person> {
        let v = a.raw();
        let (first, last) = (needed(v, "first", NAME)?, needed(v, "last", NAME)?);
        let display = Some(field(v, "display", NAME)?).filter(|d| !d.is_empty()).unwrap_or_else(|| format!("{first} {last}"));
        if display.chars().count() > NAME {
            return Err(AreaError::bad_request(format!("First and last name together are longer than the {NAME} letters OvrC shows. Give a shorter \"display\".")));
        }
        let mail = Some(field(v, "email", 254)?).filter(|m| !m.is_empty()).map(|m| email(&m)).transpose()?;
        Ok(Person { first, last, business: field(v, "business", NAME)?, display, email: mail, phone: field(v, "phone", NAME)? })
    }
    /// Without an email the field is not there at all, so nobody can be mailed.
    pub fn body(&self) -> Value {
        let mut b = json!({ "firstName": self.first, "lastName": self.last, "businessName": self.business, "displayAs": self.display, "phone": self.phone });
        if let Some(m) = &self.email {
            b["email"] = json!(m);
        }
        b
    }
    /// What goes along besides the name, for the question: whoever says yes has to see it.
    fn in_words(&self) -> String {
        [("Email", self.email.as_deref().unwrap_or("")), ("Phone", &self.phone), ("Business", &self.business)].iter().filter(|x| !x.1.is_empty()).map(|(w, s)| format!(" {w}: {s}.")).collect()
    }
}

/// A new location.
#[derive(Clone, Debug, PartialEq)]
pub struct NewPlace {
    pub(super) name: String,
    address1: String,
    address2: String,
    city: String,
    state: String,
    postal: String,
    country: String,
    country_code: String,
    timezone: String,
    at: Option<(f64, f64)>,
    /// `None`, here and below: OvrC's record does not say it. Then it is not sent back as if it were a no.
    commercial: Option<bool>,
    isp: String,
    job_code: String,
    notify: Option<bool>,
    /// OvrC knows only a postal code for it. Kept as it was, never set here.
    postal_only: Option<bool>,
    /// Fields of the call that OvrC's record did not have. Left out again, unless there is something in them now.
    gone: Vec<&'static str>,
}
impl NewPlace {
    /// What a caller gives. An answer of OvrC is read by [`NewPlace::of_record`].
    pub fn from(v: &Value) -> AreaResult<NewPlace> {
        if !v.is_object() {
            return Err(AreaError::bad_request("\"place\" is an object with name, country, country_code and timezone."));
        }
        let yes = |k: &str| match v.get(k) {
            None | Some(Value::Null) => Ok(false),
            Some(Value::Bool(b)) => Ok(*b),
            _ => Err(AreaError::bad_request(format!("\"{k}\" is true or false."))),
        };
        let deg = |k: &str, most: f64| match v.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(n) => n.as_f64().filter(|n| n.abs() <= most).map(Some).ok_or_else(|| AreaError::bad_request(format!("\"{k}\" is not a place on the map."))),
        };
        let at = match (deg("lat", 90.0)?, deg("lng", 180.0)?) {
            (Some(a), Some(b)) => Some((a, b)),
            (None, None) => None,
            _ => return Err(AreaError::bad_request("A place on the map needs \"lat\" and \"lng\".")),
        };
        let code = needed(v, "country_code", 2)?.to_ascii_uppercase();
        if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(AreaError::bad_request("\"country_code\" has two letters, like US."));
        }
        let timezone = needed(v, "timezone", 64)?;
        if !timezone.contains('/') {
            return Err(AreaError::bad_request("\"timezone\" is a name like America/Chicago."));
        }
        Ok(NewPlace {
            name: needed(v, "name", NAME)?,
            address1: field(v, "address1", 200)?,
            address2: field(v, "address2", 200)?,
            city: field(v, "city", 100)?,
            state: field(v, "state", 100)?,
            postal: field(v, "postal", 20)?,
            country: needed(v, "country", 100)?,
            country_code: code,
            timezone,
            at,
            commercial: Some(yes("commercial")?),
            isp: field(v, "isp", 100)?,
            job_code: field(v, "job_code", 100)?,
            notify: Some(yes("notify")?),
            postal_only: Some(false),
            gone: Vec::new(),
        })
    }

    /// A location as `GET v3/locations` has it, which the form of OvrC's page reads. Nothing is checked: what OvrC has, goes back to it. `None`: this is no
    /// whole record, and one that is not whole is never sent back.
    pub(super) fn of_record(v: &Value) -> Option<NewPlace> {
        let a = v.get("addressV2").filter(|a| a.is_object())?;
        let t = |v: &Value, k: &str| text(v, k).filter(|s| s != "-").unwrap_or_default();
        let g = v.get("geometry").or_else(|| a.get("geometry"));
        let deg = |k: &str| g.and_then(|g| g.get(k)).and_then(Value::as_f64);
        // 0 and 0 is how OvrC writes "no place on the map".
        let at = deg("lat").zip(deg("lng")).filter(|p| *p != (0.0, 0.0));
        Some(NewPlace {
            name: text(v, "name")?,
            address1: t(a, "address1"),
            address2: t(a, "address2"),
            city: t(a, "city"),
            state: t(a, "state"),
            postal: t(a, "postalCode"),
            country: t(a, "country"),
            country_code: t(a, "countryShortCode"),
            timezone: t(v, "timeZoneId"),
            at,
            commercial: text(v, "rescom").map(|r| r.eq_ignore_ascii_case("commercial")),
            isp: t(v, "ispName"),
            job_code: t(v, "jobCode"),
            notify: is(v, "hasNotificationsEnabled"),
            postal_only: is(v, "postalCodeOnly"),
            gone: ["ispName", "jobCode"].into_iter().filter(|k| v.get(*k).is_none()).chain(g.is_none().then_some("geometry")).collect(),
        })
    }

    /// The same names as a caller gives them.
    pub(super) fn told(&self) -> Value {
        json!({
            "name": self.name, "address1": self.address1, "address2": self.address2, "city": self.city, "state": self.state, "postal": self.postal,
            "country": self.country, "country_code": self.country_code, "timezone": self.timezone, "lat": self.at.map(|p| p.0), "lng": self.at.map(|p| p.1),
            "commercial": self.commercial, "isp": self.isp, "job_code": self.job_code, "notify": self.notify,
        })
    }

    /// This record with some fields changed. Only what is given is checked: what OvrC has already stays as it is.
    pub(super) fn with(&self, given: &Value) -> AreaResult<NewPlace> {
        let Some(m) = given.as_object() else { return Err(AreaError::bad_request("\"place\" is an object with the fields that change.")) };
        let mut trial = json!({ "name": "x", "country": "x", "country_code": "US", "timezone": "a/b" });
        let known = self.told();
        for (k, v) in m.iter().filter(|(_, v)| !v.is_null()) {
            if known.get(k).is_none() {
                return Err(AreaError::bad_request(format!("\"{k}\" is no field of a location.")));
            }
            trial[k] = v.clone();
        }
        let new = NewPlace::from(&trial)?;
        let has = |k: &str| m.get(k).is_some_and(|v| !v.is_null());
        let mut p = self.clone();
        for (k, to, from) in [
            ("name", &mut p.name, &new.name),
            ("address1", &mut p.address1, &new.address1),
            ("address2", &mut p.address2, &new.address2),
            ("city", &mut p.city, &new.city),
            ("state", &mut p.state, &new.state),
            ("postal", &mut p.postal, &new.postal),
            ("country", &mut p.country, &new.country),
            ("country_code", &mut p.country_code, &new.country_code),
            ("timezone", &mut p.timezone, &new.timezone),
            ("isp", &mut p.isp, &new.isp),
            ("job_code", &mut p.job_code, &new.job_code),
        ] {
            if has(k) {
                to.clone_from(from);
            }
        }
        if has("lat") {
            p.at = new.at;
        }
        if has("commercial") {
            p.commercial = new.commercial;
        }
        if has("notify") {
            p.notify = new.notify;
        }
        // Somebody typed a street: it is more than a postal code now.
        p.postal_only = self.postal_only.map(|p| p && !has("address1"));
        Ok(p)
    }

    /// What OvrC's page wants before it registers a controller here, by the names of the fields.
    pub fn missing(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = [("address1", &self.address1), ("city", &self.city), ("postal", &self.postal), ("country", &self.country)].into_iter().filter(|x| x.1.is_empty()).map(|x| x.0).collect();
        out.extend(self.at.is_none().then_some("map"));
        out
    }
    /// `zone`: how the field of the time zone is spelled in this call. OvrC has two spellings.
    pub fn body(&self, zone: &str) -> Value {
        // OvrC's page sends a dash for these three when they are empty.
        let or_dash = |s: &str| if s.is_empty() { "-".to_string() } else { s.to_string() };
        let mut b = json!({
            "name": self.name,
            "addressV2": {
                "address1": self.address1, "address2": self.address2, "city": or_dash(&self.city), "state": or_dash(&self.state),
                "postalCode": or_dash(&self.postal), "country": self.country, "countryShortCode": self.country_code,
            },
        });
        b[zone] = json!(self.timezone);
        if let Some(c) = self.commercial {
            b["rescom"] = json!(if c { "commercial" } else { "residential" });
        }
        for (k, is) in [("notifyMe", self.notify), ("postalCodeOnly", self.postal_only)] {
            if let Some(is) = is {
                b[k] = json!(is);
            }
        }
        for (k, s) in [("ispName", &self.isp), ("jobCode", &self.job_code)] {
            if !s.is_empty() || !self.gone.contains(&k) {
                b[k] = json!(s);
            }
        }
        // OvrC's page always sends a place on the map, and 0, 0 is how it writes "none".
        if self.at.is_some() || !self.gone.contains(&"geometry") {
            let (lat, lng) = self.at.unwrap_or((0.0, 0.0));
            b["geometry"] = json!({ "lat": lat, "lng": lng });
        }
        b
    }
    /// The address in one line.
    pub fn line(&self) -> String {
        [&self.address1, &self.address2, &self.city, &self.state, &self.postal, &self.country].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ")
    }
    /// Everything that goes along with a new location, for the question.
    fn in_words(&self) -> String {
        let mut out = format!(" Address: {}. Time zone: {}.", self.line(), self.timezone);
        if let Some((a, b)) = self.at {
            out += &format!(" On the map: {a}, {b}.");
        }
        out += if self.commercial == Some(true) { " It is a business." } else { " It is a home." };
        for (w, s) in [("Internet provider", &self.isp), ("Job number", &self.job_code)] {
            if !s.is_empty() {
                out += &format!(" {w}: {s}.");
            }
        }
        out + if self.notify == Some(true) { " OvrC's notifications to you: on." } else { " OvrC's notifications to you: off." }
    }
    pub(super) fn warnings(&self) -> Vec<String> {
        let missing = in_words(&self.missing());
        if missing.is_empty() { Vec::new() } else { vec![format!("Missing: {missing}. Registering a Control4 controller there needs that.")] }
    }
}

/// The fields of [`NewPlace::missing`] for a sentence.
pub fn in_words(missing: &[&str]) -> String {
    missing.iter().map(|m| match *m { "address1" => "the street", "city" => "the city", "postal" => "the postal code", "country" => "the country", _ => "the place on the map" }).collect::<Vec<_>>().join(", ")
}

/// A location that a read of a moment ago showed empty. Only [`Desk::empty_location`] makes one.
#[derive(Clone)]
pub struct EmptyLocation(Id);
impl EmptyLocation {
    pub fn id(&self) -> &Id {
        &self.0
    }
    #[cfg(test)]
    pub fn sample(id: &str) -> EmptyLocation {
        EmptyLocation(Id::new(id).unwrap())
    }
}
/// A customer whom a read of a moment ago showed without any location, or with a single one that is empty. Only [`Desk::empty_customer`] makes one.
#[derive(Clone)]
pub struct EmptyCustomer(Id);
impl EmptyCustomer {
    pub fn id(&self) -> &Id {
        &self.0
    }
    #[cfg(test)]
    pub fn sample(id: &str) -> EmptyCustomer {
        EmptyCustomer(Id::new(id).unwrap())
    }
}

/// Where a device is now.
#[derive(Debug, PartialEq)]
pub enum Where {
    At(String),
    Inventory,
    Unknown,
}

fn no(says: &str) -> AreaError {
    AreaError::conflict(format!("{says} Nothing was sent."))
}

impl Desk {
    // --------------------------------------------------------------- a customer, a location

    pub(super) async fn new_customer(&self, t: &Todo, who: &Person, place: &NewPlace, temporary: bool, said: Option<String>) -> AreaResult {
        if temporary && who.email.is_some() {
            return Err(AreaError::bad_request("A temporary customer gets no email address, so that nobody can be mailed."));
        }
        let before = self.all_customers(true).await?;
        if before.list.iter().any(|c| c.name.trim().eq_ignore_ascii_case(&who.display)) {
            return Err(no("You have a customer with this name already. Take another name, or add a location to him."));
        }
        let dealer = self.company().await?.ok_or_else(|| no("OvrC does not say which company you belong to, and a new customer needs it."))?;
        let says = if temporary {
            format!("Make the temporary customer \"{}\" with the location \"{}\"? It is only for your Pro device. Nobody gets a mail.{}{}", who.display, place.name, who.in_words(), place.in_words())
        } else {
            format!("Make the customer \"{}\" with the location \"{}\"?{}{}", who.display, place.name, who.in_words(), place.in_words())
        };
        let mut warnings = if temporary { Vec::new() } else { place.warnings() };
        if let Some(m) = &who.email {
            warnings.push(format!("OvrC may send a mail to {m}."));
        }
        self.asked(t, &said, &who.display, &says, warnings, None)?;
        let _busy = self.begin("a new customer")?;
        let r = self.prepared(What::NewCustomer { who: Box::new(who.clone()), place: Box::new(place.clone()), dealer })?;
        let job = temporary.then(word);
        if let Some(j) = &job {
            // On the disk before it goes out: also after a lost answer something remembers that a customer may be there.
            let j = Job { job: j.clone(), at: now(), temporary: true, ..Default::default() };
            self.edit_jobs(|all| all.push(j))?;
        }
        let went = match self.send(r).await {
            Ok(w) => w,
            Err(e) => {
                if let Some(j) = &job {
                    self.edit_jobs(|all| all.retain(|x| x.job != *j))?;
                }
                return Err(e);
            }
        };
        let old: HashSet<&str> = before.list.iter().map(|c| c.id.as_str()).collect();
        let answer = layer(went.answer());
        let after = self.all_customers(true).await.ok();
        let new = after.as_ref().and_then(|a| {
            let id = text(answer, "customerId");
            a.list.iter().filter(|c| !old.contains(c.id.as_str())).find(|c| id.as_deref() == Some(&c.id) || c.name.trim().eq_ignore_ascii_case(&who.display))
        });
        let l = new.and_then(|c| c.locations.iter().find(|l| text(answer, "locationId").is_none_or(|i| i == l.id)).or(c.locations.first()));
        let done = match (&after, new) {
            (_, Some(_)) => Some(true),
            (Some(_), None) => Some(false),
            (None, _) => None,
        };
        if let (Some(j), Some(c)) = (&job, new) {
            let (c, l) = (c.id.clone(), l.map(|l| l.id.clone()));
            self.edit_job(j, |j| (j.customer, j.location) = (Some(c), l))?;
        }
        let says = match done {
            Some(true) if l.is_none() => "The customer is on your list, but his location is not there yet. Look again in a minute.",
            Some(true) => "Done. The customer is on your list.",
            Some(false) if went.clear() => "OvrC said yes, but the customer is not on your list yet. Look again in a minute, before you make another one.",
            Some(false) => "OvrC did not answer clearly, and the customer is not on your list. Look again in a minute, before you make another one.",
            None => "It is not known whether it took: your list could not be read afterwards. Look at it before you make another one.",
        };
        let more = json!({
            "job": job,
            "customer": new.map(|c| json!({ "id": c.id, "name": c.name })),
            "location": l.map(|l| json!({ "id": l.id, "name": l.name })),
        });
        Ok(told(&went, done, says, more))
    }

    pub(super) async fn new_location(&self, t: &Todo, customer: &Id, place: &NewPlace, said: Option<String>) -> AreaResult {
        let before = self.all_customers(true).await?;
        let c = before.list.iter().find(|c| c.id == customer.as_str()).ok_or_else(|| AreaError::not_found("OvrC does not show this customer in your account."))?;
        if c.locations.iter().any(|l| l.name.trim().eq_ignore_ascii_case(&place.name)) {
            return Err(no("This customer has a location with this name already."));
        }
        let says = format!("Make the location \"{}\" for \"{}\"?{}", place.name, c.name, place.in_words());
        self.asked(t, &said, &place.name, &says, place.warnings(), None)?;
        let _busy = self.begin(customer.as_str())?;
        let r = self.prepared(What::NewLocation { customer: customer.clone(), place: Box::new(place.clone()) })?;
        let went = self.send(r).await?;
        let old: HashSet<&str> = c.locations.iter().map(|l| l.id.as_str()).collect();
        let after = self.all_customers(true).await.ok();
        let new = after.as_ref().and_then(|a| a.list.iter().find(|x| x.id == c.id)?.locations.iter().find(|l| !old.contains(l.id.as_str())));
        let done = after.as_ref().map(|_| new.is_some());
        let says = match done {
            Some(true) => "Done. The location is on your list.",
            Some(false) => "The location is not on your list yet. Look again in a minute, before you make another one.",
            None => "It is not known whether it took: your list could not be read afterwards.",
        };
        Ok(told(&went, done, says, json!({ "customer": { "id": c.id, "name": c.name }, "location": new.map(|l| json!({ "id": l.id, "name": l.name })) })))
    }

    // --------------------------------------------------------------- moving a device

    /// Is it in the inventory? `None`: the inventory could not be read.
    pub(super) async fn in_inventory(&self, device: &Id) -> Option<bool> {
        let g = self.got("inventory", 60, true, Call::Inventory, Tries::Patient).await.ok()?;
        let r = rows(&g.v, &["items", "devices", "data"]).ok()?;
        let there = r.iter().any(|d| text(d, "deviceId").as_deref() == Some(device.as_str()));
        // A list that is not whole proves only what is on it.
        (there || (r.len() < CUSTOMERS && house::all_there(&g.v, r.len()))).then_some(there)
    }

    /// Where a device is, read now.
    pub(super) async fn where_is(&self, device: &Id) -> Where {
        let d = self.details(device, true).await.ok();
        match d.as_ref().and_then(|g| text(&g.v, "locationId")) {
            Some(l) => Where::At(l),
            None if self.in_inventory(device).await == Some(true) => Where::Inventory,
            None => Where::Unknown,
        }
    }

    pub(super) async fn move_device(&self, t: &Todo, device: &Id, to: Option<&Id>, job: Option<&str>, said: Option<String>) -> AreaResult {
        self.carry(t, device, to, job, job.is_none(), None, said).await
    }

    /// Move one device. `known`: what `find` said about it, for one that lies in the inventory.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn carry(&self, t: &Todo, device: &Id, to: Option<&Id>, job: Option<&str>, typed: bool, known: Option<&Found>, said: Option<String>) -> AreaResult {
        let d = match (self.details(device, true).await, known) {
            (Ok(d), _) => Some(d.v.clone()),
            (Err(e), Some(_)) if !matches!(e.code.as_str(), "not_signed_in" | "no_answer") => None,
            (Err(e), _) => return Err(e),
        };
        let v = d.as_ref().unwrap_or(&Value::Null);
        if d.is_some() && !mine(v) {
            return Err(no("The hub only saw this device on the network, so it cannot be moved. The hub of the new location finds it again."));
        }
        let n = d.as_ref().map(name).or_else(|| known.map(|k| k.name.clone())).unwrap_or_else(|| "Device without a name".into());
        let from = match text(v, "locationId").or_else(|| known.and_then(|k| k.location.clone())) {
            Some(l) => Some(Id::new(&l)?),
            None => None,
        };
        // Out of the house of another dealer nothing is taken: `not_shared` looked only at where it goes.
        self.refuse_shared(from.as_ref(), None, said.is_some()).await?;
        let target = match to {
            Some(l) => Some(self.place(l).await?),
            None => None,
        };
        let here = json!({ "device": { "id": device.as_str(), "name": n }, "location": target.as_ref().map(|p| json!({ "id": p.id, "name": p.name, "customer": p.customer })) });
        let there = match (&from, to) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.in_inventory(device).await == Some(true),
            _ => false,
        };
        if there {
            let mut out = json!({ "sent": false, "done": true, "says": "It is there already." });
            out["device"] = here["device"].clone();
            out["location"] = here["location"].clone();
            return Ok(out);
        }
        let mut warnings = Vec::new();
        let mut at: Option<Place> = None;
        if let Some(l) = &from {
            let flags = self.flags(l).await?;
            if flags.running == Some(true) {
                return Err(no("A search for a takeover is running in its location right now. Wait until it is over."));
            }
            at = soft(self.place(l).await)?;
            if at.is_none() && known.is_none() {
                return Err(no("OvrC does not show the location of this device in your account."));
            }
            if is_controller(v) {
                let c = self.look_at(l, device, true).await?;
                if c.elsewhere() {
                    warnings.push("This controller says that it is registered, but not through OvrC. Moving it here does not change that registration: Tools > Account Services shows it.".into());
                }
                match c.registered.is {
                    Some(false) => {}
                    Some(true) => return Err(AreaError::new(409, "still_registered", "This controller is registered to a Control4 account. Unregister it first. Nothing was sent.")),
                    None => return Err(no("OvrC does not say clearly whether this controller is registered. A registered one cannot be moved.")),
                }
            }
            let pro = |x: &Value| PRO.contains(&kind(x).0.as_str());
            if pro(v) || flags.hub.as_deref() == Some(device.as_str()) {
                let others = soft(self.device_rows(l, true).await)?;
                let left = others.as_ref().and_then(|g| rows(&g.v, &["items"]).ok()).is_some_and(|r| r.iter().any(|x| mine(x) && pro(x) && text(x, "deviceId").as_deref() != Some(device.as_str())));
                // Not for a controller, which nobody puts there for that, and not for the temporary location, which goes next.
                if !left && job.is_none() && !is_controller(v) {
                    warnings.push("The location it leaves has no other Pro device. Without one, OvrC sees much less there.".into());
                }
            }
        }
        let (a, b) = (at.as_ref().map(|p| format!("{p}")), target.as_ref().map(|p| format!("{p}")));
        let says = match (&a, &b) {
            (Some(a), Some(b)) => format!("Move \"{n}\" from {a} to {b}?"),
            (None, Some(b)) => format!("Take \"{n}\" out of your inventory and put it into {b}?"),
            (Some(a), None) => format!("Take \"{n}\" out of {a} and put it into your inventory?"),
            (None, None) => format!("Put \"{n}\" into your inventory?"),
        };
        self.asked(t, &said, &n, &says, warnings, typed.then(|| n.clone()))?;
        let _busy = self.begin(device.as_str())?;
        let r = self.prepared(What::Move { device: device.clone(), to: to.cloned() })?;
        let went = self.send(r).await?;
        self.stale(&[&format!("detail:{device}"), "inventory"]);
        for l in from.iter().chain(to) {
            self.stale(&[&format!("devices:{l}"), &format!("header:{l}"), &format!("controllers:{l}")]);
        }
        let done = match (self.where_is(device).await, to) {
            (Where::At(l), Some(to)) => Some(l == to.as_str()),
            (Where::At(_), None) => Some(false),
            (Where::Inventory, None) => Some(true),
            (Where::Inventory, Some(_)) => Some(false),
            (Where::Unknown, _) => None,
        };
        if let (Some(j), Some(true), None) = (job, done, to) {
            self.edit_job(j, |j| j.device_home = true)?;
        }
        let says = match done {
            Some(true) => "Done. OvrC shows it there.",
            Some(false) => "OvrC does not show it there yet. Look again in a minute.",
            None => "It is not known whether it took: OvrC does not say where the device is now. Look before you repeat it.",
        };
        Ok(told(&went, done, says, here))
    }

    // --------------------------------------------------------------- search once more

    pub(super) async fn scan(&self, t: &Todo, l: &Id, job: Option<&str>, said: Option<String>) -> AreaResult {
        let p = self.place(l).await?;
        let f = self.flags(l).await?;
        if f.online != Some(true) {
            return Err(no("This location has no Pro device that is online, so nothing can look over its network. You can leave this step out, or plug a Pro device of yours in there first."));
        }
        if f.scanning == Some(true) || f.running == Some(true) {
            return Err(no("It is looking already."));
        }
        let says = format!("Let the hub of {p} look over the network once?");
        self.asked(t, &said, &p.name, &says, Vec::new(), None)?;
        let _busy = self.begin(l.as_str())?;
        let r = self.prepared(What::Scan(l.clone()))?;
        let went = self.send(r).await?;
        self.stale(&[&format!("devices:{l}"), &format!("header:{l}")]);
        // A scan leaves no trace that proves it, only the flag while it runs.
        let done = self.flags(l).await.ok().and_then(|f| f.scanning).filter(|s| *s);
        if let (Some(j), true) = (job, went.clear()) {
            self.edit_job(j, |j| j.scanned = true)?;
        }
        let says = match done {
            Some(_) => "The hub is looking over the network now.",
            None if went.clear() => "OvrC took it, but does not show that it is looking. The devices show up by themselves.",
            None => "It is not known whether it took. Look at the devices in some minutes.",
        };
        Ok(told(&went, done, says, json!({ "location": { "id": p.id, "name": p.name } })))
    }

    // --------------------------------------------------------------- taking things away

    /// Everything that has to be true before a location may go, read now.
    async fn empty_location(&self, l: &Id) -> AreaResult<(EmptyLocation, Place)> {
        let all = self.all_customers(true).await?;
        let c = all.list.iter().find(|c| c.locations.iter().any(|x| x.id == l.as_str())).ok_or_else(|| AreaError::not_found("OvrC does not show this location in your account."))?;
        let p = self.place(l).await?;
        for j in self.jobs() {
            if [&j.chosen, &j.landed].into_iter().any(|h| h.as_deref() == Some(l.as_str())) {
                return Err(AreaError::new(409, "taken_over", "This is the house that was taken over. The program does not delete it. Nothing was sent."));
            }
            if j.finish.is_some() && !j.proven && j.location.as_deref() == Some(l.as_str()) {
                return Err(AreaError::new(409, "not_proven", "The house was not seen on your list yet. Nothing gets deleted until it was. Nothing was sent."));
            }
        }
        if self.flags(l).await?.running == Some(true) {
            return Err(no("A search for a takeover is running in this location right now."));
        }
        // Each of these reads has to work: what could not be read is not empty.
        let devices = self.device_rows(l, true).await?;
        let all = rows(&devices.v, &["items"])?;
        let n = all.iter().filter(|d| mine(d)).count();
        if n == 0 && !house::all_there(&devices.v, all.len()) {
            return Err(no("OvrC counts more devices in this location than it shows, so it is not known to be empty."));
        }
        if n > 0 {
            return Err(AreaError::new(409, "not_empty", format!("There is still something in this location: {}. Nothing was sent.", super::devices(n))));
        }
        let controllers = self.got(&format!("controllers:{l}"), house::DEVICE_TTL, true, Call::Controllers(l.clone()), Tries::Patient).await?;
        let list = rows(&controllers.v, &["items"])?;
        if !list.is_empty() || !house::all_there(&controllers.v, 0) {
            return Err(AreaError::new(409, "not_empty", "There is still a controller in this location. Nothing was sent."));
        }
        match soft(self.got(&format!("account:{l}"), house::DEVICE_TTL, true, Call::Account(l.clone()), Tries::Patient).await)? {
            Some(g) if is(&g.v["account"], "hasRegisteredController") == Some(true) => return Err(AreaError::new(409, "still_registered", "The Control4 account of this location has a registered controller. Nothing was sent.")),
            // Only a clear no counts: this field says no, or OvrC says in so many words that there is no account.
            Some(g) if g.v.get("account").is_some_and(|a| a.is_null() || is(a, "hasRegisteredController") == Some(false)) => {}
            _ => return Err(no("OvrC does not say clearly whether a registered controller belongs to this location.")),
        }
        // A second word for whose it is. An answer that names somebody else stops it.
        if let Ok(cid) = Id::new(&c.id) {
            let v = soft(self.ask(Call::LocationOf { customer: cid, location: l.clone() }, Tries::Patient).await.map_err(Into::into))?;
            let row = v.as_ref().and_then(|v| rows(v, &["items", "locations"]).ok()?.iter().find(|r| text(r, "locationId").as_deref() == Some(l.as_str())));
            let v = row.or(v.as_ref().map(layer)).unwrap_or(&Value::Null);
            if text(v, "customerId").is_some_and(|x| x != c.id) || text(v, "locationId").is_some_and(|x| x != l.as_str()) {
                return Err(no("OvrC gives two different answers about whose location this is."));
            }
        }
        Ok((EmptyLocation(l.clone()), p))
    }

    pub(super) async fn delete_location(&self, t: &Todo, l: &Id, job: Option<&str>, said: Option<String>) -> AreaResult {
        let (empty, p) = self.empty_location(l).await?;
        let all = self.all_customers(false).await?;
        let c = all.list.iter().find(|c| c.locations.iter().any(|x| x.id == l.as_str())).ok_or_else(|| AreaError::not_found("OvrC does not show this location in your account."))?;
        let customer = &c.name;
        // OvrC's page never takes the last location away alone: it deletes the customer then, and the location goes with him.
        let last = only_one(c)?;
        let (what, whose) = if job.is_some() { ("the temporary location", "the temporary customer") } else { ("the location", "the customer") };
        let (says, word) = if last {
            (format!("Delete {whose} \"{customer}\" with his only location \"{}\"? As on OvrC's own page, a customer goes together with his last location. There is no device in it. It cannot be brought back.", p.name), customer)
        } else {
            (format!("Delete {what} \"{}\" of \"{customer}\"? There is no device in it. It cannot be brought back.", p.name), &p.name)
        };
        self.asked(t, &said, word, &says, Vec::new(), job.is_none().then(|| word.clone()))?;
        let _busy = self.begin(l.as_str())?;
        let r = self.prepared(if last { What::DeleteCustomer(EmptyCustomer(Id::new(&c.id)?)) } else { What::DeleteLocation(empty) })?;
        let went = self.send(r).await?;
        self.stale(&[&format!("devices:{l}"), &format!("header:{l}"), &format!("controllers:{l}")]);
        let after = self.all_customers(true).await.ok();
        let left = |a: &house::Customers| a.list.iter().any(|x| (last && x.id == c.id) || x.locations.iter().any(|x| x.id == l.as_str()));
        let done = after.map(|a| !left(&a));
        if let (Some(j), Some(true)) = (job, done) {
            self.edit_job(j, |j| (j.location_gone, j.customer_gone) = (true, j.customer_gone || last))?;
        }
        Ok(told(&went, done, gone(done), json!({ "location": { "id": p.id, "name": p.name }, "customer": last.then(|| json!({ "id": c.id, "name": c.name })) })))
    }

    /// A customer without any location, or with a single one that is empty, read now. With it: the name of that location.
    async fn empty_customer(&self, c: &Id) -> AreaResult<(EmptyCustomer, String, Option<String>)> {
        let all = self.all_customers(true).await?;
        let x = all.list.iter().find(|x| x.id == c.as_str()).ok_or_else(|| AreaError::not_found("OvrC does not show this customer in your account."))?;
        if let [_, l, ..] = x.locations.as_slice() {
            return Err(AreaError::new(409, "not_empty", "This customer has more than one location, so he is not deleted. Delete the others first. Nothing was sent.").with_detail(json!({ "location": { "id": l.id, "name": l.name } })));
        }
        let mut last = None;
        if let [l] = x.locations.as_slice() {
            if !only_one(x)? {
                return Err(no("OvrC counts more locations of this customer than it shows."));
            }
            let (_, p) = self.empty_location(&Id::new(&l.id)?).await?;
            last = Some(p.name);
        } else if !x.empty {
            return Err(no("OvrC does not say clearly that this customer has no location."));
        }
        if self.jobs().iter().any(|j| j.finish.is_some() && !j.proven && j.customer.as_deref() == Some(c.as_str())) {
            return Err(AreaError::new(409, "not_proven", "The house was not seen on your list yet. Nothing gets deleted until it was. Nothing was sent."));
        }
        Ok((EmptyCustomer(c.clone()), x.name.clone(), last))
    }

    pub(super) async fn delete_customer(&self, t: &Todo, c: &Id, job: Option<&str>, said: Option<String>) -> AreaResult {
        // He went together with his last location.
        if job.is_some_and(|j| self.jobs().iter().any(|x| x.job == j && x.customer_gone)) {
            return Ok(json!({ "sent": false, "done": true, "says": "He is gone already.", "customer": { "id": c.as_str(), "name": null } }));
        }
        let (empty, name, last) = self.empty_customer(c).await?;
        let what = if job.is_some() { "the temporary customer" } else { "the customer" };
        let says = match &last {
            None => format!("Delete {what} \"{name}\"? There is no location left. It cannot be brought back."),
            Some(l) => format!("Delete {what} \"{name}\" with his only location \"{l}\"? There is no device in it. It cannot be brought back."),
        };
        self.asked(t, &said, &name, &says, Vec::new(), job.is_none().then(|| name.clone()))?;
        let _busy = self.begin(c.as_str())?;
        let r = self.prepared(What::DeleteCustomer(empty))?;
        let went = self.send(r).await?;
        let after = self.all_customers(true).await.ok();
        let done = after.map(|a| !a.list.iter().any(|x| x.id == c.as_str()));
        if let (Some(j), Some(true)) = (job, done) {
            self.edit_job(j, |j| j.customer_gone = true)?;
        }
        Ok(told(&went, done, gone(done), json!({ "customer": { "id": c.as_str(), "name": name } })))
    }

    /// The step of tidying up as the change it is. Only what the program made itself is ever deleted from here.
    pub(super) fn cleanup_step(&self, j: &Job, step: &str) -> AreaResult<Todo> {
        let job = Some(j.job.clone());
        let id = |s: &Option<String>, m: &str| s.as_deref().map(Id::new).transpose()?.ok_or_else(|| no(m));
        let made = || if j.temporary { Ok(()) } else { Err(no("The program did not make this one for the takeover, so it does not take it away.")) };
        Ok(match step {
            "device" => Todo::Move { device: id(&j.device, "No Pro device belongs to this takeover.")?, to: None, job },
            "scan" => Todo::Scan { location: if j.proven { id(&j.house().cloned(), "No house was taken over yet.")? } else { return Err(no("No house was taken over yet.")) }, job },
            "location" => {
                made()?;
                Todo::DeleteLocation { location: j.place()?, job }
            }
            "customer" => {
                made()?;
                if !j.location_gone && j.location.is_some() {
                    let gone = self.jobs().iter().any(|x| x.job == j.job && x.location_gone);
                    if !gone {
                        return Err(no("Delete the temporary location first."));
                    }
                }
                Todo::DeleteCustomer { customer: id(&j.customer, "No customer belongs to this takeover.")?, job }
            }
            _ => return Err(AreaError::bad_request("\"do\" is device, scan, location or customer.")),
        })
    }

    /// The flags in the header of a location, read now. A flag that is missing is not known.
    pub(super) async fn flags(&self, l: &Id) -> AreaResult<Flags> {
        let g = self.got(&format!("header:{l}"), 60, true, Call::LocationHeader(l.clone()), Tries::Patient).await?;
        let v = ["item", "location", "data"].iter().find_map(|k| g.v.get(*k).filter(|x| x.is_object())).unwrap_or(&g.v);
        if !v.is_object() {
            return Err(Trouble::new(Kind::Strange).into());
        }
        Ok(Flags { hub: text(v, "hubDeviceId"), online: is(v, "isHubOnline"), scanning: is(v, "isScanning"), running: is(v, "isTakeoverRunning") })
    }
}

pub(super) struct Flags {
    pub hub: Option<String>,
    pub online: Option<bool>,
    pub scanning: Option<bool>,
    pub running: Option<bool>,
}

/// He has this one location and no other. `Err`: the list and the count do not fit together.
fn only_one(c: &house::Customer) -> AreaResult<bool> {
    let n = c.locations.len();
    match c.total {
        Some(t) if t != n as i64 => Err(no("OvrC counts another number of locations for this customer than it shows.")),
        _ => Ok(n == 1),
    }
}

fn gone(done: Option<bool>) -> &'static str {
    match done {
        Some(true) => "Done. It is not on your list any more.",
        Some(false) => "It is still on your list. Look again in a minute.",
        None => "It is not known whether it took: your list could not be read afterwards.",
    }
}
