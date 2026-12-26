//! The Control4 side: what an account still wants, taking a controller off its account, and handing the account to the
//! homeowner.

use super::change::{resolve, What};
use super::{is, layer, tidy, told, top_names, Todo};
use crate::house::{rows, text, Line};
use crate::way::Tries;
use crate::wire::{Call, Id};
use crate::{now, soft, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};

/// What a need belongs to.
#[derive(Clone, Debug, PartialEq)]
pub enum At {
    Location(Id),
    /// `externalAccountId`.
    Account(String),
}

/// The four needs that OvrC puts right by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    LinkAccount,
    LinkLocation,
    DealerOfRecord,
    TransferController,
}
impl Fix {
    const ALL: [Fix; 4] = [Fix::LinkAccount, Fix::LinkLocation, Fix::DealerOfRecord, Fix::TransferController];
    pub fn key(self) -> &'static str {
        match self {
            Fix::LinkAccount => "LINK_ACCOUNT_TO_LOCATION",
            Fix::LinkLocation => "LINK_LOCATION_TO_ACCOUNT",
            Fix::DealerOfRecord => "DEALER_OF_RECORD_CHANGE",
            Fix::TransferController => "TRANSFER_CONTROLLER_TO_LOCATION",
        }
    }
    fn of(s: &str) -> Option<Fix> {
        Fix::ALL.into_iter().find(|f| f.key() == s)
    }
    /// The word OvrC wants typed.
    fn word(self) -> Option<&'static str> {
        match self {
            Fix::DealerOfRecord => Some("RESOLVE"),
            Fix::TransferController => Some("TRANSFER"),
            _ => None,
        }
    }
    /// These two only go by the location.
    fn needs_location(self) -> bool {
        matches!(self, Fix::LinkLocation | Fix::DealerOfRecord)
    }
}

/// A need in plain words, and the op that helps. `None`: nothing here does.
fn plain(kind: &str) -> (&'static str, Option<&'static str>) {
    match kind {
        "LINK_ACCOUNT_TO_LOCATION" => ("This Control4 account is not tied to a location yet.", Some("account_resolve")),
        "LINK_LOCATION_TO_ACCOUNT" => ("This location is not tied to its Control4 account yet.", Some("account_resolve")),
        "DEALER_OF_RECORD_CHANGE" => ("Control4 still has another dealer for it.", Some("account_resolve")),
        "TRANSFER_CONTROLLER_TO_LOCATION" => ("The controller is in the wrong location of yours.", Some("account_resolve")),
        "REDUCE_NUMBER_OF_DIRECTORS" => ("There is more than one main controller in this location. Unregister or move the extra ones.", Some("device_move")),
        "TAKEOVER" => ("It belongs to another dealer. Take the system over, on site.", Some("takeover_advice")),
        "TAKEOVER_OR_DEALER_OF_RECORD_CHANGE" => ("It belongs to another dealer. Take the system over, or let the customer choose you himself.", Some("takeover_advice")),
        "CONTROLLER_UPGRADE_THROUGH_OVRC" | "CONTROLLER_UPGRADE_THROUGH_COMPOSER" => ("The software of the controller is too old. Update it first.", None),
        "ACCOUNT_INACTIVE" => ("The Control4 account is switched off. Switching it on is not built yet.", None),
        "CONTROLLER_OFFLINE" => ("The controller is offline.", None),
        "CONTROLLER_INCOMPATIBLE_HARDWARE" => ("This controller is too old for it.", None),
        "PARTNER_NEED_CERTIFICATION" => ("Control4 wants a certification of yours first.", None),
        k if k.starts_with("CLAIM_") => ("The controller is not in OvrC yet. Add it by hand.", Some("hub_claim")),
        k if k.starts_with("REGISTER_") => ("The controller is not registered yet.", Some("register_check")),
        "UNKNOWN" => ("OvrC says that something is to do, but not what.", None),
        _ => ("This is new to the program. OvrC's own words stand beside it.", None),
    }
}

