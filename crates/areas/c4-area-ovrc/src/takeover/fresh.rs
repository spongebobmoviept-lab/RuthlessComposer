//! A controller at the start of its life: is its Director running, switching it on, and is there anything in its project.
//! And the dealer's Control4 accounts as OvrC lists them.
//!
//! **Nothing here clears a project.** `v1/control4/clearproject` is refused at the gate; [`Desk::box_state`] only reads, and
//! shows the question that would be asked. What is missing to open it stands in [`NOT_OPEN`] and in `native/OVRC-RULES.md`, 4.

use super::change::What;
use super::{is, told, Todo};
use crate::control4::{Role, ELSEWHERE};
use crate::house::{is_controller, rows, state, text, Line};
use crate::way::Tries;
use crate::wire::{Call, Id};
use crate::{now, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};

const NOT_OPEN: &str = "The program does not clear a controller through OvrC yet. It does not have to: registering works without it. A connected controller can be cleared with File > Clear Project..., which makes a backup first.";

/// OvrC's word for the state of a Director: is it on, and what that means.
fn director_says(word: Option<&str>) -> (Option<bool>, &'static str) {
    match word {
        Some("connected") => (Some(true), "The Director is running."),
        Some("disabled" | "disconnected") => (Some(false), "The Director is not running."),
        Some("initializing" | "parsing") => (None, "The Director is starting. Look again in half a minute."),
        Some("locked") => (None, "The project is locked right now: somebody works on it, or it is loading. Look again in a minute."),
        Some(_) => (None, "OvrC's word for the state of the Director is new to the program."),
        None => (None, "OvrC does not say whether the Director is running."),
    }
}

impl Desk {
    /// The state of the Director, asked now. For looking again after it was switched on.
    async fn director_now(&self, id: &Id) -> AreaResult<Value> {
        let g = self.got(&format!("director:{id}"), 20, true, Call::Director(id.clone()), Tries::Once).await?;
        let word = text(&g.v["statusInfo"], "director").or_else(|| text(&g.v["data"]["statusInfo"], "director")).map(|w| w.to_ascii_lowercase());
        let (on, says) = director_says(word.as_deref());
        Ok(json!({ "at": g.at, "on": on, "word": word, "says": says }))
    }

    pub(super) async fn director_state(&self, id: &Id, l: &Id) -> AreaResult {
        self.place(l).await?;
        self.director_now(id).await
    }

    pub(super) async fn director_on(&self, t: &Todo, id: &Id, l: &Id, said: Option<String>) -> AreaResult {
        let p = self.place(l).await?;
        let no = |s: &str| AreaError::conflict(format!("{s} Nothing was sent."));
        let d = self.details(id, true).await?;
        if !is_controller(&d.v) || text(&d.v, "locationId").as_deref() != Some(l.as_str()) {
            return Err(no("OvrC does not have this controller in this location."));
        }
        let c = self.look_at(l, id, true).await?;
        let here = json!({ "device": { "id": id.as_str(), "name": c.name }, "location": { "id": p.id, "name": p.name } });
        if c.director.is == Some(true) {
            return Ok(json!({ "sent": false, "done": true, "says": "The Director is running already.", "device": here["device"], "location": here["location"] }));
        }
        if c.line != Line::Online {
            return Err(no("This controller is not online in OvrC, so its Director cannot be switched on now."));
        }
        if c.role == Role::Secondary {
            return Err(no("This is a secondary controller. The Director runs on the main one."));
        }
        let word = self.director_now(id).await.ok();
        if word.as_ref().and_then(|w| w["word"].as_str()).is_some_and(|w| matches!(w, "initializing" | "parsing" | "locked")) {
            return Err(no(director_says(word.as_ref().and_then(|w| w["word"].as_str())).1));
        }
        let says = format!("Switch the Director on, on \"{}\" at {p}? The controller then works as the main one of this house. A project on it is not cleared by this.", c.name);
        let mut warnings = vec!["Not every controller lets OvrC do this: an EA-1 with OS 3.4.3 refused it. If it is refused, nothing has changed. Then start Director on the house's own network, in Tools > System Manager.".to_string()];
        if c.director.is.is_none() {
            warnings.push("OvrC does not say whether the Director is off.".into());
        }
        self.asked(t, &said, &c.name, &says, warnings, None)?;
        let _busy = self.begin(id.as_str())?;
        let r = self.prepared(What::DirectorOn(id.clone()))?;
        let went = self.send(r).await.map_err(|e| match e.code.as_str() {
            "refused" | "not_found" => AreaError { code: "device_cannot".into(), message: "OvrC cannot switch the Director of this controller on: its model or its OS does not have that. On the house's own network, connect to it and start Director in Tools > System Manager, then look again. Nothing was changed, as far as OvrC says.".into(), ..e },
            _ => e,
        })?;
        self.stale(&[&format!("director:{id}"), &format!("detail:{id}"), &format!("controllers:{l}")]);
        // It takes up to some minutes. So "not yet" is no answer to "did it take".
        let after = self.director_now(id).await.ok();
        let done = after.as_ref().and_then(|a| a["on"].as_bool()).filter(|on| *on);
        let says = match (done, went.clear()) {
            (Some(_), _) => "Done. The Director is running.",
            (None, true) => "OvrC took it. The Director can take some minutes to start. Look again until it says running.",
            (None, false) => "It is not known whether it took. Look at the Director again in a minute, before you repeat it.",
        };
        Ok(told(&went, done, says, json!({ "device": here["device"], "location": here["location"], "director": after })))
    }

