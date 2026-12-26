//! Control4 controllers: what is known of them, each thing yes, no or unknown, and registering one.
//!
//! Registering is **one** call. OvrC's own button "Set Up and Register" also clears the project; that
//! call is on the never-list of `wire.rs`. It has worked once, right after an unregister, on an EA-1
//! with Director running, and the project was still there. `native/OVRC.md`, section 6.
//!
//! **Whether a controller is registered is said by its Control4 account and by nothing else.** What the
//! controller itself believes stands beside it, and when the two disagree the screen says so.

use crate::house::{at_address, is_controller, name, rows, state, text, Line, Place};
use crate::power::unclear;
use crate::way::Tries;
use crate::way::Again;
use crate::wire::{Call, Id, Kind, Secret, Trouble};
use crate::{house, now, soft, typed_right, write_private, Busy, Desk, Got, Sent, KEY};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;
use tracing::Instrument;

/// After a registration was sent, no second one for this long, unless OvrC gave a clear no.
const AGAIN: Duration = Duration::from_secs(600);
/// How long it is waited for.
const WAIT: Duration = Duration::from_secs(180);
/// How long an "already registered" of OvrC opens the way to "Register again".
const ALREADY: Duration = Duration::from_secs(600);
/// How old the list of the dealer's accounts may be, in seconds.
const ACCOUNTS_TTL: u64 = 600;
/// How old the backup for "Register again" may be, in seconds.
const FRESH: i64 = 3600;

/// The one registration call. Its fields are private: only [`Desk::register`] and
/// [`Desk::register_again`] make one, after the yes was taken and everything was read again.
#[derive(Clone)]
pub struct Registration {
    device: Id,
    /// The account a person picked. Never left out: without it OvrC takes it for a new project.
    account: String,
}
impl Registration {
    pub fn body(&self) -> Value {
        json!({ "projectType": "C4", "deviceId": self.device.as_str(), "csAccountId": self.account })
    }
}

/// Registering without an account: OvrC makes a new one. Only [`Desk::register_new`] makes this, after a yes to a question
/// that says so. A field that was empty by mistake never leads here (`native/OVRC-FULL.md`, part 5).
#[derive(Clone)]
pub struct NewRegistration {
    device: Id,
}
impl NewRegistration {
    pub fn body(&self) -> Value {
        json!({ "projectType": "C4", "deviceId": self.device.as_str() })
    }
}

/// Unregister and at once register. Only [`Desk::register_again`] makes one, and only
/// `Way::register_again` can send it.
pub struct RegisterAgain(Registration);
impl RegisterAgain {
    pub fn registration(&self) -> &Registration {
        &self.0
    }
    /// The body of the unregister call.
    pub fn first_body(&self) -> Value {
        json!({ "deviceId": self.0.device.as_str() })
    }
}

/// One Control4 account of the dealer.
#[derive(Clone, Debug, PartialEq)]
struct Account {
    /// Comes as a number, goes back as a text.
    id: String,
    name: String,
    common_name: Option<String>,
}
impl Account {
    /// It has a controller already and cannot be picked.
    fn taken(&self) -> bool {
        self.common_name.is_some()
    }
    /// It has this controller.
    fn has(&self, macs: &std::collections::HashSet<String>) -> bool {
        self.common_name.as_deref().and_then(|c| c.rsplit('_').next()).and_then(house::mac).is_some_and(|m| macs.contains(&m))
    }
    fn told(&self, house: Option<&str>) -> Value {
        let of_house = house.is_some_and(|h| h.trim().eq_ignore_ascii_case(&self.name));
        json!({ "id": self.id, "name": self.name, "common_name": self.common_name, "taken": self.taken(), "of_house": of_house })
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Settings {
    dealer_code: Option<String>,
}

/// "Register again" began and nobody has seen the end of it yet. Ids only.
#[derive(Clone, Serialize, Deserialize)]
pub struct Unfinished {
    pub device: String,
    pub location: String,
    account: String,
    at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Primary,
    Secondary,
    Unknown,
}

/// A state that decides something, and how it is told.
pub struct State {
    pub is: Option<bool>,
    told: Value,
}
impl State {
    pub fn told(&self) -> &Value {
        &self.told
    }
    fn new(is: Option<bool>, says: &str, from: &str, at: u64) -> State {
        State { is, told: state(is, says, from, at) }
    }
}

/// Everything known of one controller.
pub struct Controller {
    id: Id,
    pub name: String,
    pub model: Option<String>,
    address: Option<String>,
    pub version: Option<String>,
    pub line: Line,
    /// It is in OvrC's list of controllers of this location.
    pub listed: bool,
    pub role: Role,
    online: State,
    pub director: State,
    pub project: State,
    /// The account's word.
    pub registered: State,
    /// The account of this house has another controller.
    another: bool,
    /// The controller's word.
    pub believes: State,
    pub this_one: bool,
    /// This program has seen it registered on OvrC's own account before, so the registration it believes in came from there.
    pub through: bool,
    /// It is connected here as a Remote System.
    pub remote: bool,
    /// What OvrC has as the account of this location.
    pub account: Value,
}

const FROM: &str = "OvrC";
const THE_ACCOUNT: &str = "the Control4 account";
const THE_CONTROLLER: &str = "the controller, through OvrC";
const PICK: &str = "Pick the Control4 account first.";
const NO_CODE: &str = "OvrC needs your dealer code to show your customers' Control4 accounts, and did not give it by itself. It is the account number of your company at Snap One and Control4. Type it once.";

/// For a controller that was registered another way than through OvrC.
pub const ELSEWHERE: &str = "This controller is registered, but not through OvrC: in Composer, or with the 10-digit code. Use Tools > Account Services for that.";

/// For every change in the house of a customer whom another dealer shares with him.
pub const SHARED: &str = "This customer belongs to another dealer, who only lets you in. Only that dealer can change this.";

/// The version of the OS: 3.4 of "3.4.3.123456".
fn os(v: &str) -> Option<(u32, u32)> {
    let mut p = v.trim().split('.').map(|p| p.parse().ok());
    Some((p.next()??, p.next()??))
}

/// A field anywhere in an answer.
fn deep<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(k).or_else(|| m.values().find_map(|x| deep(x, k))),
        Value::Array(a) => a.iter().find_map(|x| deep(x, k)),
        _ => None,
    }
}
fn yes_no(v: Option<&Value>) -> Option<bool> {
    match v? {
        Value::Bool(b) => Some(*b),
        Value::String(s) if s.eq_ignore_ascii_case("true") => Some(true),
        Value::String(s) if s.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

impl Controller {
    pub fn told(&self) -> Value {
        json!({
            "id": self.id.as_str(),
            "name": self.name,
            "model": self.model,
            "address": self.address,
            "version": self.version,
            "role": match self.role { Role::Primary => "primary", Role::Secondary => "secondary", Role::Unknown => "unknown" },
            "online": self.online.told,
            "director": self.director.told,
            "project": self.project.told,
            "registered": self.registered.told,
            "believes": self.believes.told,
            "disagree": self.disagree(),
            "this_one": self.this_one,
        })
    }

    fn disagree(&self) -> Option<&'static str> {
        match (self.registered.is, self.believes.is) {
            (Some(false), Some(true)) if self.another => Some("The controller believes it is registered, but the Control4 account of this house has another controller. Remote access does not work like this."),
            (Some(false), Some(true)) => Some("The controller believes it is registered, but its Control4 account has no controller. Remote access does not work like this."),
            (Some(true), Some(false)) => Some("The account says registered, the controller does not know of it yet. Look again in some minutes."),
            _ => None,
        }
    }

    /// Why it cannot be registered now. The account is not looked at here.
    pub fn why_not(&self) -> Option<String> {
        if self.registered.is == Some(true) {
            return Some("It is registered already.".into());
        }
        self.in_the_way()
    }

    /// The controller says that it is registered, and OvrC's account of this location is not about it. OvrC's own page calls
    /// that "registered, not via OvrC": through Composer or with the 10-digit code.
    pub fn elsewhere(&self) -> bool {
        self.believes.is == Some(true) && self.registered.is == Some(false)
    }

    /// What keeps a registration of this controller from working, whether it is registered now or not.
    fn in_the_way(&self) -> Option<String> {
        let s = |s: &str| Some(s.to_string());
        if !self.listed {
            return s("OvrC does not have this controller in this location. Add it there in OvrC first.");
        }
        if self.line != Line::Online {
            return s("This controller is not online in OvrC, so it cannot be registered now.");
        }
        if self.role == Role::Secondary {
            return s("This is a secondary controller. Only the controller that runs Director is registered.");
        }
        match self.director.is {
            Some(true) => {}
            Some(false) => return s("Director is not running on this controller, so it cannot be registered now. On the house's own network, connect to it and try to start Director in Tools > System Manager, then press \"Look again\". Do not use \"Set Up and Register\" in OvrC if there may be a project on it: that clears the project."),
            None => return s("OvrC does not say whether Director is running, so it cannot be registered now. Press \"Look again\"."),
        }
        if self.registered.is.is_none() {
            return s("OvrC does not say clearly whether this controller is registered already. Press \"Look again\" in some minutes.");
        }
        if self.version.as_deref().and_then(os).is_some_and(|v| v < (3, 3)) {
            return s("The OS of this controller is too old for this. It needs 3.3 or newer.");
        }
        None
    }

    fn warnings(&self, proven: bool) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        if !proven {
            out.push("This has worked once, on an EA-1. Make a backup first.".into());
        }
        if self.another {
            out.push("The Control4 account of this house has another controller. Look whether you picked the right account.".into());
        }
        if self.role == Role::Unknown {
            out.push("OvrC does not say whether this is the main controller. Only the main one, which runs Director, may be registered.".into());
        }
        match self.version.as_deref().and_then(os) {
            Some((3, 3)) => out.push("Dealers report trouble with registering before OS 3.4.0.".into()),
            None => out.push("The OS version of this controller is not known. It needs 3.3 or newer.".into()),
            _ => {}
        }
        if self.project.is.is_none() {
            out.push("It is not known whether there is a project on this controller.".into());
        }
        out
    }
}