/// `requiredAction`, wherever it stands. `Err`: the answer has neither this field nor anything like it.
fn need_in(v: &Value) -> Result<Option<&Value>, ()> {
    let l = layer(v);
    if let Some(n) = l.get("requiredAction") {
        return Ok(Some(n).filter(|n| text(n, "type").is_some()));
    }
    if text(l, "type").is_some() {
        return Ok(Some(l));
    }
    // Nothing but the envelope: there is nothing to do.
    if l.is_null() || l.as_object().is_some_and(|m| m.keys().all(|k| k == "message")) { Ok(None) } else { Err(()) }
}

/// What a need says about both sides: names and numbers that a sentence can use. Whatever else OvrC puts there stays here,
/// because this answer goes to an AI too.
fn sides(d: &Value) -> Value {
    let mut out = json!({});
    for a in ["", "current", "target"] {
        for b in ["CustomerName", "CustomerId", "LocationName", "LocationId"] {
            let k = if a.is_empty() { format!("{}{}", b[..1].to_lowercase(), &b[1..]) } else { format!("{a}{b}") };
            if let Some(s) = text(d, &k) {
                out[k] = json!(s);
            }
        }
    }
    if let Some(c) = d.get("controller").filter(|c| c.is_object()) {
        out["controller"] = json!({ "name": text(c, "name"), "deviceId": text(c, "deviceId") });
    }
    out
}

/// What OvrC says about a location and its Control4 account, as its page explains it: is it good, and in words.
fn tied(state: &str) -> (Option<bool>, &'static str) {
    match state {
        "LOCATION_MAPPED" => (Some(true), "The location and its Control4 account are tied together."),
        "ACCOUNT_MAPPED" => (Some(false), "The controller is registered, but its Control4 account is tied to another location in OvrC."),
        "NO_CONTROL4_ACCOUNT" => (Some(false), "The controller is registered, but OvrC cannot find the Control4 account it is registered to."),
        "DEALER_MISMATCH" => (Some(false), "Control4 has another dealer for the account of this controller. After a takeover that is usual until you are its dealer there too."),
        "ELIGIBLE" => (Some(false), "The controller is registered. The location and its Control4 account are not tied together yet, and can be."),
        "PARTNER_NOT_MAPPED" => (Some(false), "OvrC does not know your Control4 dealer sign-in yet."),
        "DIRECTOR_OFFLINE" => (None, "The main controller is offline, so OvrC cannot say."),
        "MISSING_DIRECTOR" => (Some(false), "There is no main controller in this location."),
        "MULTIPLE_DIRECTORS" => (Some(false), "There is more than one main controller in this location."),
        "UNSUPPORTED_DIRECTOR" => (Some(false), "The main controller in this location does not work with a Control4 account."),
        "DIRECTOR_UNREGISTERED" => (Some(false), "The main controller is not registered."),
        _ => (None, "OvrC's word for this is new to the program."),
    }
}

fn need_told(n: &Value) -> Value {
    let kind = text(n, "type").unwrap_or_default();
    let (says, op) = plain(&kind);
    let fix = Fix::of(&kind);
    json!({
        "type": kind, "says": says, "op": op, "typed": fix.and_then(Fix::word), "only_by_location": fix.is_some_and(Fix::needs_location),
        "title": text(n, "title"), "ovrc_says": text(n, "description").or_else(|| text(n, "summary")), "info": text(n, "info"), "data": n.get("data").filter(|d| d.is_object()).map(sides),
    })
}

pub fn resolve_from(a: &Args) -> AreaResult<Todo> {
    let kind = Fix::of(a.str("type")?).ok_or_else(|| AreaError::bad_request("OvrC does not put this kind right by itself. Look at account_needs for what helps."))?;
    let at = match (a.opt_str("location")?, a.opt_str("account")?) {
        (Some(l), _) => At::Location(Id::new(l)?),
        (None, Some(x)) => At::Account(x.trim().to_string()),
        _ => return Err(AreaError::bad_request("\"location\" or \"account\" is missing.")),
    };
    if kind.needs_location() && !matches!(at, At::Location(_)) {
        return Err(AreaError::bad_request("This kind needs the location."));
    }
    Ok(Todo::Resolve { at, kind })
}

