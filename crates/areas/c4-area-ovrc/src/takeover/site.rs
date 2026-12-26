//! On site: is everything ready, the search, what it found, and making the house his.

use super::change::What;
use super::{is, layer, told, top_names, Job, Todo, PRO};
use crate::house::{at_address, kind, mine, name, number, rows, text};
use crate::way::Tries;
use crate::wire::{Call, Id};
use crate::{now, soft, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};

/// How much of a location has to be found, in percent.
const ENOUGH: i64 = 30;
/// OvrC says 20 minutes at most. After this the person is told that it takes longer.
const LONG: u64 = 25 * 60_000;
/// After a search without a clear answer no second one for this long.
const SETTLE: u64 = 2 * 60_000;
/// The same for the finish.
const SETTLE_FINISH: u64 = 10 * 60_000;

/// How much was found, as OvrC's page counts it. `None`: OvrC does not say how many there are.
pub fn share(found: usize, of: Option<i64>) -> Option<i64> {
    let of = of.filter(|n| *n > 0)?;
    Some((found as f64 / of as f64 * 100.0).round() as i64)
}

/// One location of another dealer that the search found.
struct House {
    id: Option<String>,
    name: Option<String>,
    found: usize,
    of: Option<i64>,
    devices: Vec<Value>,
}
impl House {
    fn why_not(&self) -> Option<String> {
        if self.id.is_none() {
            return Some("OvrC gave no number for this location, so it cannot be chosen.".into());
        }
        match share(self.found, self.of) {
            None => Some("OvrC does not say how many devices this location has, so it cannot be chosen.".into()),
            Some(p) if p < ENOUGH => Some(format!("Only {} of {} found. OvrC wants at least 30%. Switch more devices on and search again.", self.found, self.of.unwrap_or(0))),
            _ => None,
        }
    }
    fn told(&self) -> Value {
        let why = self.why_not();
        json!({ "id": self.id, "name": self.name, "found": self.found, "of": self.of, "share": share(self.found, self.of), "can": why.is_none(), "why_not": why, "devices": self.devices })
    }
}

/// What `takeoverstatus` says.
struct Search {
    running: Option<bool>,
    houses: Vec<House>,
    /// How many devices in all. `None`: there is no result yet.
    total: Option<i64>,
    names: Vec<String>,
}
impl Search {
    fn read(v: &Value) -> Search {
        let l = layer(v);
        let found = l.get("found").unwrap_or(&Value::Null);
        let houses = found.get("locations").and_then(Value::as_array).into_iter().flatten().map(|h| {
            let devices: Vec<Value> = h.get("transferredDevices").and_then(Value::as_array).into_iter().flatten().map(|d| json!({ "model": text(d, "model"), "mac": text(d, "macAddress") })).collect();
            House { id: text(h, "locationId").filter(|i| Id::new(i).is_ok()), name: text(h, "locationName"), found: devices.len(), of: number(h, "location1pDeviceCount"), devices }
        });
        Search { running: is(l, "isRunning"), houses: houses.collect(), total: number(found, "deviceTotal"), names: top_names(v) }
    }
    /// There is a result, and nothing is in it.
    fn nothing(&self) -> bool {
        self.total.is_some_and(|t| t == 0 || self.houses.is_empty())
    }
}