impl Desk {
    /// Read everything about one controller. `fresh`: for a decision, nothing kept is used.
    pub async fn look_at(&self, l: &Id, id: &Id, fresh: bool) -> AreaResult<Controller> {
        let list = soft(self.got(&format!("controllers:{l}"), house::DEVICE_TTL, fresh, Call::Controllers(l.clone()), Tries::Patient).await)?;
        let item = list.as_ref().and_then(|g| rows(&g.v, &["items"]).ok()?.iter().find(|i| text(i, "deviceId").as_deref() == Some(id.as_str())).cloned());
        let d = soft(self.details(id, fresh).await)?;
        let (at, v) = d.as_ref().map_or((now(), Value::Null), |g| (g.at, g.v.clone()));
        let status = soft(self.got(&format!("director:{id}"), house::DEVICE_TTL, fresh, Call::Director(id.clone()), Tries::Once).await)?;
        let account = soft(self.got(&format!("account:{l}"), house::DEVICE_TTL, fresh, Call::Account(l.clone()), Tries::Patient).await)?;

        let line = Line::of(&v);
        let online = match line {
            Line::Online => Some(true),
            Line::Gone => Some(false),
            // Limited is neither: it says so in words.
            _ => None,
        };
        let (dat, info) = status.as_ref().map_or((now(), Value::Null), |g| (g.at, deep(&g.v, "statusInfo").cloned().unwrap_or(Value::Null)));
        let mut director = match text(&info, "director").unwrap_or_default().to_ascii_lowercase().as_str() {
            "connected" => State::new(Some(true), "Running", FROM, dat),
            "disabled" | "disconnected" => State::new(Some(false), "Not running", FROM, dat),
            _ => State::new(None, "Not known", FROM, dat),
        };
        let roles: Vec<String> = [text(&info, "role"), text(&v, "c4ControllerRole")].into_iter().flatten().map(|r| r.to_ascii_lowercase()).collect();
        let role = if roles.iter().any(|r| r == "secondary") {
            Role::Secondary
        } else if roles.iter().any(|r| r == "primary") {
            Role::Primary
        } else {
            Role::Unknown
        };
        // While Director is off OvrC cannot look, and its flat "false" is worth nothing: a full project was behind one.
        let c4 = v.get("c4").cloned().unwrap_or(Value::Null);
        let has = if director.is == Some(true) && text(&c4, "status").as_deref() != Some("UNREACHABLE") { yes_no(c4.get("hasProject")) } else { None };
        let mut project = match has {
            Some(true) => State::new(has, "Yes", FROM, at),
            Some(false) => State::new(has, "No", FROM, at),
            None => State::new(None, "Not known", FROM, at),
        };

        let macs = house::macs_of(&v);
        let sent = self.engine.registered.lock().unwrap().contains_key(id.as_str());
        let (registered, another) = account_state(account.as_deref(), &macs, id, sent);
        if registered.is == Some(true) {
            self.done_with(id);
        }
        let lat = list.as_ref().map_or_else(now, |g| g.at);
        let believes = match yes_no(item.as_ref().and_then(|i| i.get("registered"))) {
            Some(true) => State::new(Some(true), "Yes", THE_CONTROLLER, lat),
            Some(false) => State::new(Some(false), "No", THE_CONTROLLER, lat),
            None => State::new(None, "Not known", THE_CONTROLLER, lat),
        };

        // The connected controller speaks for itself, and first-hand counts more.
        let here = self.here(fresh).await.filter(|h| h.mac().is_some_and(|m| macs.contains(&m)));
        if let Some(h) = &here {
            director = State::new(Some(true), "Running", "This program", now());
            project = match (h.devices, h.rooms) {
                (0, 0) => State::new(Some(false), "No devices in it", "This program", now()),
                (0, n) => State::new(Some(true), &format!("Yes, {n} rooms"), "This program", now()),
                (n, _) => State::new(Some(true), &format!("Yes, {n} devices"), "This program", now()),
            };
        }
        Ok(Controller {
            id: id.clone(),
            name: text(&v, "name").or_else(|| item.as_ref().map(name)).unwrap_or_else(|| "Controller".into()),
            model: text(&v, "model"),
            address: at_address(&v),
            version: text(&v, "firmware"),
            line,
            listed: item.is_some(),
            role,
            online: State::new(online, if line == Line::Unknown { "Not known" } else { line.says() }, FROM, at),
            director,
            project,
            registered,
            another,
            believes,
            this_one: here.is_some(),
            through: self.seen_through(id),
            remote: here.is_some_and(|h| h.remote),
            account: account.map(|g| g.v["account"].clone()).unwrap_or(Value::Null),
        })
    }

    pub async fn controllers(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        self.place(&l).await?;
        let list = soft(self.got(&format!("controllers:{l}"), house::DEVICE_TTL, false, Call::Controllers(l.clone()), Tries::Patient).await)?;
        let devices = self.device_rows(&l, false).await?;
        let mut ids: Vec<String> = Vec::new();
        let listed = list.as_ref().and_then(|g| rows(&g.v, &["items"]).ok()).into_iter().flatten().filter(|i| text(i, "projectType").is_none_or(|t| t.eq_ignore_ascii_case("C4")));
        for v in listed.chain(rows(&devices.v, &["items"])?.iter().filter(|v| is_controller(v))) {
            ids.extend(text(v, "deviceId").filter(|i| !ids.contains(i)));
        }
        let mut out = Vec::new();
        for id in ids.iter().filter_map(|i| Id::new(i).ok()).take(20) {
            out.push(self.look_at(&l, &id, false).await?.told());
        }
        Ok(json!({ "at": now(), "controllers": out }))
    }