pub fn hand_off_from(a: &Args) -> AreaResult<Todo> {
    let preselect = a.opt_str("preselect")?.map(str::to_string);
    if preselect.as_deref().is_some_and(|p| p != "C4-ASSIST" && p != "C4-ASSIST-PREMIUM") {
        return Err(AreaError::bad_request("\"preselect\" is C4-ASSIST or C4-ASSIST-PREMIUM."));
    }
    Ok(Todo::HandOff { location: Id::new(a.str("location")?)?, email: tidy::email(a.str("email")?)?, no_assist: a.bool_or("no_assist", false)?, preselect })
}

/// The state of a hand-off.
struct HandOff {
    status: Option<String>,
    kind: Option<String>,
    ready: Option<bool>,
    names: Vec<String>,
    /// OvrC's word for what is in the way, and what it says about it.
    reason: Option<String>,
    message: Option<String>,
    /// The location belongs to another dealer.
    shared: bool,
}
impl HandOff {
    fn is(&self, s: &str) -> bool {
        self.status.as_deref() == Some(s)
    }
    fn can(&self) -> Vec<&'static str> {
        if self.shared {
            return vec![];
        }
        match self.status.as_deref() {
            Some("NOT_SENT") if self.ready != Some(false) => vec!["send"],
            Some("PENDING" | "EXPIRED") => vec!["cancel"],
            _ => vec![],
        }
    }
    /// What is in the way, and what to do about it. `own`: with OvrC's own words, which can name things in the house. An
    /// error goes into the log, so it does without them.
    fn why(&self, own: bool) -> Option<String> {
        let own = || self.message.as_ref().filter(|_| own).map(|m| m.chars().take(300).collect::<String>());
        let s = match self.reason.as_deref()? {
            "multiple_primaries" => "There is more than one main controller in this location. Every main controller needs a location of its own: move the extra ones.",
            "cloud_device_not_connected" => "The registered controller is not connected. Look at its power and its internet.",
            "cloud_device_director_locked" => "The project is locked: it is loading or being updated. Wait until that is over.",
            "cloud_device_mismatch" => "The controller and its Control4 account do not agree about the registration. Unregister it, then register it again.",
            "no_project" => "There is no project on the controller yet. Load one first.",
            "not_registered" => "The controller is not registered. Register it first.",
            "firmware_not_eligible_prod" | "firmware_not_eligible_latest_only" => "The controller needs an update of its OS first.",
            "firmware_restricted" => return Some(own().unwrap_or_else(|| "Something in the project keeps the controller from the newest OS.".into()) + " Update the project first."),
            "project_item_outdated" => return Some(own().unwrap_or_else(|| "Something in the project is too old for this controller.".into()) + " Update it in the project first."),
            r => return Some(own().unwrap_or_else(|| format!("OvrC's word for the reason is new to the program: {}.", r.chars().take(60).collect::<String>()))),
        };
        Some(s.into())
    }
    fn says(&self) -> String {
        self.words(true)
    }
    fn words(&self, own: bool) -> String {
        if self.shared {
            return crate::control4::SHARED.into();
        }
        let s = match self.status.as_deref() {
            Some("NOT_SENT") if self.ready == Some(false) => return format!("Not handed over yet, and OvrC says that it is not ready for that. {}", self.why(own).unwrap_or_else(|| "It gives no reason.".into())),
            Some("NOT_SENT") => "Not handed over yet.",
            Some("PENDING") => "He is invited and has not answered. To invite him again, withdraw this invitation first.",
            Some("EXPIRED") => "The invitation ran out. Withdraw it, then send a new one.",
            Some("COMPLETE") => "He has his account. There is nothing to do.",
            Some(_) => "OvrC's word for this is new to the program.",
            None => "OvrC does not say whether it was handed over.",
        };
        match self.why(own) {
            Some(w) if self.ready == Some(false) => format!("{s} {w}"),
            _ => s.into(),
        }
    }
    fn told(&self) -> Value {
        json!({ "status": self.status, "kind": self.kind, "ready": self.ready, "reason": self.reason, "can": self.can(), "says": self.says(), "fields": if self.status.is_none() { json!(self.names) } else { Value::Null } })
    }
}