/// Is the Pro device where it has to be?
struct Ready {
    device: Option<(Id, String)>,
    /// The first thing that is in the way.
    missing: Option<(&'static str, String)>,
    online: Option<bool>,
    running: Option<bool>,
    /// Where OvrC sees it: the internet address, and the one in the house. Whose house that is only a person knows.
    at: Value,
}

/// [`Ready::at`] in words.
fn network(at: &Value) -> Option<String> {
    let t = |k: &str| at[k].as_str();
    match (t("public"), t("lan")) {
        (Some(a), Some(b)) => Some(format!("OvrC sees it at the internet address {a}, and at {b} in the house.")),
        (Some(a), None) => Some(format!("OvrC sees it at the internet address {a}.")),
        (None, Some(b)) => Some(format!("OvrC sees it at the address {b} in the house.")),
        _ => None,
    }
}

/// It is online: that is all OvrC says. Whether it stands in the right house it does not say.
const ONLINE: &str = "Your Pro device is online. Is it plugged in at the customer's house now?";

impl Desk {
    async fn readiness(&self, j: &Job) -> AreaResult<Ready> {
        let l = j.place()?;
        let f = self.flags(&l).await?;
        let mut r = Ready { device: None, missing: None, online: f.online, running: f.running, at: Value::Null };
        let Some(d) = j.device.as_deref().map(Id::new).transpose()? else {
            r.missing = Some(("device", "There is no Pro device of yours in the temporary location yet.".into()));
            return Ok(r);
        };
        let g = self.device_rows(&l, true).await?;
        let row = rows(&g.v, &["items"])?.iter().find(|x| text(x, "deviceId").as_deref() == Some(d.as_str())).cloned();
        let Some(row) = row else {
            r.missing = Some(("device", "OvrC does not show your Pro device in the temporary location.".into()));
            return Ok(r);
        };
        r.device = Some((d.clone(), name(&row)));
        let (public, lan) = (text(&row, "ipAddress"), at_address(&row));
        if public.is_some() || lan.is_some() {
            r.at = json!({ "public": public, "lan": lan });
        }
        let update = soft(self.details(&d, true).await)?.and_then(|g| is(&g.v, "hasFirmwareUpdate"));
        let missing = if !PRO.contains(&kind(&row).0.as_str()) {
            Some(("device", "This is no Pro device, so it cannot search a house."))
        } else if f.online != Some(true) {
            Some(("plug_in", "Your Pro device is not online yet. Plug it into the customer's network."))
        } else if f.hub.as_deref() != Some(d.as_str()) {
            Some(("plug_in", "OvrC does not use your device as the Pro device of this location yet. Give it some minutes."))
        } else if update == Some(true) {
            Some(("update", "Your Pro device wants an update first. Do it in OvrC, and wait until it is online again."))
        } else if f.running == Some(true) {
            Some(("running", "A search is running already."))
        } else if f.scanning == Some(true) {
            Some(("scanning", "Your Pro device is looking over the network right now. Wait until it is done."))
        } else {
            None
        };
        r.missing = missing.map(|(a, b)| (a, b.to_string()));
        Ok(r)
    }

    pub(super) async fn takeover_ready(&self, a: &Args) -> AreaResult {
        let job = a.opt_str("job")?.map(|j| self.job(j)).transpose()?;
        let (company, certified) = (self.company().await?.is_some(), self.certified().await?);
        let mut out = json!({
            "company": company,
            "company_name": self.company_name().await?,
            "certified": certified,
            "certified_says": match certified {
                Some(true) => "OvrC knows your Control4 certification.",
                Some(false) => super::NO_MAPPING,
                None => "OvrC does not say whether it knows your Control4 certification.",
            },
            "ready": Value::Null, "step": Value::Null, "says": Value::Null, "device": Value::Null, "online": Value::Null, "online_at": Value::Null, "network": Value::Null,
        });
        if let Some(j) = job {
            let r = match &j.location {
                Some(_) => self.readiness(&j).await?,
                None => Ready { device: None, missing: Some(("place", "There is no temporary location yet.".into())), online: None, running: None, at: Value::Null },
            };
            out["ready"] = json!(r.missing.is_none());
            out["step"] = json!(r.missing.as_ref().map_or("ready", |m| m.0));
            out["says"] = json!(r.missing.map_or(ONLINE.to_string(), |m| m.1));
            out["device"] = json!(r.device.map(|(id, n)| json!({ "id": id.as_str(), "name": n })));
            out["online"] = json!(r.online);
            out["network"] = json!(network(&r.at));
            out["online_at"] = r.at;
        }
        Ok(out)
    }

    /// Which customer of his holds this location, read now. `Err`: the list could not be read.
    async fn house_now(&self, l: &str) -> AreaResult<Option<Value>> {
        let all = self.all_customers(true).await?;
        Ok(all.list.iter().find_map(|c| c.locations.iter().find(|x| x.id == l).map(|x| json!({ "customer": { "id": c.id, "name": c.name }, "id": x.id, "name": x.name }))))
    }