    /// The controller and the location an op names, and that both belong together.
    async fn meant(&self, a: &Args) -> AreaResult<(Id, Id, Place)> {
        let (d, l) = (Id::new(a.str("device")?)?, Id::new(a.str("location")?)?);
        let p = self.place(&l).await?;
        Ok((d, l, p))
    }

    pub async fn controller(&self, a: &Args) -> AreaResult {
        let (id, l, _) = self.meant(a).await?;
        let mut c = self.look_at(&l, &id, false).await?;
        let info = soft(self.got(&format!("registration:{id}"), house::DEVICE_TTL, false, Call::RegistrationInfo(id.clone()), Tries::Once).await)?;
        let (at, v) = info.as_ref().map_or((now(), &Value::Null), |g| (g.at, &g.v));
        let cert = yes_no(deep(v, "ClientSideCertExists"));
        let certificate = match (cert, info.is_some()) {
            (Some(true), _) => state(cert, "Yes", FROM, at),
            (Some(false), _) => state(cert, "No", FROM, at),
            (None, false) => state(None, "The controller did not say. That is usual while it is not registered", FROM, at),
            (None, true) => state(None, "Not known", FROM, at),
        };
        if let (None, Some(c4)) = (c.believes.is, cert) {
            c.believes = State::new(cert, if c4 { "Yes" } else { "No" }, THE_CONTROLLER, at);
        }
        let mut out = c.told();
        // Whether "New account" can be offered here. The question looks at more: the address, and accounts that are there.
        let shared = self.refuse_shared(Some(&l), None, false).await.err().filter(|e| e.code == "shared").map(|_| SHARED.to_string());
        let why = shared.or_else(|| c.why_not()).or_else(|| c.elsewhere().then(|| ELSEWHERE.to_string())).or_else(|| text(&c.account, "accountName").map(|_| "This location has a Control4 account already.".into())).or_else(|| self.not_new_yet(&c).map(str::to_string));
        out["new_account"] = json!({ "can": why.is_none(), "why_not": why });
        out["registration"] = json!({
            "account_name": text(&c.account, "accountName"),
            "common_name": text(&c.account, "commonName"),
            "invite": text(&c.account, "inviteStatus"),
            "status": deep(v, "Status").and_then(|s| s.as_str().map(str::to_string).or_else(|| s.as_i64().map(|n| n.to_string()))),
            "certificate": certificate,
        });
        Ok(out)
    }

    // --------------------------------------------------------------- the dealer code and the accounts