impl Desk {
    // --------------------------------------------------------------- what an account wants

    /// The need, a name for it, the kind of project, and the location that stands beside an account.
    async fn need_at(&self, at: &At) -> AreaResult<(Option<Value>, String, Option<String>, Option<Id>)> {
        match at {
            At::Location(l) => {
                let v = self.ask(Call::Needs(l.clone()), Tries::Patient).await.map_err(|t| self.read_refused(t))?;
                let n = need_in(&v).map_err(|_| AreaError::new(502, "strange_answer", "OvrC's answer about what Control4 wants is new to the program.").with_detail(json!({ "answer": top_names(&v) })))?;
                Ok((n.cloned(), self.place(l).await?.to_string(), None, Some(l.clone())))
            }
            At::Account(x) => {
                let v = self.ask(Call::Control4Customers, Tries::Patient).await.map_err(|t| self.read_refused(t))?;
                let row = rows(&v, &["items", "customers", "data"])?.iter().find(|r| text(r, "externalAccountId").as_deref() == Some(x)).cloned().ok_or_else(|| AreaError::not_found("OvrC does not list this Control4 account any more."))?;
                let n = row.get("requiredAction").filter(|n| text(n, "type").is_some()).cloned();
                Ok((n, account_name(&row), text(&row, "projectType"), text(&row, "locationId").and_then(|l| Id::new(&l).ok())))
            }
        }
    }

    /// The need of one location, for the proof after a takeover.
    pub(super) async fn needs_of(&self, l: &Id) -> AreaResult {
        let (n, ..) = self.need_at(&At::Location(l.clone())).await?;
        Ok(json!(n.iter().map(need_told).collect::<Vec<_>>()))
    }

    pub(super) async fn account_needs(&self, a: &Args) -> AreaResult {
        if let Some(l) = a.opt_str("location")? {
            let l = Id::new(l)?;
            let p = self.place(&l).await?;
            let (n, ..) = self.need_at(&At::Location(l.clone())).await?;
            let state = soft(self.ask(Call::AccountState(l.clone()), Tries::Once).await.map_err(Into::into))?.and_then(|v| text(layer(&v), "state"));
            let (tied_ok, tied_says) = state.as_deref().map(tied).map_or((None, None), |(ok, s)| (ok, Some(s)));
            let needs: Vec<Value> = n.iter().map(need_told).collect();
            let says = if needs.is_empty() { "Control4 wants nothing more for this location." } else { "Something is still to do for Control4." };
            return Ok(json!({ "at": now(), "location": { "id": p.id, "name": p.name, "customer": p.customer }, "needs": needs, "tied": state, "tied_ok": tied_ok, "tied_says": tied_says, "says": says }));
        }
        let v = self.ask(Call::Control4Customers, Tries::Patient).await.map_err(|t| self.read_refused(t))?;
        let all = rows(&v, &["items", "customers", "data"])?;
        let list: Vec<Value> = all
            .iter()
            .filter_map(|r| {
                let n = r.get("requiredAction").filter(|n| text(n, "type").is_some())?;
                Some(json!({
                    "account": text(r, "externalAccountId"), "name": account_name(r), "active": is(r, "active"), "project_type": text(r, "projectType"),
                    "location": { "id": text(r, "locationId"), "name": text(r, "locationName") }, "customer": text(r, "customerId"), "need": need_told(n),
                }))
            })
            .collect();
        let says = if list.is_empty() { "Control4 wants nothing more for any of your accounts.".to_string() } else { format!("Something is still to do for {} of {} Control4 accounts.", list.len(), all.len()) };
        Ok(json!({ "at": now(), "accounts": all.len(), "needs": list, "says": says }))
    }