    /// The house after the finish. OvrC's page contradicts itself: its text speaks of "the new location created by OvrC", its
    /// link goes to the number that was found. So both are looked for. A location that is new on the list counts as the house
    /// when it is the only new one with the name that was chosen. The others that are new are the second answer.
    async fn house_come(&self, j: &Job) -> AreaResult<(Option<Value>, Vec<Value>)> {
        let Some(id) = j.house() else { return Ok((None, Vec::new())) };
        if let Some(h) = self.house_now(id).await? {
            return Ok((Some(h), Vec::new()));
        }
        if j.had.is_empty() {
            return Ok((None, Vec::new()));
        }
        let all = self.all_customers(false).await?;
        let new: Vec<Value> = all.list.iter().flat_map(|c| c.locations.iter().map(move |x| (c, x))).filter(|(_, x)| !j.had.contains(&x.id)).map(|(c, x)| json!({ "customer": { "id": c.id, "name": c.name }, "id": x.id, "name": x.name })).collect();
        if new.is_empty() {
            return Ok((None, new));
        }
        // The name is not on the disk. After a restart OvrC may still have the result.
        let of = |v: &Value| v.as_array().into_iter().flatten().find(|h| h["id"] == json!(j.chosen)).and_then(|h| h["name"].as_str()).map(str::to_string);
        let mut name = self.engine.takeover.lock().unwrap().found.get(&j.job).and_then(of);
        if name.is_none() {
            let v = soft(self.ask(Call::TakeoverStatus(j.place()?), Tries::Once).await.map_err(Into::into))?;
            name = v.and_then(|v| Search::read(&v).houses.into_iter().find(|h| h.id == j.chosen)?.name);
        }
        let same = |h: &&Value| name.as_deref().is_some_and(|n| h["name"].as_str().is_some_and(|x| x.trim().eq_ignore_ascii_case(n.trim())));
        match new.iter().filter(same).collect::<Vec<_>>().as_slice() {
            [one] => Ok((Some((*one).clone()), Vec::new())),
            _ => Ok((None, new)),
        }
    }

    /// The house is there: from now on the program knows it by the number it has.
    fn house_seen(&self, j: &Job, h: &Value) -> AreaResult<()> {
        let id = h["id"].as_str().map(str::to_string).filter(|id| Some(id) != j.chosen.as_ref());
        if !j.proven || j.landed != id {
            self.edit_job(&j.job, |j| (j.proven, j.landed) = (true, id))?;
        }
        Ok(())
    }

    /// The devices that came into the temporary location since the search was sent. `None`: not known.
    async fn came(&self, j: &Job, l: &Id) -> Option<Vec<Value>> {
        let before = j.before.as_ref()?;
        let g = self.device_rows(l, true).await.ok()?;
        let new = rows(&g.v, &["items"]).ok()?.iter().filter(|d| mine(d)).filter_map(|d| Some((text(d, "deviceId")?, d))).filter(|(id, _)| !before.contains(id) && Some(id) != j.device.as_ref());
        Some(new.map(|(id, d)| json!({ "id": id, "name": name(d), "model": text(d, "model") })).collect())
    }

    pub(super) async fn takeover_state(&self, a: &Args) -> AreaResult {
        let Some(job) = a.opt_str("job")? else {
            let all = soft(self.all_customers(false).await)?;
            let row = |j: &Job| {
                let place = all.as_ref().and_then(|a| a.list.iter().find_map(|c| c.locations.iter().find(|l| Some(&l.id) == j.location.as_ref()).map(|l| json!({ "id": l.id, "name": l.name, "customer": c.name }))));
                json!({ "job": j.job, "at": j.at, "temporary": j.temporary, "place": place, "searched_at": j.search, "finished_at": j.finish, "proven": j.proven, "waits": j.waits() })
            };
            return Ok(json!({ "jobs": self.jobs().iter().map(row).collect::<Vec<_>>() }));
        };
        let j = self.job(job)?;
        self.state_of(&j).await
    }