    /// Is there anything in the project of this controller? Counted by the program itself, on the controller it is connected
    /// to. What OvrC says about it stands beside it and never decides.
    pub(super) async fn box_state(&self, id: &Id, l: &Id) -> AreaResult {
        let p = self.place(l).await?;
        let c = self.look_at(l, id, true).await?;
        // Read anew by `look_at` a moment ago.
        let here = if c.this_one { self.here(false).await } else { None };
        let g = self.details(id, false).await?;
        let ovrc = is(&g.v["c4"], "hasProject").filter(|_| text(&g.v["c4"], "status").as_deref() == Some("OK"));
        let (empty, says) = match &here {
            None => (None, "Connect to this controller in the program, on the house's own network. Only then can the program look itself whether there is a project on it.".to_string()),
            Some(h) if h.rooms + h.devices > 0 => (Some(false), format!("There is a project on it: {} rooms and {} devices.", h.rooms, h.devices)),
            Some(h) if h.agents > 0 => (None, format!("There are no rooms and no devices in it, but {} agents. They can hold something, so the program does not call it empty.", h.agents)),
            Some(_) => (Some(true), "There is nothing in its project: no rooms, no devices, no agents. It is fresh out of the box, or somebody cleared it.".to_string()),
        };
        let why = match &here {
            _ if c.elsewhere() => ELSEWHERE.to_string(),
            _ if c.registered.is != Some(false) => "It is registered, or OvrC does not say clearly whether it is.".into(),
            Some(h) if h.remote => "You are connected to it as a Remote System. This is only for the house's own network.".into(),
            _ if c.role == Role::Secondary => "This is a secondary controller.".into(),
            _ if empty != Some(true) => says.clone(),
            _ => NOT_OPEN.into(),
        };
        // The question that would be asked, so that it can be looked at. No op puts it, and the gate refuses the call.
        let question = (empty == Some(true) && why == NOT_OPEN).then(|| format!("Clear \"{}\" at {p}? The program has looked: there are 0 rooms, 0 devices and 0 agents in its project. What is in it all the same is gone after this, and it cannot be brought back.", c.name));
        Ok(json!({
            "at": now(), "device": { "id": id.as_str(), "name": c.name, "model": c.model, "version": c.version }, "location": { "id": p.id, "name": p.name, "customer": p.customer },
            "connected": c.this_one, "remote": here.as_ref().map(|h| h.remote),
            "director": c.director.told(), "registered": c.registered.told(),
            "ovrc_says": state(ovrc, match ovrc { Some(true) => "There is a project", Some(false) => "There is no project", None => "Not known" }, "OvrC", g.at),
            "counts": here.as_ref().map(|h| json!({ "rooms": h.rooms, "devices": h.devices, "agents": h.agents })),
            "empty": empty, "says": says,
            "clear": { "can": false, "why_not": why, "question": question, "type": question.as_ref().map(|_| c.name.clone()) },
        }))
    }

    // --------------------------------------------------------------- the dealer's accounts

    /// Every Control4 account OvrC lists for the dealer, without his dealer code. To register to one, [`Desk::accounts`] has the
    /// numbers that go with the call: these here may be other ones.
    pub(super) async fn account_list(&self, a: &Args) -> AreaResult {
        let words: Vec<String> = a.str_or("search", "")?.to_lowercase().split_whitespace().map(str::to_string).collect();
        let v = self.ask(Call::Control4Customers, Tries::Patient).await.map_err(|t| self.read_refused(t))?;
        let all = rows(&v, &["items", "customers", "data"])?;
        let mut list: Vec<Value> = all
            .iter()
            .map(|r| {
                json!({
                    "account": text(r, "externalAccountId"), "name": super::accounts::account_name(r), "active": is(r, "active"), "project_type": text(r, "projectType"),
                    "location": { "id": text(r, "locationId"), "name": text(r, "locationName") }, "customer": text(r, "customerId"),
                    "controller": r.get("registeredController").and_then(|c| text(c, "commonName")), "need": r.get("requiredAction").and_then(|n| text(n, "type")),
                })
            })
            .filter(|r| { let t = format!("{} {}", r["name"].as_str().unwrap_or(""), r["location"]["name"].as_str().unwrap_or("")).to_lowercase(); words.iter().all(|w| t.contains(w)) })
            .collect();
        list.sort_by_key(|r| r["name"].as_str().unwrap_or("").to_lowercase());
        Ok(json!({ "at": now(), "of": all.len(), "accounts": list }))
    }
}