    fn file(&self, name: &str) -> Option<PathBuf> {
        Some(self.ctx.data_dir(KEY).ok()?.join(name))
    }
    fn settings(&self) -> Settings {
        self.file("settings.json").and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    /// The dealer code, when it was typed once.
    pub fn dealer(&self) -> Option<Secret> {
        self.settings().dealer_code.filter(|c| !c.is_empty()).map(Secret::new)
    }

    /// The dealer code: the one that is kept, or the one OvrC has in the record of who is signed in. OvrC's page takes it from
    /// there (`native/OVRC.md`, 6.2 did not know the read). It is tried like one that was typed, and kept only when it works.
    pub async fn dealer_now(&self) -> AreaResult<Option<Secret>> {
        if let Some(c) = self.dealer() {
            return Ok(Some(c));
        }
        // Once for each sign-in: a person who took his code away does not get it back a moment later.
        if *self.engine.code_asked.lock().unwrap() == Some(self.turn) {
            return Ok(None);
        }
        let me = soft(self.ask(Call::Dealer, Tries::Patient).await.map_err(Into::into))?;
        let mut code = me.as_ref().and_then(|v| deep(v, "dCode")).and_then(|c| text(&json!({ "c": c }), "c"));
        if code.is_none() {
            let v = soft(self.ask(Call::Companies, Tries::Patient).await.map_err(Into::into))?;
            // With more than one company nobody knows which is meant.
            code = v.as_ref().and_then(|v| match rows(v, &["items", "data"]).ok()?.as_slice() {
                [one] => text(one, "accountNum"),
                _ => None,
            });
        }
        let mut good = None;
        if let Some(c) = code.filter(|c| is_code(c)) {
            let c = Secret::new(c);
            let v = soft(self.ask(Call::Accounts(c.clone()), Tries::Once).await.map_err(Into::into))?;
            if v.and_then(|v| accounts_in(&v).ok()).is_some_and(|a| !a.is_empty()) {
                self.keep_code(Some(c.as_str()))?;
                good = Some(c);
            }
        }
        *self.engine.code_asked.lock().unwrap() = Some(self.turn);
        Ok(good)
    }
    fn keep_code(&self, c: Option<&str>) -> AreaResult<()> {
        let file = self.ctx.data_dir(KEY)?.join("settings.json");
        write_private(&file, serde_json::to_string(&Settings { dealer_code: c.map(str::to_string) })?.as_bytes())?;
        self.stale(&["accounts"]);
        Ok(())
    }

    /// Type the dealer code once. It is tried with one read before it is kept.
    pub async fn dealer_code(&self, a: &Args) -> AreaResult {
        let code = a.str("code_secret")?.trim();
        if code.is_empty() {
            self.keep_code(None)?;
            *self.engine.code_asked.lock().unwrap() = Some(self.turn);
            return Ok(json!({ "dealer_code": false }));
        }
        if !is_code(code) {
            return Err(AreaError::bad_request("This is not a dealer code."));
        }
        self.need_account()?;
        let no = "OvrC does not know this dealer code. Look at it again.";
        let v = self.ask(Call::Accounts(Secret::new(code)), Tries::Once).await.map_err(|t| match t.kind {
            Kind::BadQuestion | Kind::NotThere => AreaError::new(409, "not_known", no),
            _ => t.into(),
        })?;
        let n = accounts_in(&v)?.len();
        if n == 0 {
            return Err(AreaError::new(409, "not_known", no));
        }
        self.keep_code(Some(code))?;
        Ok(json!({ "dealer_code": true, "accounts": n }))
    }

    async fn all_accounts(&self, code: &Secret, again: bool) -> AreaResult<(u64, Vec<Account>)> {
        let g = self.got("accounts", ACCOUNTS_TTL, again, Call::Accounts(code.clone()), Tries::Patient).await?;
        Ok((g.at, accounts_in(&g.v)?))
    }

    /// The dealer's accounts by name. None is ever picked here, not even when only one is left.
    pub async fn accounts(&self, a: &Args) -> AreaResult {
        let words: Vec<String> = a.str_or("search", "")?.to_lowercase().split_whitespace().map(str::to_string).collect();
        let l = a.opt_str("location")?.map(Id::new).transpose()?;
        let Some(code) = self.dealer_now().await? else { return Ok(json!({ "at": now(), "dealer_code": false, "accounts": [] })) };
        let (at, all) = self.all_accounts(&code, a.bool_or("again", false)?).await?;
        let house = match &l {
            Some(l) => soft(self.account_of(l, false).await)?.and_then(|g| text(&g.v["account"], "accountName")),
            None => None,
        };
        let mut out: Vec<Value> = all.iter().filter(|x| words.iter().all(|w| x.name.to_lowercase().contains(w))).map(|x| x.told(house.as_deref())).collect();
        // Stable: by name, the ones of the house first.
        out.sort_by_key(|x| x["of_house"] != true);
        Ok(json!({ "at": at, "dealer_code": true, "accounts": out }))
    }

    /// The read that tells the truth about the registration.
    async fn account_of(&self, l: &Id, fresh: bool) -> AreaResult<Arc<Got>> {
        self.got(&format!("account:{l}"), house::DEVICE_TTL, fresh, Call::Account(l.clone()), Tries::Patient).await
    }

    // --------------------------------------------------------------- registering

    fn sent_lately(&self, id: &Id) -> Option<String> {
        let all = self.engine.registered.lock().unwrap();
        all.get(id.as_str()).filter(|s| s.when.elapsed() < AGAIN).map(|_| "A registration of this controller was sent a moment ago. Look again in some minutes. Nothing is sent a second time.".into())
    }

    /// The last register for this controller and this account was answered with "already registered".
    fn was_already(&self, id: &Id, account: &str) -> bool {
        let mut all = self.engine.already.lock().unwrap();
        all.retain(|_, t| t.elapsed() < ALREADY);
        all.contains_key(&(id.to_string(), account.to_string()))
    }

    pub fn unfinished(&self) -> Option<Unfinished> {
        serde_json::from_slice(&std::fs::read(self.file("unfinished.json")?).ok()?).ok()
    }
    fn no_longer_unfinished(&self, id: &Id) {
        if let (Some(f), true) = (self.file("unfinished.json"), self.unfinished().is_some_and(|u| u.device == id.as_str())) {
            let _ = std::fs::remove_file(f);
        }
    }
    /// Was it seen registered on OvrC's own account from here? Ids only stand in the file.
    fn seen_through(&self, id: &Id) -> bool {
        self.all_through().iter().any(|x| x == id.as_str())
    }
    fn all_through(&self) -> Vec<String> {
        self.file("through-ovrc.json").and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// The account says that this controller is registered.
    fn done_with(&self, id: &Id) {
        if let (Some(f), false) = (self.file("through-ovrc.json"), self.seen_through(id)) {
            let mut all = self.all_through();
            all.push(id.to_string());
            let _ = write_private(&f, serde_json::to_string(&all).unwrap_or_default().as_bytes());
        }
        self.no_longer_unfinished(id);
        self.engine.already.lock().unwrap().retain(|k, _| k.0 != id.as_str());
    }

    /// Read everything about the controller and the picked account, and what is in the way, if anything is.
    async fn ready(&self, id: &Id, l: &Id, account: Option<&str>) -> AreaResult<Ready> {
        let c = self.look_at(l, id, true).await?;
        // Not OvrC's to register once more, and never OvrC's to unregister: section 9 of the rules.
        let other = (c.elsewhere() && !c.through).then(|| ("not_via_ovrc", ELSEWHERE.to_string()));
        let shared = self.refuse_shared(Some(l), None, true).await.err();
        if let Some(e) = shared.as_ref().filter(|e| e.code != "shared") {
            return Err(e.clone());
        }
        let why = shared.map(|_| ("shared", SHARED.to_string())).or(other).or_else(|| c.why_not().or_else(|| self.sent_lately(id)).map(|w| ("cannot_register", w)));
        let mut r = Ready { why, c, account: None, house: None, needs: None };
        r.house = text(&r.c.account, "accountName");
        let Some(code) = self.dealer_now().await? else {
            r.needs = Some("dealer_code");
            r.why = r.why.or(Some(("needs_dealer_code", NO_CODE.into())));
            return Ok(r);
        };
        let Some(account) = account else {
            r.needs = Some("account");
            r.why = r.why.or(Some(("needs_account", PICK.into())));
            return Ok(r);
        };
        r.account = self.all_accounts(&code, true).await?.1.into_iter().find(|x| x.id == account);
        let wrong = match &r.account {
            None => Some(("cannot_register", "This account is not in OvrC's list any more. Pick it again.")),
            Some(x) if x.taken() => Some(("account_taken", "This account has a controller already. Pick another one.")),
            _ => None,
        };
        r.why = r.why.or(wrong.map(|(c, w)| (c, w.to_string())));
        Ok(r)
    }

    pub async fn register_check(&self, a: &Args) -> AreaResult {
        let (id, l, _) = self.meant(a).await?;
        let account = a.opt_str("account")?.map(str::trim).filter(|s| !s.is_empty());
        let r = self.ready(&id, &l, account).await?;
        let again = account.is_some_and(|x| self.was_already(&id, x)) && r.c.registered.is == Some(false);
        let proven = self.file("registered-once").is_some_and(|f| f.exists());
        let yes = match (&r.why, &r.account) {
            (None, Some(x)) => Some(self.new_yes(&about("register", &id, &l, &x.id), &r.facts())),
            _ => None,
        };
        Ok(json!({
            "can": yes.is_some(),
            "why_not": r.why.as_ref().map(|w| &w.1),
            "needs": r.needs,
            "warnings": r.c.warnings(proven),
            "controller": r.c.told(),
            "account": r.told(),
            "again": again,
            "yes": yes,
        }))
    }

    pub async fn register(&self, a: &Args) -> AreaResult {
        let (id, l, _) = self.meant(a).await?;
        let account = picked(a)?;
        let _busy = self.begin(id.as_str())?;
        if self.dealer_now().await?.is_none() {
            return Err(AreaError::new(409, "needs_dealer_code", NO_CODE));
        }
        if let Some(why) = self.sent_lately(&id) {
            return Err(AreaError::conflict(why));
        }
        // The yes is used up here, whatever comes after.
        let said = if self.ctx.is_practice() { None } else { Some(self.spend_yes(&about("register", &id, &l, &account), a.str("yes")?)?) };
        let r = self.ready(&id, &l, Some(&account)).await.map_err(not_sent)?;
        let call = r.registration(&id, said)?;
        self.ctx.before_change("OvrC v2/accounts/automation/registration", &format!("deviceId={id}"))?;
        // Written down before it goes out, so that nothing sends a second one.
        let sent_at = self.sending(&id, &account, true);
        let r = self.ask(Call::Register(call), Tries::Once).await;
        self.stale(&[&format!("controllers:{l}"), &format!("account:{l}"), &format!("detail:{id}"), "accounts"]);
        let Err(t) = r else { return Ok(json!({ "sent": true, "sent_at": sent_at })) };
        if t.clear() {
            self.engine.registered.lock().unwrap().remove(id.as_str());
        }
        match t.kind {
            Kind::Already => {}
            // It was refused with the old sign-in, and there is no new one.
            Kind::NotSent => return Err(not_sent(t.into())),
            _ => return Err(not_registered(t, true)),
        }
        // The controller believes it is registered. Does the account say a clear no? Without an answer nobody knows,
        // and that is no error of the registration.
        let c = self.look_at(&l, &id, true).await.ok().filter(|c| c.registered.is == Some(false));
        let (again, other) = (c.as_ref().is_some_and(|c| c.through), c.is_some_and(|c| !c.through));
        if again {
            self.engine.already.lock().unwrap().insert((id.to_string(), account), Instant::now());
        }
        let says = if again { "The controller believes it is registered already, but its account has no controller. \"Register again\" puts that right." } else if other { ELSEWHERE } else { "The controller says it is registered already. Look again in some minutes." };
        Err(AreaError::new(409, "already_registered", says).with_detail(json!({ "again": again })))
    }

    /// Register a controller and let OvrC make a new Control4 account in the name of the customer. `said`: the question
    /// a person said yes to. It has not been seen to work from a program yet.
    ///
    /// `another`: the person knows that there is a free account with this name already, and wants a second one.
    pub async fn register_new(&self, id: Id, l: Id, another: bool, said: Option<String>) -> AreaResult {
        let p = self.place(&l).await?;
        let c = self.look_at(&l, &id, true).await?;
        if c.elsewhere() {
            return Err(AreaError::new(409, "not_via_ovrc", format!("{ELSEWHERE} Nothing was sent.")));
        }
        if let Some(why) = c.why_not().or_else(|| self.sent_lately(&id)) {
            return Err(AreaError::conflict(format!("{why} Nothing was sent.")));
        }
        if let Some(name) = text(&c.account, "accountName") {
            return Err(AreaError::new(409, "has_account", "This location has a Control4 account already. Register the controller to that one, or hand the location over first. Nothing was sent.").with_detail(json!({ "account_name": name })));
        }
        // One that an earlier try made, or that waits for this house. Without the dealer code nobody can look.
        let free: Vec<Value> = match self.dealer_now().await? {
            Some(code) => soft(self.all_accounts(&code, true).await)?.into_iter().flat_map(|a| a.1).filter(|x| !x.taken() && x.name.trim().eq_ignore_ascii_case(p.customer.trim())).map(|x| json!({ "id": x.id, "name": x.name })).collect(),
            None => Vec::new(),
        };
        if !free.is_empty() && !another {
            return Err(AreaError::new(409, "account_there", "There is a Control4 account with the name of this customer already, and it has no controller. Register the controller to that one, or say that you want another one. Nothing was sent.").with_detail(json!({ "accounts": free })));
        }
        if let Some(why) = self.not_new_yet(&c) {
            return Err(AreaError::new(409, "only_empty", format!("{why} Nothing was sent.")));
        }
        let address = self.registrable(&l).await?;
        let says = format!("Create a new Control4 account in the name of \"{}\" and register \"{}\" at {p} to it? You hold the account until you hand it over. The project on the controller is not touched.", p.customer, c.name);
        if !self.ctx.is_practice() && said.as_ref() != Some(&says) {
            let mut warnings = c.warnings(true);
            warnings.extend(address);
            if self.dealer().is_none() {
                warnings.push("Look first whether he has a free Control4 account already: without your dealer code the program cannot.".into());
            }
            let first = if self.new_seen() { "As far as we know, no mail goes to the customer." } else { "First time from this program. If it does not work, pick an account from the list instead. As far as we know, no mail goes to the customer." };
            warnings.insert(0, first.into());
            let todo = crate::power::Todo::Takeover(crate::takeover::Todo::RegisterNew { device: id, location: l, another });
            return Err(self.ask_person(todo, &c.name, &says, warnings, None, said.is_some()));
        }
        let _busy = self.begin(id.as_str())?;
        self.ctx.before_change("OvrC v2/accounts/automation/registration, with a new account", &format!("deviceId={id}"))?;
        let sent_at = self.sending(&id, "", false);
        let r = self.ask(Call::RegisterNew(NewRegistration { device: id.clone() }), Tries::Once).await;
        self.stale(&[&format!("controllers:{l}"), &format!("account:{l}"), &format!("detail:{id}"), "accounts"]);
        match r {
            Ok(_) => Ok(json!({ "sent": true, "done": null, "sent_at": sent_at, "says": "OvrC took it. Ask register_state until the account says registered." })),
            Err(t) => {
                if t.clear() {
                    self.engine.registered.lock().unwrap().remove(id.as_str());
                }
                Err(if t.kind == Kind::NotSent { not_sent(t.into()) } else { not_registered(t, true) })
            }
        }
    }

    /// A new account by registering was seen to work from this program.
    fn new_seen(&self) -> bool {
        self.file("registered-new-once").is_some_and(|f| f.exists())
    }
    /// Until a new account was seen to work once, it is only for a controller without a project: nobody has seen what it does
    /// to one.
    fn not_new_yet(&self, c: &Controller) -> Option<&'static str> {
        match c.project.is {
            Some(false) => None,
            _ if self.new_seen() => None,
            Some(true) => Some("Making a new account this way has never been seen to work. So the first time it is only for a controller without a project, and there is one on this controller. Pick an account from the list instead."),
            None => Some("Making a new account this way has never been seen to work. So the first time it is only for a controller without a project, and it is not known whether there is one. Connect to the controller, then the program looks itself."),
        }
    }

    /// OvrC's own page does not register at a location without a whole address. `Ok`: a warning, when it could not be read.
    async fn registrable(&self, l: &Id) -> AreaResult<Option<String>> {
        let (missing, map) = match soft(self.place_record(l).await)? {
            None => return Ok(Some("OvrC did not show the address of this location. Registering needs a whole one, with its place on the map.".into())),
            Some(r) => (r.missing(), crate::takeover::map_link(&r.line())),
        };
        if missing.is_empty() {
            return Ok(None);
        }
        Err(AreaError::new(409, "needs_address", format!("OvrC registers a controller only at a location with a whole address. Missing: {}. Nothing was sent.", crate::takeover::in_words(&missing))).with_detail(json!({ "missing": missing, "map_link": map })))
    }

    fn sending(&self, id: &Id, account: &str, plain: bool) -> u64 {
        let at = now();
        self.engine.registered.lock().unwrap().insert(id.to_string(), Sent { when: Instant::now(), at, account: account.into(), plain, moved: false });
        at
    }

    /// Use up a yes: what the question was about.
    fn spend_yes(&self, about: &str, word: &str) -> AreaResult<String> {
        let mut all = self.engine.yes.lock().unwrap();
        let good = all.get(word).is_some_and(|y| y.about == about && y.until > Instant::now());
        match all.remove(word).filter(|_| good) {
            Some(y) => Ok(y.says),
            None => Err(AreaError::new(409, "needs_yes", "That yes is not good any more. Look again. Nothing was sent.")),
        }
    }

    /// Asked every few seconds after a registration was sent. Reads the account and nothing else.
    pub async fn register_state(&self, a: &Args) -> AreaResult {
        let (id, l, _) = self.meant(a).await?;
        let sent = self.engine.registered.lock().unwrap().get(id.as_str()).cloned();
        // The addresses of a controller do not change: an old answer will do.
        let d = self.got(&format!("detail:{id}"), 24 * 3600, false, Call::Device(id.clone()), Tries::Patient).await?;
        let macs = house::macs_of(house::one_device(&d.v));
        let g = soft(self.account_of(&l, true).await)?;
        let (state, _) = account_state(g.as_deref(), &macs, &id, sent.is_some());
        let done = state.is == Some(true);
        if let (true, Some(s)) = (done, sent.as_ref().filter(|s| s.moved)) {
            // "Registered" may still be the old account. The list says which one has this controller.
            let all = match self.dealer() {
                Some(code) => soft(self.all_accounts(&code, true).await)?,
                None => None,
            };
            if !all.is_some_and(|(_, all)| all.iter().any(|x| x.id == s.account && x.has(&macs))) {
                return Ok(json!({ "sent_at": s.at, "registered": state.told, "done": false, "says": "The controller is registered, but OvrC does not show it on the account you picked yet. Look again in a minute. Nothing is sent a second time." }));
            }
        }
        if done {
            self.done_with(&id);
            if let (Some(f), true) = (self.file("registered-new-once"), sent.as_ref().is_some_and(|s| s.account.is_empty())) {
                let _ = write_private(&f, b"");
            }
            if let (Some(f), true) = (self.file("registered-once"), sent.as_ref().is_some_and(|s| s.plain)) {
                // It was seen to work by itself: the warning can go.
                let _ = write_private(&f, b"");
            }
        }
        let says = match &sent {
            _ if done => {
                let house = g.as_ref().and_then(|g| text(&g.v["account"], "accountName"));
                let picked = match (&sent, self.dealer()) {
                    (Some(s), Some(code)) => soft(self.all_accounts(&code, false).await)?.and_then(|(_, all)| all.into_iter().find(|x| x.id == s.account)).map(|x| x.name),
                    _ => None,
                };
                match (house, picked) {
                    (Some(h), Some(p)) if !h.trim().eq_ignore_ascii_case(p.trim()) => format!("Registered. OvrC calls the account of this house \"{h}\", and you picked \"{p}\"."),
                    _ => "Registered.".into(),
                }
            }
            None => "No registration was sent from here.".into(),
            Some(s) if s.when.elapsed() < WAIT => "OvrC took it. Waiting until the account says registered.".into(),
            Some(_) => "OvrC took it, but does not say registered yet. Look again in some minutes. Nothing is sent a second time.".into(),
        };
        Ok(json!({ "sent_at": sent.map(|s| s.at), "registered": state.told, "done": done, "says": says }))
    }

    // --------------------------------------------------------------- register again

    /// The newest complete backup of the connected controller from the last hour. The program looks itself.
    pub async fn fresh_backup(&self) -> AreaResult<Option<Value>> {
        #[cfg(any(test, feature = "testing"))]
        if let Some(l) = self.engine.pretend.lock().unwrap().backups.clone().or_else(|| self.engine.run.as_ref().and_then(|r| r.backups())) {
            return Ok(backup_in(&json!({ "backups": l }), chrono::Local::now().naive_local()));
        }
        let list = Box::pin(c4_area_tools::dispatch("backups", json!({}), &self.ctx)).await?;
        Ok(backup_in(&list, chrono::Local::now().naive_local()))
    }

    /// Everything that "Register again" needs, beyond what registering needs.
    async fn ready_again(&self, id: &Id, l: &Id, account: &str) -> AreaResult<(Ready, Option<Value>)> {
        let mut r = self.ready(id, l, Some(account)).await?;
        let backup = if r.c.this_one { self.fresh_backup().await? } else { None };
        let more = if !r.c.through {
            Some(("not_via_ovrc", ELSEWHERE))
        } else if !self.was_already(id, account) {
            Some(("cannot_register", "\"Register again\" is only for a controller that OvrC has just called registered already while its account has no controller. Press \"Register\" first."))
        } else {
            not_safe(&r.c, backup.is_some()).map(|(c, w)| (if c == "needs_backup" { c } else { "cannot_register" }, w))
        };
        r.why = r.why.or(more.map(|(c, w)| (c, w.to_string())));
        Ok((r, backup))
    }

    pub async fn register_again_check(&self, a: &Args) -> AreaResult {
        let (id, l, _) = self.meant(a).await?;
        let account = picked(a)?;
        let (r, backup) = self.ready_again(&id, &l, &account).await?;
        let yes = r.why.is_none().then(|| self.new_yes(&about("register again", &id, &l, &account), &r.facts()));
        let mut warnings = vec!["Remote access ends with the first step and comes back when the second has worked. If the second fails, the controller stays unregistered until you register it. Stay on the house's own network until it says \"Registered\".".to_string()];
        warnings.push("If somebody has registered it since in Composer or with the 10-digit code, that registration ends too.".into());
        warnings.extend(r.c.warnings(true));
        Ok(json!({
            "can": yes.is_some(),
            "why_not": r.why.as_ref().map(|w| &w.1),
            "warnings": warnings,
            "controller": r.c.told(),
            "account": r.told(),
            "backup": backup,
            "type": r.c.name,
            "yes": yes,
        }))
    }

    /// Unregister, and at once register: one step. No argument makes it stop after the first.
    pub async fn register_again(&self, a: &Args) -> AreaResult {
        let (id, l, _) = self.meant(a).await?;
        let account = picked(a)?;
        let busy = self.begin(id.as_str())?;
        let practice = self.ctx.is_practice();
        let about = about("register again", &id, &l, &account);
        let (r, _) = self.ready_again(&id, &l, &account).await.map_err(not_sent)?;
        if !practice && !typed_right(a.opt_str("typed")?, &r.c.name) {
            return Err(AreaError::new(409, "wrong_name", "The name that was typed is not the name of this controller. Nothing was sent."));
        }
        let said = if practice { None } else { Some(self.spend_yes(&about, a.str("yes")?)?) };
        let call = RegisterAgain(r.registration(&id, said)?);
        let sent_at = self.both(busy, &id, &l, call, false).await?;
        Ok(json!({ "sent": true, "sent_at": sent_at }))
    }

    /// Take a registered controller off its account and at once register it to another one, or once more to the same one
    /// (`account` left out). One step, like "Register again", with the same two calls.
    pub async fn account_move(&self, id: Id, l: Id, account: Option<String>, said: Option<String>) -> AreaResult {
        let p = self.place(&l).await?;
        let c = self.look_at(&l, &id, true).await?;
        let no = |code: &str, why: &str| AreaError::new(409, code, format!("{why} Nothing was sent."));
        if c.elsewhere() {
            return Err(no("not_via_ovrc", ELSEWHERE));
        }
        match c.registered.is {
            Some(true) => {}
            Some(false) => return Err(no("not_registered", "This controller is not registered. Register it: that is one step.")),
            None => return Err(no("conflict", "OvrC does not say clearly whether this controller is registered. Look again in some minutes.")),
        }
        if let Some(why) = c.in_the_way() {
            return Err(no("cannot_register", &why));
        }
        if matches!(text(&c.account, "inviteStatus").as_deref(), Some("PENDING" | "EXPIRED")) {
            return Err(no("invited", "An invitation to the homeowner is still open. Withdraw it first."));
        }
        let Some(code) = self.dealer_now().await? else { return Err(no("needs_dealer_code", NO_CODE)) };
        let d = self.details(&id, false).await?;
        let macs = house::macs_of(&d.v);
        let all = self.all_accounts(&code, true).await?.1;
        let now_on = all.iter().find(|x| x.has(&macs));
        let to = match &account {
            Some(a) => all.iter().find(|x| x.id == *a).ok_or_else(|| no("cannot_register", "This account is not in OvrC's list any more. Pick it again."))?,
            None => now_on.ok_or_else(|| no("unclear", "OvrC's list does not show on which account this controller is. Pick the account."))?,
        };
        let same = now_on.is_some_and(|x| x.id == to.id);
        if to.taken() && !same {
            return Err(no("account_taken", "This account has a controller already. Pick another one."));
        }
        if self.engine.registered.lock().unwrap().get(id.as_str()).is_some_and(|s| s.account == to.id && s.when.elapsed() < AGAIN) {
            return Err(no("conflict", "A registration of this controller to this account was sent a moment ago. Look again in some minutes."));
        }
        let backup = if c.this_one { self.fresh_backup().await? } else { None };
        if let Some((code, why)) = not_safe(&c, backup.is_some()) {
            return Err(no(code, why));
        }
        let address = self.registrable(&l).await?;
        let old = now_on.map(|x| x.name.clone()).or_else(|| text(&c.account, "accountName"));
        let ends = "Remote access stops with the first step, for you and for the customer, and comes back when the second has worked. The project stays as it is.";
        let says = match (&old, same) {
            (_, true) => format!("Take \"{}\" at {p} off its Control4 account \"{}\" and at once register it to the same one again? {ends}", c.name, to.name),
            (Some(o), _) => format!("Take \"{}\" at {p} off the Control4 account \"{o}\" and at once register it to \"{}\"? {ends}", c.name, to.name),
            (None, _) => format!("Take \"{}\" at {p} off its Control4 account and at once register it to \"{}\"? {ends}", c.name, to.name),
        };
        if !self.ctx.is_practice() && said.as_ref() != Some(&says) {
            let mut warnings = c.warnings(true);
            warnings.extend(address);
            if text(&c.account, "inviteStatus").as_deref() == Some("COMPLETE") && !same {
                warnings.push("The homeowner has the account it is on now. He loses this house in his app.".into());
            }
            if all.iter().filter(|x| x.name.trim().eq_ignore_ascii_case(to.name.trim())).count() > 1 {
                warnings.push(format!("There is more than one account with the name \"{}\". Look whether you picked the right one.", to.name));
            }
            let todo = crate::power::Todo::Takeover(crate::takeover::Todo::AccountMove { device: id, location: l, account });
            return Err(self.ask_person(todo, &c.name, &says, warnings, Some(c.name.clone()), said.is_some()));
        }
        let busy = self.begin(id.as_str())?;
        let call = RegisterAgain(Registration { device: id.clone(), account: to.id.clone() });
        let sent_at = self.both(busy, &id, &l, call, true).await?;
        Ok(json!({
            "sent": true, "done": null, "sent_at": sent_at, "device": { "id": id.as_str(), "name": c.name }, "location": { "id": p.id, "name": p.name }, "account": { "id": to.id, "name": to.name },
            "says": "OvrC took both steps. Ask register_state until it says done.",
        }))
    }

    /// Both calls of "Register again", with the note on the disk before them. Answers when they went out.
    async fn both(&self, busy: Busy, id: &Id, l: &Id, call: RegisterAgain, moved: bool) -> AreaResult<u64> {
        self.ctx.before_change("OvrC v2/accounts/automation/registration, unregister and register", &format!("deviceId={id}"))?;
        let account = call.0.account.clone();
        let u = Unfinished { device: id.to_string(), location: l.to_string(), account: account.clone(), at: now() };
        write_private(&self.ctx.data_dir(KEY)?.join("unfinished.json"), serde_json::to_string(&u)?.as_bytes())?;
        let sent_at = self.sending(id, &account, false);
        if let Some(s) = self.engine.registered.lock().unwrap().get_mut(id.as_str()) {
            s.moved = moved;
        }
        // On a task of its own: nobody who goes away, and no time limit, can stop it between the two calls.
        let (d, id, l) = (self.clone(), id.clone(), l.clone());
        let work = async move {
            let _busy: Busy = busy;
            let r = d.both_calls(&id, &l, &call, moved).await;
            d.stale(&[&format!("controllers:{l}"), &format!("account:{l}"), &format!("detail:{id}"), "accounts"]);
            r
        };
        tokio::spawn(work.in_current_span()).await.map_err(|e| AreaError::internal(e.to_string()))??;
        Ok(sent_at)
    }

    async fn both_calls(&self, id: &Id, l: &Id, call: &RegisterAgain, moved: bool) -> AreaResult<()> {
        let mut went = self.engine.way.register_again(self.turn, call).await;
        if matches!(&went, Again::Stopped(t) if t.kind == Kind::SignedOut) {
            went = match self.renew().await {
                Ok(_) => self.engine.way.register_again(self.turn, call).await,
                Err(t) => Again::Stopped(t),
            };
            // A second no with a sign-in that is good is a no to this call.
            if let Again::Stopped(t) = &went {
                if t.kind == Kind::SignedOut && t.says.is_none() && self.renew().await.is_ok() {
                    went = Again::Stopped(t.clone().only_here());
                }
            }
        }
        let nothing_sent = || {
            self.engine.registered.lock().unwrap().remove(id.as_str());
            self.no_longer_unfinished(id);
        };
        let (unregistered, mut second) = match went {
            Again::Stopped(t) => {
                nothing_sent();
                let why = AreaError::from(t);
                let m = why.message.replace(" Nothing was changed.", "");
                return Err(AreaError { message: format!("{m} Nothing was changed."), ..why });
            }
            Again::Went { unregistered, second } => (unregistered, second),
        };
        if matches!(&second, Err(t) if t.kind == Kind::SignedOut) {
            // The sign-in ran out between the two. Quietly again, and the second call once more.
            second = match self.renew().await {
                Ok(_) => self.engine.way.ask(self.turn, &Call::Register(call.registration().clone()), Tries::Once).await,
                Err(t) => Err(t),
            };
        }
        let Err(t) = second else { return Ok(()) };
        if !t.clear() {
            // It may have worked: the account will say.
            return Ok(());
        }
        if t.kind == Kind::Already && !unregistered {
            // The first step may not have arrived, or its answer got lost: only the account knows. The note stays until
            // the account says registered.
            self.engine.registered.lock().unwrap().remove(id.as_str());
            self.stale(&[&format!("controllers:{l}"), &format!("account:{l}"), &format!("detail:{id}")]);
            let is = self.look_at(l, id, true).await.ok().and_then(|c| c.registered.is);
            if is == Some(true) && moved {
                self.done_with(id);
                return Err(AreaError::new(502, "not_clear", "OvrC did not answer the first step, and its account still says registered. So the controller is probably still on the account it was on. Wait some minutes, press Refresh and look again. Your project was not touched."));
            }
            if is == Some(true) {
                self.done_with(id);
                return Err(AreaError::new(502, "not_clear", "OvrC did not answer clearly, but the account says that this controller is registered now. There is nothing left to do."));
            }
            let account = if is == Some(false) { "The account still says not registered." } else { "What the account says is not known right now." };
            return Err(AreaError::new(502, "not_clear", format!("It is not clear whether the controller was unregistered: OvrC did not answer the first step, and called it registered already in the second. {account} Remote access may be off. Wait some minutes, press Refresh and look again. Your project was not touched.")));
        }
        // The controller is clean now: the plain registration is the way, and a person presses it.
        self.engine.registered.lock().unwrap().remove(id.as_str());
        self.engine.already.lock().unwrap().retain(|k, _| k.0 != id.as_str());
        let numbers = t.numbers();
        let is = if unregistered { "is" } else { "may be" };
        let why = not_registered(t, false).message;
        Err(AreaError::new(502, "unregistered_only", format!("The controller {is} unregistered now, and registering it again did not work: {why} Your project was not touched. Remote access is off until it is registered. Press \"Register\" to try again.")).with_detail(numbers))
    }

    // --------------------------------------------------------------- the 10-digit code

    /// The second way, with the 10-digit code, goes over the controller's own line, not over OvrC: `account_ask` and
    /// `account_answer` of the area tools do it (Tools > Account Services). Whoever asks here is sent there.
    pub fn register_code(&self, a: &Args) -> AreaResult {
        let code: String = a.str("code_secret")?.chars().filter(|c| !matches!(c, ' ' | '-')).collect();
        if code.len() != 10 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(AreaError::bad_request("The registration code has exactly 10 digits."));
        }
        Err(AreaError::new(501, "elsewhere", "The 10-digit code is entered under Tools > Account Services, on the controller's own line (account_ask of the area tools asks the person for it). Nothing was sent."))
    }
}