    /// Where a takeover stands. Read from OvrC, never taken from the note.
    async fn state_of(&self, j: &Job) -> AreaResult {
        let place = match &j.location {
            // The list of a moment ago will do for the names: this is asked every 15 seconds.
            Some(l) => soft(self.place(&Id::new(l)?).await)?.map(|p| json!({ "id": p.id, "name": p.name, "customer": p.customer })),
            None => None,
        };
        let mut out = json!({
            "job": j.job, "at": now(), "temporary": j.temporary, "step": "place", "says": "There is no temporary location yet.", "place": place,
            "device": j.device, "chosen": j.chosen, "running": null, "searched_at": j.search, "slow": false, "found": [], "total": null, "house": null, "new_shape": null,
            "online_at": null, "network": null, "moved": null, "arrived": [],
            "tidy": { "device": j.device_home, "scan": j.scanned, "can_scan": null, "location": j.location_gone, "customer": j.customer_gone },
        });
        if let (Some(_), Some(_)) = (&j.chosen, j.finish) {
            // What the search had found, as long as the program is open. No names go to the disk.
            out["found"] = self.engine.takeover.lock().unwrap().found.get(&j.job).cloned().unwrap_or(json!([]));
            match self.house_come(j).await? {
                (Some(h), _) => {
                    self.house_seen(j, &h)?;
                    // Only a Pro device that is online in the house can look over its network once more.
                    if let Some(id) = h["id"].as_str().and_then(|i| Id::new(i).ok()) {
                        out["tidy"]["can_scan"] = json!(soft(self.flags(&id).await).ok().flatten().and_then(|f| f.online));
                    }
                    set_in(&mut out, "finished", &format!("{} is on your list, under {}.", h["name"].as_str().unwrap_or("The house"), h["customer"]["name"].as_str().unwrap_or("a customer")));
                    // It can land under the customer that was only made for this. Then he stays, and needs his real name.
                    let under = j.temporary && j.customer.is_some() && h["customer"]["id"].as_str() == j.customer.as_deref();
                    out["house"] = h;
                    out["house"]["temporary"] = json!(under);
                }
                (None, new) if new.is_empty() => set_in(&mut out, "finishing", "The house was asked for, but it is not on your list yet. Nothing gets deleted until it is."),
                (None, new) => {
                    let names: Vec<String> = new.iter().map(|h| format!("\"{}\" under {}", h["name"].as_str().unwrap_or(""), h["customer"]["name"].as_str().unwrap_or(""))).collect();
                    set_in(&mut out, "finishing", &format!("The house was asked for, but it is not on your list under its name yet. New on your list since then: {}. Look whether that is it. Nothing gets deleted until the house is there.", names.join(", ")));
                    out["arrived"] = json!(new);
                }
            }
            return Ok(out);
        }
        let Some(l) = &j.location else {
            if j.temporary {
                set_in(&mut out, "place", "It is not known whether the temporary customer was made. Look at your list. If he is there, take his location for this.");
            }
            return Ok(out);
        };
        let l = Id::new(l)?;
        if j.location_gone {
            set_in(&mut out, "over", "The temporary location is gone.");
            return Ok(out);
        }
        let Some(since) = j.search else {
            let r = self.readiness(j).await?;
            out["running"] = json!(r.running);
            out["network"] = json!(network(&r.at));
            out["online_at"] = r.at;
            match r.missing {
                Some((step, says)) => {
                    out["step"] = json!(step);
                    out["says"] = json!(says);
                }
                None => {
                    out["step"] = json!("ready");
                    out["says"] = json!(ONLINE);
                }
            }
            return Ok(out);
        };
        let flags = soft(self.flags(&l).await)?;
        let status = self.ask(Call::TakeoverStatus(l.clone()), Tries::Patient).await;
        let s = match status {
            Ok(v) => Search::read(&v),
            Err(t) if matches!(t.kind, crate::wire::Kind::SignedOut | crate::wire::Kind::NoAnswer) => return Err(t.into()),
            Err(t) => {
                out["running"] = json!(flags.and_then(|f| f.running));
                out["trouble"] = t.numbers();
                set_in(&mut out, "unclear", "OvrC does not answer how far the search is. Nothing is lost by that. Look again in a minute.");
                return Ok(out);
            }
        };
        let running = s.running == Some(true) || flags.as_ref().is_some_and(|f| f.running == Some(true));
        let known = s.running.is_some() || flags.as_ref().is_some_and(|f| f.running.is_some());
        let slow = now().saturating_sub(since) > LONG;
        out["running"] = if running { json!(true) } else if known { json!(false) } else { Value::Null };
        out["slow"] = json!(slow);
        out["total"] = json!(s.total);
        out["found"] = json!(s.houses.iter().map(House::told).collect::<Vec<_>>());
        let came = if running { None } else { self.came(j, &l).await };
        let n = came.as_ref().map_or(0, Vec::len);
        out["moved"] = json!(&came);
        // OvrC's page: the search "will transfer all devices, regardless of location, to this customer and location". When it
        // does not offer a choice, the temporary location has become the house.
        let there = n > 0 && (s.nothing() || s.total.is_none());
        if came.is_some() && there != j.moved {
            self.edit_job(&j.job, |j| j.moved = there)?;
        }
        if running && !j.seen_running {
            self.edit_job(&j.job, |j| j.seen_running = true)?;
        }
        if running {
            set_in(&mut out, "searching", if slow { "It is still searching. That is longer than the 20 minutes OvrC speaks of. The program knows no way to stop it. Leave your Pro device plugged in." } else { "Looking through the house. This can take up to 20 minutes. You can close this window; it goes on." });
        } else if there {
            let p = out["place"].clone();
            let at = format!("{}, {}", p["customer"].as_str().unwrap_or("the temporary customer"), p["name"].as_str().unwrap_or("the temporary location"));
            set_in(&mut out, "moved", &format!("The search has put {} of this house into {at}. There is nothing to choose: that is the house now. Give the customer and the location their real names.", super::devices(n)));
            out["house"] = json!({ "customer": { "id": j.customer, "name": p["customer"] }, "id": l.as_str(), "name": p["name"], "temporary": j.temporary });
        } else if s.nothing() {
            set_in(&mut out, "nothing", "Nothing of another dealer found on this network.");
        } else if s.total.is_some() {
            let best = s.houses.iter().any(|h| h.why_not().is_none());
            let more = if n > 0 { format!(" The search has put {} into your temporary location already.", super::devices(n)) } else { String::new() };
            set_in(&mut out, "found", &(if best { "Choose the location you take over." } else { "No location can be chosen. OvrC wants at least 30% of its devices. Switch more devices on and search again." }.to_string() + &more));
            self.engine.takeover.lock().unwrap().found.insert(j.job.clone(), out["found"].clone());
        } else if !slow && known {
            set_in(&mut out, "searching", if j.search_taken || j.seen_running { "OvrC has no result yet. Look again in a minute." } else { "The answer to the start was lost, and OvrC does not show a search. Look again in a minute." });
        } else {
            set_in(&mut out, "unclear", if slow { "OvrC shows no search and no result. You can search again." } else { "OvrC's answer about the search is new to the program, so it does not know how far it is." });
            out["new_shape"] = json!(s.names);
        }
        Ok(out)
    }