    pub(super) async fn resolve(&self, t: &Todo, at: &At, kind: Fix, said: Option<String>) -> AreaResult {
        let (n, name, project, location) = self.need_at(at).await?;
        self.refuse_shared(location.as_ref(), None, said.is_some()).await?;
        let n = n.filter(|n| text(n, "type").as_deref() == Some(kind.key())).ok_or_else(|| AreaError::new(409, "not_wanted", "OvrC does not want this any more. Look again. Nothing was sent."))?;
        let project = match (at, project) {
            (At::Location(_), _) => String::new(),
            (At::Account(_), Some(p)) => p,
            (At::Account(_), None) => return Err(AreaError::conflict("OvrC does not say what kind of project this account has. Do it from the location. Nothing was sent.")),
        };
        let d = n.get("data").unwrap_or(&Value::Null);
        let mut warnings = Vec::new();
        let says = match kind {
            Fix::LinkAccount => match (text(d, "customerName"), text(d, "locationName")) {
                (Some(c), Some(l)) => format!("Tie the Control4 account of {name} to the location {c}, {l}?"),
                _ => {
                    warnings.push("OvrC does not say which location that is. Look at it on OvrC's own site when you are not sure.".to_string());
                    format!("Tie the Control4 account of {name} to the location OvrC has for it?")
                }
            },
            Fix::LinkLocation => format!("Tie {name} to its Control4 account?"),
            Fix::DealerOfRecord => format!("Tell Control4 that you are the dealer of {name} now? The dealer Control4 has for it loses it."),
            Fix::TransferController => {
                let side = |s: &str| Some(format!("{}, {}", text(d, &format!("{s}CustomerName"))?, text(d, &format!("{s}LocationName"))?));
                let c = d.get("controller").and_then(|c| text(c, "name")).unwrap_or_else(|| "The controller".into());
                match (side("current"), side("target")) {
                    (Some(a), Some(b)) => format!("Move the controller \"{c}\" from {a} to {b}?"),
                    _ => return Err(AreaError::new(409, "unclear", "OvrC does not say from which location to which, so the program does not do it. Nothing was sent.").with_detail(json!({ "answer": top_names(&n) }))),
                }
            }
        };
        let call = match at {
            At::Location(l) => format!("v1/locations/{l}/account/required-action"),
            At::Account(x) => format!("v1/control4/customers/{x}/required-action"),
        };
        if !self.engine.way.worked("POST", &call) {
            warnings.push(super::first_time("do it on OvrC's own site."));
        }
        self.asked(t, &said, &name, &says, warnings, kind.word().map(str::to_string))?;
        let busy = match at {
            At::Location(l) => l.to_string(),
            At::Account(x) => x.clone(),
        };
        let _busy = self.begin(&busy)?;
        let r = self.prepared(resolve(at, project, kind)?)?;
        let went = self.send(r).await?;
        if let At::Location(l) = at {
            self.stale(&[&format!("account:{l}"), &format!("controllers:{l}")]);
        }
        let (done, next) = match self.need_at(at).await {
            Ok((n, ..)) => (Some(n.as_ref().and_then(|n| text(n, "type")).as_deref() != Some(kind.key())), n.as_ref().map(need_told)),
            Err(_) => (None, None),
        };
        let says = match (done, &next) {
            (Some(true), None) => "Done. Control4 wants nothing more here.",
            (Some(true), Some(_)) => "Done. There is something else to do now.",
            (Some(false), _) => "OvrC still says that this is to do. Look again in some minutes.",
            (None, _) => "It is not known whether it took: OvrC did not answer afterwards.",
        };
        Ok(told(&went, done, says, json!({ "need": next })))
    }

    // --------------------------------------------------------------- off its account