/// What is known before a registration, and what is in the way.
struct Ready {
    c: Controller,
    account: Option<Account>,
    /// The name OvrC has for the account of this house.
    house: Option<String>,
    needs: Option<&'static str>,
    why: Option<(&'static str, String)>,
}
impl Ready {
    /// What the yes was said to. Another answer now: ask again.
    fn facts(&self) -> String {
        format!("{:?} {:?} {:?} {:?}", self.c.director.is, self.c.registered.is, self.c.role, self.account)
    }
    fn told(&self) -> Option<Value> {
        self.account.as_ref().map(|x| x.told(self.house.as_deref()))
    }
    /// The call, when nothing is in the way and nothing has changed since the yes. `said`: `None` in a practice run.
    fn registration(&self, id: &Id, said: Option<String>) -> AreaResult<Registration> {
        if let Some((code, why)) = &self.why {
            return Err(AreaError::new(409, *code, format!("{why} Nothing was sent.")));
        }
        if said.is_some_and(|s| s != self.facts()) {
            return Err(AreaError::conflict("Something changed. Look again. Nothing was sent."));
        }
        let account = self.account.as_ref().ok_or_else(|| AreaError::bad_request(PICK))?.id.clone();
        Ok(Registration { device: id.clone(), account })
    }
}

/// Why the two steps should not go out from here now: between them the house has no remote access.
fn not_safe(c: &Controller, backup: bool) -> Option<(&'static str, &'static str)> {
    if !c.this_one {
        Some(("not_connected", "Connect to this controller in the program first, on the house's own network."))
    } else if c.remote {
        Some(("remote", "You are connected to this controller as a Remote System. This step ends remote access until it has worked, so do it on the house's own network."))
    } else if !backup {
        Some(("needs_backup", "Make a backup first. It has to be complete, of this controller, and not older than an hour."))
    } else {
        None
    }
}

fn is_code(c: &str) -> bool {
    !c.is_empty() && c.len() <= 64 && !c.chars().any(char::is_control)
}
fn about(what: &str, id: &Id, l: &Id, account: &str) -> String {
    format!("{what} {id} {l} {account}")
}
fn picked(a: &Args) -> AreaResult<String> {
    a.opt_str("account")?.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(|| AreaError::bad_request(PICK))
}

/// Something went wrong before the registration was sent: said in so many words, or somebody waits for it.
fn not_sent(e: AreaError) -> AreaError {
    if e.code == "not_signed_in" || e.message.contains("Nothing was sent") {
        return e;
    }
    let m = e.message.replace(" Nothing was changed.", "");
    AreaError { status: 502, code: "not_sent".into(), message: format!("{m} Nothing was sent."), ..e }
}

/// Why a registration did not work, in plain words. `alone`: it was the only step, so that nothing was changed.
fn not_registered(t: Trouble, alone: bool) -> AreaError {
    let numbers = t.numbers();
    if let Some(e) = t.says {
        return e;
    }
    let same = if alone { " Nothing was changed as far as OvrC says." } else { "" };
    let (status, code, says) = match t.kind {
        Kind::CannotTalk => (502, "device_unreachable", format!("OvrC could not talk to the controller. Usually Director is not running.{same}")),
        Kind::Busy => (429, "busy", format!("OvrC has too much to do right now.{same} Try it again in a minute.")),
        Kind::ControllerRefused => (502, "controller_refused", "The controller refused OvrC.".into()),
        Kind::OtherAccount => (409, "other_account", "This controller still belongs to another Control4 account. Its last owner has to release it at customer.control4.com, My System, Unregister. Control4 does not do that for the new owner.".into()),
        Kind::NotAllowed => (403, "not_allowed", "Your OvrC account may not register controllers.".into()),
        Kind::BadQuestion => (502, "account_refused", format!("OvrC did not accept this account ({}/{}).", t.http, t.code)),
        Kind::CannotDo => (501, "device_cannot", "This controller cannot be registered this way.".into()),
        Kind::NoAnswer => (504, "no_clear_answer", "No answer from OvrC. It may have been registered all the same.".into()),
        _ => return unclear(t),
    };
    AreaError::new(status, code, says).with_detail(numbers)
}

/// The accounts in OvrC's answer, by name.
fn accounts_in(v: &Value) -> AreaResult<Vec<Account>> {
    let rows = rows(v, &["data", "items", "accounts"])?;
    let mut out: Vec<Account> = rows
        .iter()
        .filter_map(|r| Some(Account { id: text(r, "csAccountId")?, name: text(r, "csAccountName").unwrap_or_else(|| "Account without a name".into()), common_name: text(r, "commonName") }))
        .collect();
    if !rows.is_empty() && out.is_empty() {
        return Err(Trouble::new(Kind::Strange).into());
    }
    out.sort_by_key(|a| (a.name.to_lowercase(), a.id.clone()));
    Ok(out)
}

/// Is this controller registered? From the account of the location and from nothing else. The second:
/// the account has another controller. `sent`: a registration was sent from here.
fn account_state(got: Option<&Got>, macs: &std::collections::HashSet<String>, id: &Id, sent: bool) -> (State, bool) {
    let at = got.map_or_else(now, |g| g.at);
    let s = |is, says: &str| State::new(is, says, THE_ACCOUNT, at);
    let Some(g) = got.filter(|g| g.v.is_object()) else { return (s(None, "Not known"), false) };
    let a = &g.v["account"];
    if a.is_null() {
        return (s(Some(false), "No"), false);
    }
    match yes_no(a.get("hasRegisteredController")) {
        None => (s(None, "Not known"), false),
        Some(false) => (s(Some(false), "No"), false),
        Some(true) => {
            let (named, by_id) = (text(a, "commonName"), text(a, "controllerId"));
            let theirs = named.as_deref().and_then(|c| c.rsplit('_').next()).and_then(house::mac);
            if by_id.as_deref() == Some(id.as_str()) || theirs.as_ref().is_some_and(|m| macs.contains(m)) {
                return (s(Some(true), "Yes"), false);
            }
            match (named, theirs) {
                // Without its own addresses nobody can tell whom the account means.
                (_, Some(_)) if !macs.is_empty() => (s(Some(false), "No. The account of this house has another controller"), true),
                (None, _) if sent => (s(Some(true), "Yes"), false),
                _ => (s(None, "Not known: the account has a controller, but does not say which one"), false),
            }
        }
    }
}

/// The newest backup in the list that "Register again" may rely on.
fn backup_in(list: &Value, now: chrono::NaiveDateTime) -> Option<Value> {
    let good = |b: &&Value| {
        let made = b["made"].as_str().and_then(|m| chrono::NaiveDateTime::parse_from_str(m, "%Y-%m-%dT%H:%M:%S").ok());
        let age = made.map(|m| (now - m).num_seconds());
        // Some seconds ahead is the same clock, looked at twice.
        b["origin"] == "this" && b["complete"] == true && b["copy"] != true && b["partial"] != true && age.is_some_and(|a| (-5..=FRESH).contains(&a))
    };
    let b = list["backups"].as_array()?.iter().filter(good).max_by_key(|b| b["made"].as_str().unwrap_or("").to_string())?;
    Some(json!({ "name": b["name"], "made": b["made"] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_counts_only_when_it_is_whole_fresh_and_of_this_controller() {
        let now = chrono::NaiveDateTime::parse_from_str("2026-01-02T12:00:00", "%Y-%m-%dT%H:%M:%S").unwrap();
        let one = |k: &str, v: Value| {
            let mut b = json!({ "name": "a", "made": "2026-01-02T11:30:00", "origin": "this", "complete": true, "partial": false });
            b[k] = v;
            backup_in(&json!({ "backups": [b] }), now)
        };
        assert_eq!(one("name", json!("b")), Some(json!({ "name": "b", "made": "2026-01-02T11:30:00" })));
        for (k, v) in [("made", json!("2026-01-02T10:59:59")), ("made", json!("2026-01-02T13:00:00")), ("made", Value::Null), ("origin", json!("other")), ("origin", json!("unknown")), ("complete", json!(false)), ("copy", json!(true)), ("partial", json!(true))] {
            assert_eq!(one(k, v.clone()), None, "{k} {v}");
        }
        assert_eq!(backup_in(&json!({}), now), None);
    }
}