    pub(super) async fn start_search(&self, t: &Todo, job: &str, said: Option<String>) -> AreaResult {
        let j = self.job(job)?;
        if j.finish.is_some() {
            return Err(AreaError::conflict("A house was taken over with this already. Begin a new takeover for another one. Nothing was sent."));
        }
        let l = j.place()?;
        let p = self.place(&l).await?;
        if let Some(at) = j.search {
            // Never a second one before OvrC was asked about the first.
            let v = self.ask(Call::TakeoverStatus(l.clone()), Tries::Patient).await.map_err(AreaError::from)?;
            let s = Search::read(&v);
            if s.running == Some(true) {
                return Err(AreaError::new(409, "running", "The search is running already. Nothing was sent."));
            }
            if s.total.is_none() && now().saturating_sub(at) < if j.search_taken { LONG } else { SETTLE } {
                return Err(AreaError::new(409, "too_early", "A search was sent already, and OvrC has not said how it went. Look again in some minutes. Nothing was sent."));
            }
        }
        let r = self.readiness(&j).await?;
        let device = match (r.missing.clone(), r.device.clone()) {
            (Some((code, says)), _) => return Err(AreaError::new(409, "not_ready", format!("{says} Nothing was sent.")).with_detail(json!({ "step": code }))),
            (None, Some(d)) => d,
            (None, None) => return Err(AreaError::internal("There is no device.")),
        };
        let others = self.device_rows(&l, false).await?;
        let inside: Vec<String> = rows(&others.v, &["items"])?.iter().filter(|x| mine(x)).filter_map(|x| text(x, "deviceId")).collect();
        if inside.iter().any(|x| x != device.0.as_str()) && j.search.is_none() {
            return Err(AreaError::new(409, "not_empty", "There are other devices in this location. For a takeover only your Pro device may be in it. Nothing was sent."));
        }
        let says = format!(
            "Search this house and take its gear from the other dealer? Customer: {}. Your device: {}. OvrC looks for everything another dealer has on this network. How many devices is not known yet. OvrC says it may start moving them during the search. We cannot undo this. The other dealer is told. Make sure the owner asked you to do this.",
            p.customer, device.1
        );
        let mut warnings = vec!["Is this the network of another customer of yours? Then stop: OvrC may take his devices too.".to_string()];
        match self.certified().await? {
            Some(true) => {}
            Some(false) => warnings.push(super::NO_MAPPING.into()),
            None => warnings.push("OvrC does not say whether it knows your Control4 certification.".into()),
        }
        match network(&r.at) {
            Some(n) => warnings.insert(0, format!("Your device is online. {n} Make sure that this is the customer's network and not yours.")),
            None => warnings.insert(0, "OvrC only says that your device is online, not where. Make sure that it is plugged in at the customer's house.".into()),
        }
        if !self.engine.way.worked("PUT", "v1/devices/takeover") {
            warnings.push(super::first_time(GO_ON));
        }
        if j.search.is_some() {
            warnings.push("You searched with this before. This starts a new search.".into());
        }
        self.asked(t, &said, &p.customer, &says, warnings, Some(p.customer.clone()))?;
        let _busy = self.begin(l.as_str())?;
        let ready = self.prepared(What::Search { device: device.0, location: l.clone() })?;
        // On the disk before it goes out. After a crash the program asks OvrC, and sends nothing.
        // What an earlier search of this job brought stays counted as new.
        let before = j.before.clone().unwrap_or(inside);
        self.edit_job(job, |j| (j.search, j.search_taken, j.seen_running, j.before) = (Some(now()), false, false, Some(before)))?;
        self.engine.takeover.lock().unwrap().found.remove(job);
        let went = match self.send(ready).await {
            Ok(w) => w,
            Err(e) => {
                self.edit_job(job, |x| (x.search, x.search_taken, x.seen_running, x.before) = (j.search, j.search_taken, j.seen_running, j.before.clone()))?;
                return Err(e);
            }
        };
        if went.clear() {
            self.edit_job(job, |j| j.search_taken = true)?;
        }
        self.stale(&[&format!("header:{l}")]);
        let state = match self.job(job) {
            Ok(j) => self.state_of(&j).await.ok(),
            Err(_) => None,
        };
        let running = state.as_ref().is_some_and(|s| s["running"] == true);
        // Started is what is proven here. What it moves, only the end shows.
        let done = running.then_some(true);
        let moved = state.as_ref().is_some_and(|s| s["step"] == "moved");
        let says = match (running, went.clear()) {
            _ if moved => "The search is over already, and OvrC has moved the gear.",
            (true, _) => "The search is running. This can take up to 20 minutes.",
            (false, true) => "OvrC took it, but does not show the search yet. Look again in a minute. It is not sent a second time by itself.",
            (false, false) => "It is not known whether it took: OvrC did not answer clearly, and shows no search yet. Look again in a minute. It is not sent a second time by itself.",
        };
        Ok(told(&went, done, says, json!({ "job": job, "state": state })))
    }