    pub(super) async fn unregister(&self, t: &Todo, id: &Id, l: &Id, said: Option<String>) -> AreaResult {
        let p = self.place(l).await?;
        let c = self.look_at(l, id, true).await?;
        let no = |s: &str| Err(AreaError::conflict(format!("{s} Nothing was sent.")));
        if !c.listed {
            return no("OvrC does not have this controller in this location.");
        }
        // It is not OvrC's to end: section 9 of the rules.
        if c.elsewhere() {
            return Err(AreaError::new(409, "not_via_ovrc", format!("{} Nothing was sent.", crate::control4::ELSEWHERE)));
        }
        if c.registered.is.is_none() {
            return no("OvrC does not say clearly whether this controller is registered. Look again in some minutes.");
        }
        if c.registered.is == Some(false) {
            return no("This controller is not registered.");
        }
        if c.line != Line::Online {
            return no("This controller is not online in OvrC, so it cannot be unregistered now.");
        }
        if matches!(text(&c.account, "inviteStatus").as_deref(), Some("PENDING" | "EXPIRED")) {
            return Err(AreaError::new(409, "invited", "An invitation to the homeowner is still open. Withdraw it first. Nothing was sent."));
        }
        let says = format!("Take \"{}\" at {p} off its Control4 account? Remote access stops for everybody until it is registered again: for you, and for the customer's app when he is not at home. At home everything goes on working. The programming stays on the controller.", c.name);
        let mut warnings = Vec::new();
        if c.remote {
            warnings.push("You are connected to this controller as a Remote System. That connection ends too.".into());
        }
        if text(&c.account, "inviteStatus").as_deref() == Some("COMPLETE") {
            warnings.push("The homeowner has this account. He loses his remote access too.".into());
        }
        if c.project.is == Some(false) {
            // Nothing is on it that a backup could keep.
        } else if !c.this_one {
            warnings.push("The program is not connected to this controller, so it cannot say whether there is a fresh backup. The project is not touched, but a backup is always good to have.".into());
        } else if self.fresh_backup().await.ok().flatten().is_none() {
            warnings.push("There is no backup of this controller from the last hour. You can make one first: Tools > Backup and Restore.".into());
        }
        self.asked(t, &said, &c.name, &says, warnings, Some(c.name.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let r = self.prepared(What::Unregister(id.clone()))?;
        let went = self.send(r).await?;
        // What was registered before does not count any more, for the next registration.
        self.engine.registered.lock().unwrap().remove(id.as_str());
        self.stale(&[&format!("controllers:{l}"), &format!("account:{l}"), &format!("detail:{id}"), "accounts"]);
        let done = self.look_at(l, id, true).await.ok().and_then(|c| c.registered.is).map(|r| !r);
        let says = match done {
            Some(true) => "Done. The controller is not registered any more.",
            Some(false) => "The account still says registered. Look again in some minutes.",
            None => "It is not known whether it took: OvrC does not say clearly whether the controller is registered.",
        };
        Ok(told(&went, done, says, json!({ "device": { "id": id.as_str(), "name": c.name }, "location": { "id": p.id, "name": p.name } })))
    }

    // --------------------------------------------------------------- handing the account over

    async fn hand_off_now(&self, l: &Id) -> AreaResult<HandOff> {
        let v = self.ask(Call::HandoffState(l.clone()), Tries::Patient).await.map_err(|t| self.read_refused(t))?;
        let x = layer(&v);
        let shared = self.all_customers(false).await?.list.iter().any(|c| c.shared && c.locations.iter().any(|y| y.id == l.as_str()));
        Ok(HandOff { status: text(x, "inviteStatus"), kind: text(x, "inviteType"), ready: is(x, "readyForHandoff"), reason: text(x, "reason"), message: text(x, "message"), shared, names: top_names(&v) })
    }

    pub(super) async fn handoff_state(&self, l: Id) -> AreaResult {
        let p = self.place(&l).await?;
        let h = self.hand_off_now(&l).await?;
        let mut v = h.told();
        v["location"] = json!({ "id": p.id, "name": p.name, "customer": p.customer });
        // Where the invitation went, when the account of the location says it.
        v["email"] = Value::Null;
        if h.status.as_deref().is_some_and(|s| s != "NOT_SENT") {
            let g = soft(self.got(&format!("account:{l}"), crate::house::DEVICE_TTL, false, Call::Account(l.clone()), Tries::Patient).await)?;
            v["email"] = json!(g.and_then(|g| text(&g.v["account"]["inviteInfo"], "invitedEmail")));
        }
        // His own, so that nobody types it again.
        v["customer_email"] = json!(self.all_customers(false).await?.list.iter().find(|c| c.locations.iter().any(|x| x.id == l.as_str())).and_then(|c| text(&c.card, "email")));
        Ok(v)
    }

    pub(super) async fn hand_off(&self, t: &Todo, l: &Id, email: &str, no_assist: bool, preselect: Option<&str>, said: Option<String>) -> AreaResult {
        let p = self.place(l).await?;
        let h = self.hand_off_now(l).await?;
        if !h.can().contains(&"send") {
            return Err(AreaError::new(409, "cannot_send", format!("{} Nothing was sent.", h.words(false))).with_detail(h.told()));
        }
        let me = self.got("me", 1800, false, Call::Me, Tries::Patient).await?;
        if text(layer(&me.v), "email").is_some_and(|m| m.eq_ignore_ascii_case(email)) {
            return Err(AreaError::bad_request("This is your own address. The homeowner needs his own."));
        }
        let says = format!("Send the invitation for {p} to {email}? The customer gets a mail from Control4. In it he takes over his account and chooses his own password.");
        let mut warnings = Vec::new();
        if no_assist {
            warnings.push("Assist is left out of the invitation.".into());
        }
        if let Some(p) = preselect {
            warnings.push(format!("{} is already ticked for him in the invitation. A plan can cost him money.", if p == "C4-ASSIST" { "The plan Assist" } else { "The plan Assist Premium" }));
        }
        if h.ready.is_none() {
            warnings.push("OvrC does not say whether this location is ready for it.".into());
        }
        // OvrC's page wants nothing typed here, and the invitation can be withdrawn: the address stands in the question.
        self.asked(t, &said, &p.customer, &says, warnings, None)?;
        let _busy = self.begin(l.as_str())?;
        let r = self.prepared(What::HandOff { location: l.clone(), email: email.into(), no_assist, preselect: preselect.map(str::to_string) })?;
        let went = self.send(r).await?;
        self.stale(&[&format!("account:{l}")]);
        let after = self.hand_off_now(l).await.ok();
        let done = after.as_ref().and_then(|h| h.status.as_deref().map(|s| s == "PENDING" || s == "COMPLETE"));
        let says = match done {
            Some(true) => "Done. OvrC says that he is invited.",
            Some(false) => "OvrC does not show the invitation yet. Look again in a minute, before you send it a second time.",
            None => "It is not known whether the mail went out. Look at the state before you send it a second time.",
        };
        Ok(told(&went, done, says, json!({ "state": after.map(|h| h.told()) })))
    }

    pub(super) async fn cancel_hand_off(&self, t: &Todo, l: &Id, said: Option<String>) -> AreaResult {
        let p = self.place(l).await?;
        let h = self.hand_off_now(l).await?;
        if !h.can().contains(&"cancel") {
            return Err(AreaError::new(409, "cannot_cancel", format!("{} Nothing was sent.", h.words(false))).with_detail(h.told()));
        }
        let says = format!("Withdraw the invitation for {p}? The link in his mail does not work any more after that.");
        self.asked(t, &said, &p.customer, &says, vec!["He may get a mail about that.".into()], None)?;
        let _busy = self.begin(l.as_str())?;
        let r = self.prepared(What::CancelHandOff(l.clone()))?;
        let went = self.send(r).await?;
        self.stale(&[&format!("account:{l}")]);
        let after = self.hand_off_now(l).await.ok();
        let done = after.as_ref().filter(|h| h.status.is_some()).map(|h| h.is("NOT_SENT"));
        let says = match done {
            Some(true) => "Done. No invitation is open.",
            Some(false) => "OvrC still shows the invitation. Look again in a minute.",
            None => "It is not known whether it took: OvrC did not answer afterwards.",
        };
        Ok(told(&went, done, says, json!({ "state": after.map(|h| h.told()) })))
    }
}

pub(super) fn account_name(r: &Value) -> String {
    let whole = format!("{} {}", text(r, "firstName").unwrap_or_default(), text(r, "lastName").unwrap_or_default()).trim().to_string();
    text(r, "accountName").or(Some(whole).filter(|w| !w.is_empty())).unwrap_or_else(|| "Account without a name".into())
}