    pub(super) async fn take_house(&self, t: &Todo, job: &str, chosen: &Id, said: Option<String>) -> AreaResult {
        let j = self.job(job)?;
        let l = j.place()?;
        let p = self.place(&l).await?;
        if j.search.is_none() {
            return Err(AreaError::conflict("Search the house first. Nothing was sent."));
        }
        if chosen == &l {
            return Err(AreaError::bad_request("This is the temporary location itself."));
        }
        if j.finish.is_some() && j.chosen.as_deref() == Some(chosen.as_str()) {
            // Also under a new number: it is never asked for a second time when it came.
            if let (Some(h), _) = self.house_come(&j).await? {
                self.house_seen(&j, &h)?;
                return Ok(json!({ "sent": false, "done": true, "job": job, "house": h, "says": "This house is on your list already." }));
            }
        }
        if self.house_now(chosen.as_str()).await?.is_some() {
            return Err(AreaError::new(409, "yours", "This location is on your list already, so there is nothing to take over. Nothing was sent."));
        }
        if j.proven {
            return Err(AreaError::conflict("A house was taken over with this already. Begin a new takeover for another one. Nothing was sent."));
        }
        if j.finish.is_some_and(|at| now().saturating_sub(at) < SETTLE_FINISH) {
            return Err(AreaError::new(409, "too_early", "This was sent already, and the house is not on your list yet. Look again in some minutes. Nothing was sent a second time."));
        }
        let s = Search::read(&self.ask(Call::TakeoverStatus(l.clone()), Tries::Patient).await.map_err(AreaError::from)?);
        let flags = self.flags(&l).await?;
        if s.running == Some(true) || flags.running == Some(true) {
            return Err(AreaError::new(409, "running", "The search is still running. Wait until it is over. Nothing was sent."));
        }
        let h = s.houses.iter().find(|h| h.id.as_deref() == Some(chosen.as_str())).ok_or_else(|| AreaError::not_found("The search did not find this location, or OvrC does not have the result any more. Nothing was sent."))?;
        if let Some(why) = h.why_not() {
            return Err(AreaError::new(409, "too_few", format!("{why} Nothing was sent.")).with_detail(h.told()));
        }
        let of = h.of.unwrap_or(0);
        let n = h.name.clone().unwrap_or_else(|| "a location without a name".into());
        let says = format!(
            "Make {n} yours? Location: {n}. Your customer for now: {}. Devices: {} found of {of}. All {of} should come over. The other dealer loses it and is told. We cannot undo this.",
            p.customer, h.found
        );
        let mut warnings = vec!["Afterwards it looks whether the house is on your list, and tells you what it finds.".to_string()];
        if !self.engine.way.worked("PUT", "v1/locations/takeoverfinish") {
            warnings.push(super::first_time(GO_ON));
        }
        if j.finish.is_some() {
            warnings.push("This was sent before, and the house did not come to your list.".into());
        }
        // Without a name there is nothing to type but this.
        let word = h.name.clone().unwrap_or_else(|| "TAKEOVER".into());
        self.asked(t, &said, &n, &says, warnings, Some(word))?;
        let _busy = self.begin(l.as_str())?;
        let ready = self.prepared(What::Finish { temporary: l.clone(), from: chosen.clone() })?;
        self.engine.takeover.lock().unwrap().found.insert(job.into(), json!([h.told()]));
        // Asked for once more: what came since the first time stays new.
        let again = j.finish.is_some() && j.chosen.as_deref() == Some(chosen.as_str()) && !j.had.is_empty();
        let had: Vec<String> = if again { j.had.clone() } else { self.all_customers(false).await?.list.iter().flat_map(|c| c.locations.iter().map(|l| l.id.clone())).collect() };
        self.edit_job(job, |j| (j.chosen, j.finish, j.had) = (Some(chosen.to_string()), Some(now()), had))?;
        let went = match self.send(ready).await {
            Ok(w) => w,
            Err(e) => {
                self.edit_job(job, |x| (x.chosen, x.finish) = (j.chosen.clone(), j.finish))?;
                return Err(e);
            }
        };
        self.stale(&[&format!("header:{l}"), &format!("devices:{l}"), &format!("devices:{chosen}"), &format!("account:{chosen}")]);
        let sent = self.job(job)?;
        let house = self.house_come(&sent).await.map(|h| h.0);
        let mut more = json!({ "job": job, "house": null, "devices": null, "expected": of, "needs": null });
        let (done, says) = match house {
            Ok(Some(mut h)) => {
                self.house_seen(&sent, &h)?;
                let at = h["id"].as_str().and_then(|i| Id::new(i).ok()).unwrap_or_else(|| chosen.clone());
                let list = self.device_rows(&at, true).await.ok();
                let count = list.and_then(|g| Some(rows(&g.v, &["items"]).ok()?.iter().filter(|d| mine(d)).count()));
                more["devices"] = json!(count);
                more["needs"] = self.needs_of(&at).await.unwrap_or(Value::Null);
                let with = count.map_or(String::new(), |c| format!(", with {}", super::devices(c)));
                let says = format!("Done. {n} is on your list, under {}{with}.", h["customer"]["name"].as_str().unwrap_or("a customer"));
                h["temporary"] = json!(j.temporary && j.customer.is_some() && h["customer"]["id"].as_str() == j.customer.as_deref());
                more["house"] = h.take();
                (Some(true), says)
            }
            Ok(None) if went.clear() => (Some(false), "OvrC said yes, but I don't see the house on your list yet. Nothing gets deleted until I do.".to_string()),
            Ok(None) => (Some(false), "It is not known whether it took: OvrC did not answer clearly, and the house is not on your list yet. It is not sent again by itself. Look again in some minutes.".to_string()),
            Err(_) => (None, "It is not known whether it took: your list could not be read afterwards. It is not sent again by itself.".to_string()),
        };
        Ok(told(&went, done, says, more))
    }
}

/// What a person does when one of the two steps does not work here. All of it lies at OvrC, so its page can go on with it.
const GO_ON: &str = "go on on OvrC's own site, in the temporary location. What was done here is there too.";

fn set_in(out: &mut Value, step: &str, says: &str) {
    out["step"] = json!(step);
    out["says"] = json!(says);
}
