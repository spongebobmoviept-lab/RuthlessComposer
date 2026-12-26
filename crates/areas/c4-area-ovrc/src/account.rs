//! The OvrC account: signing in with email and password, the code, signing in again by itself, the way
//! out over the browser, and the key of the web app. `native/OVRC.md`, section 2.
//!
//! the owner decided on Dec 23 that the password is kept (in the system's password store, [`crate::store`])
//! and that the program signs in again by itself. What must never happen is a loop: after one sign-in
//! that did not work, none runs by itself until a person has signed in ([`Stopped`]). Only when OvrC said
//! nothing about the password at all is there one more try, a minute later ([`Quiet`]).

use crate::store::{Closed, Kept, Step, Stopped, Token, Who};
use crate::way::Keys;
use crate::way::Tries;
use crate::wire::{self, Call, Kind, Next, Rest, Secret, Trouble};
use crate::{now, Desk, Renewed, KEY};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use regex::Regex;
use std::sync::atomic::Ordering;
use std::sync::LazyLock;
use std::time::Duration;
use tokio::time::Instant;
use tracing::Instrument;

/// How long a question for a code is good.
const HALF: Duration = Duration::from_secs(600);
/// A program beside this one may have signed in: look again after this time, while nobody is.
const LOOK_AGAIN: Duration = Duration::from_secs(10);
/// A token that is refused this soon counts as a second failure (milliseconds).
const TOO_SOON: u64 = 5 * 60 * 1000;
/// After a quiet sign-in without an answer, the next one waits this long.
const PAUSE: Duration = Duration::from_secs(60);
/// So many quiet sign-ins without an answer, and a person has to press the button.
const UNANSWERED: u8 = 2;
/// Answers with one more step, in one sign-in.
const ROUNDS: u8 = 5;

/// What is known of the account in this run.
#[derive(Default)]
pub struct Account {
    /// When the store was looked at last, and what was in it.
    looked: Option<Instant>,
    seen: Option<Kept>,
    /// This computer has a password store.
    store: bool,
    /// The switch "Keep me signed in on this computer" was off.
    no_keep: bool,
    /// It is in the store.
    in_store: bool,
    /// Email, password, token, key and device token, in memory. With the switch off, without the password.
    pub kept: Kept,
    half: Option<Half>,
    quiet: Quiet,
}

/// Quiet sign-ins to which nobody said yes or no: the internet was away, or OvrC was down. In memory only, so
/// that a bad quarter of an hour does not sign anybody out for good.
#[derive(Default)]
struct Quiet {
    failed: u8,
    not_before: Option<Instant>,
    stopped: Option<Stopped>,
}

/// A sign-in of a person that is not finished. In memory only.
#[derive(Clone)]
struct Half {
    email: String,
    password: Secret,
    keep: bool,
    key: Secret,
    device: Option<Secret>,
    /// The step that waits, until when.
    action: Option<(Secret, Instant)>,
    phone: Option<String>,
    /// New terms wait for a yes: its number, until when.
    terms: Option<(Secret, Instant)>,
    rounds: u8,
}
impl Half {
    fn keys(&self) -> Keys {
        Keys { token: Secret::default(), key: self.key.clone(), device: self.device.clone() }
    }
    fn login(&self) -> Call {
        Call::Login { email: self.email.clone(), password: self.password.clone() }
    }
    /// The code card says where the code went. Only the last digits, whatever stands before them.
    fn how(&self) -> String {
        let digits: String = self.phone.as_deref().unwrap_or("").chars().rev().take_while(char::is_ascii_digit).take(4).collect();
        match digits.is_empty() {
            true => "OvrC sent a code.".into(),
            false => format!("OvrC sent a code to the phone that ends in {}.", digits.chars().rev().collect::<String>()),
        }
    }
}

const WANTS_CODE: &str = "OvrC wants a code to go on.";
const NEW_TERMS: &str = "OvrC has new terms. Read them here and accept them, or do it on OvrC's own page. Then press \"Sign in again\".";
const SOMETHING: &str = "OvrC wants something more that this program does not know. Do it on OvrC's own page, then press \"Sign in again\".";
const NOT_ANY_MORE: &str = "OvrC did not accept the kept password any more. Type it again.";
const NO_ANSWER: &str = "OvrC did not answer when the program signed in again.";
const IN_A_MINUTE: &str = "The program could not sign in to OvrC again just now. You are still signed in.";
const NOT_ACCEPTED: &str = "OvrC did not accept this email and password.";
const NOBODY: &str = "Nobody is signed in to OvrC. A person signs in, in the program: the tab OvrC.";
const BROWSER: &str = "OvrC only lets a web browser sign in right now, not this program. It is not your password. Try it again later. Until then, use OvrC in the browser.";
const NO_WAY: &str = "The program cannot reach OvrC from this computer right now. Check that it is online, then press Sign in again.";
const NO_KEY: &str = "OvrC's web page looks different now, and the program did not find what it needs to sign in. No password was sent. Until the program is brought up to date, use OvrC in the browser.";

fn stop(step: Step, why: &str) -> Stopped {
    Stopped { step, why: why.into() }
}
fn refused(says: Option<String>, m: &str) -> AreaError {
    AreaError::new(401, "sign_in_refused", m).with_detail(json!({ "ovrc_says": says }))
}
fn same(a: Option<&str>, b: &str) -> bool {
    a.is_some_and(|a| a.trim().eq_ignore_ascii_case(b.trim()))
}

impl Account {
    pub(crate) fn email(&self) -> Option<String> {
        self.kept.who.email.clone()
    }
    fn on(&self) -> bool {
        self.half.is_none() && self.stopped().is_none() && (!self.kept.token.token.is_empty() || self.can_again())
    }
    /// Email and password are at hand.
    fn can_again(&self) -> bool {
        self.kept.who.email.is_some() && self.kept.who.password.is_some()
    }
    fn keys(&self) -> Keys {
        Keys { token: self.kept.token.token.clone(), key: self.kept.token.key.clone(), device: self.kept.device.clone() }
    }
    fn stopped(&self) -> Option<&Stopped> {
        self.kept.who.stopped.as_ref().or(self.quiet.stopped.as_ref())
    }
}

impl Desk {
    /// Look in the store before anything else, and again now and then while nobody is signed in.
    pub async fn wake(&self) {
        let e = &self.engine;
        let _one = e.waking.lock().await;
        let first = {
            let a = e.account.lock().unwrap();
            if a.looked.is_some_and(|t| a.on() || a.half.is_some() || t.elapsed() < LOOK_AGAIN) {
                return;
            }
            a.looked.is_none()
        };
        let turn = e.way.turn();
        let found = e.store.load().await;
        // While somebody signs in or out, what the store says is already old.
        let Ok(_free) = (if first { Ok(None) } else { e.signing.try_lock().map(Some) }) else { return };
        let mut a = e.account.lock().unwrap();
        a.looked = Some(Instant::now());
        a.store = found.is_ok();
        if e.way.turn() != turn {
            return;
        }
        if let Ok(Some(k)) = found {
            if a.seen.as_ref() != Some(&k) {
                self.adopt(&mut a, k);
            }
        }
    }

    /// Take what the store has, as it is.
    fn adopt(&self, a: &mut Account, mut k: Kept) {
        a.quiet = Quiet::default();
        a.seen = Some(k.clone());
        // An earlier build wrote this one down: no reason to stay signed out.
        k.who.stopped = k.who.stopped.filter(|s| s.why != NO_ANSWER);
        a.in_store = true;
        a.no_keep = false;
        a.kept = k;
        if a.on() && !a.kept.token.token.is_empty() {
            self.engine.way.renewed(a.keys());
        }
    }

    /// Something is wanted from the person first: say so before anything is asked.
    pub fn need_account(&self) -> AreaResult<()> {
        if self.engine.account.lock().unwrap().on() { Ok(()) } else { Err(self.wanted()) }
    }

    /// `not_signed_in`, with what is wanted.
    fn wanted(&self) -> AreaError {
        let a = self.engine.account.lock().unwrap();
        let (step, why) = match (a.stopped(), a.half.is_some()) {
            (Some(s), _) => (Some(s.step), s.why.clone()),
            (None, true) => (Some(Step::Code), WANTS_CODE.into()),
            _ => (None, NOBODY.into()),
        };
        AreaError::new(401, "not_signed_in", why).with_detail(json!({ "step": step.map(Step::key) }))
    }

    /// Asks nobody.
    pub fn status(&self) -> Value {
        let a = self.engine.account.lock().unwrap();
        let on = a.on();
        let step = a.stopped().map(|s| s.step).or(a.half.as_ref().map(|_| Step::Code));
        json!({
            "signed_in": on,
            "signing": self.engine.busy_signing.load(Ordering::SeqCst),
            "questions": self.open_questions(),
            "user": a.half.as_ref().map(|h| h.email.clone()).or(a.kept.who.email.clone()),
            "since": on.then_some(a.kept.who.since),
            "step": step.map(Step::key),
            "why": a.stopped().map(|s| s.why.clone()).or(a.half.as_ref().map(|_| WANTS_CODE.to_string())),
            "browser_only": a.stopped().is_some_and(|s| s.why == BROWSER),
            "keep": a.half.as_ref().map_or(!a.no_keep, |h| h.keep),
            "kept_in": if a.in_store { Some(self.engine.store.place()) } else if on { Some("memory") } else { None },
            "store": a.store,
            "store_is": self.engine.store.place(),
            "dealer_code": self.dealer().is_some(),
            "takeovers": self.jobs().iter().map(|j| json!({ "job": j.job, "searching": j.waits() })).collect::<Vec<_>>(),
            "unfinished": self.unfinished().map(|u| json!({ "device": u.device, "location": u.location })),
            "password_way": true,
            "second_step": step == Some(Step::Code),
        })
    }

    fn told(&self) {
        self.ctx.emit(KEY, "account", json!({ "signed_in": self.engine.account.lock().unwrap().on(), "signing": self.engine.busy_signing.load(Ordering::SeqCst) }));
    }

    /// Write down what is in memory now, if it is kept in the store.
    async fn save(&self) {
        let k = {
            let mut a = self.engine.account.lock().unwrap();
            if a.no_keep {
                return;
            }
            a.seen = Some(a.kept.clone());
            a.kept.clone()
        };
        let ok = self.engine.store.save(k).await;
        let mut a = self.engine.account.lock().unwrap();
        (a.store, a.in_store) = (ok.is_ok(), ok.is_ok());
    }

    /// Signed in. Now, and not before, everything is kept.
    async fn finish(&self, h: Half, token: Secret) -> AreaResult {
        let k = Kept {
            who: Who { email: Some(h.email), password: Some(h.password), since: now(), stopped: None },
            token: Token { token, key: h.key, at: now() },
            device: h.device,
        };
        self.start(k, h.keep).await
    }

    async fn start(&self, mut k: Kept, keep: bool) -> AreaResult {
        self.same_turn()?;
        if !keep {
            // The password was for this one sign-in.
            k.who.password = None;
        }
        {
            let mut a = self.engine.account.lock().unwrap();
            a.kept = k;
            a.no_keep = !keep;
            a.half = None;
            a.quiet = Quiet::default();
            a.looked = Some(Instant::now());
            self.engine.way.set(Some(a.keys()));
        }
        self.forget_answers();
        if keep {
            self.save().await;
        } else {
            // Nothing is written, and nothing of an earlier sign-in stays either.
            let _ = self.engine.store.clear().await;
            let mut a = self.engine.account.lock().unwrap();
            (a.in_store, a.seen) = (false, None);
        }
        self.told();
        Ok(self.status())
    }

    /// Somebody signed out, or in, while this was on its way.
    fn same_turn(&self) -> AreaResult<()> {
        if self.engine.way.turn() == self.turn { Ok(()) } else { Err(AreaError::conflict("Somebody signed in or out meanwhile. Look at the tab OvrC.")) }
    }

    /// It does not go on by itself. The token is over; what may be tried again stays.
    async fn halt(&self, s: Stopped, half: Option<Half>) {
        {
            let mut a = self.engine.account.lock().unwrap();
            if s.step == Step::Password {
                a.kept.who.password = None;
            }
            a.kept.token.token = Secret::default();
            a.kept.who.stopped = Some(s);
            a.half = half;
        }
        if self.engine.account.lock().unwrap().in_store {
            self.save().await;
        }
        self.told();
    }

    // --------------------------------------------------------------- again, by itself

    /// The token is over. Get another one, once, quietly. All who run into the same 401 wait here for one.
    /// On a task of its own: whoever asked may go away, and what came out has to be written down all the same.
    pub async fn renew(&self) -> Result<Renewed, Trouble> {
        let d = self.clone();
        let done = tokio::spawn(async move { d.renew_now().await }.in_current_span()).await;
        match done {
            Ok(Some(r)) => Ok(r),
            // Still signed in, only without an answer: not the same as signed out. The call that ran into it was
            // refused, so a change did not happen.
            _ if self.same_turn().is_ok() && self.need_account().is_ok() => Err(Trouble::said(Kind::NotSent, AreaError::new(504, "no_answer", IN_A_MINUTE))),
            _ => Err(Trouble::said(Kind::SignedOut, self.wanted())),
        }
    }

    async fn renew_now(&self) -> Option<Renewed> {
        let e = &self.engine;
        let _one = e.signing.lock().await;
        if e.way.turn() != self.turn {
            return None;
        }
        if e.way.has_token() {
            return Some(Renewed::Signed);
        }
        let (was, in_store, seen) = {
            let a = e.account.lock().unwrap();
            if !a.on() {
                return None;
            }
            (a.kept.clone(), a.in_store, a.seen.clone())
        };
        if in_store {
            // Another window of the program may have signed in already, or stopped, or signed out.
            match e.store.load().await {
                Ok(Some(k)) if seen.as_ref() != Some(&k) && (k.who.stopped.is_some() || (!k.token.token.is_empty() && k.token.token != was.token.token)) => {
                    if e.way.turn() != self.turn {
                        return None;
                    }
                    self.adopt(&mut e.account.lock().unwrap(), k);
                    self.told();
                    if e.way.has_token() {
                        return Some(Renewed::Signed);
                    }
                    if !e.account.lock().unwrap().on() {
                        return None;
                    }
                }
                Ok(None) => {
                    if e.way.turn() == self.turn {
                        e.way.set(None);
                        *e.account.lock().unwrap() = Account { looked: Some(Instant::now()), store: true, ..Default::default() };
                        self.forget_answers();
                        self.told();
                    }
                    return None;
                }
                _ => {}
            }
        }
        let new = now().saturating_sub(was.token.at) < TOO_SOON;
        if !was.token.token.is_empty() {
            // Is it over at all? One call that says no (a page of OvrC that is out of order) is no reason to sign in.
            let keys = Keys { token: was.token.token.clone(), key: was.token.key.clone(), device: was.device.clone() };
            let me = e.way.ask_with(&keys, &Call::Me).await;
            if self.same_turn().is_err() {
                return None;
            }
            match me.as_ref().map_err(|t| t.kind) {
                Ok(_) | Err(Kind::NotAllowed) => {
                    e.way.renewed(keys);
                    return Some(Renewed::WasGood);
                }
                Err(Kind::NoAnswer | Kind::Busy) => return None,
                Err(Kind::SignedOut) => {}
                // Not a clear word about the sign-in. A new one is not replaced for that.
                Err(_) if new => {
                    e.way.renewed(keys);
                    return Some(Renewed::WasGood);
                }
                Err(_) => {}
            }
        }
        let (Some(email), Some(password)) = (was.who.email.clone(), was.who.password.clone()) else {
            self.halt(stop(Step::Password, "The sign-in to OvrC has run out. Sign in again."), None).await;
            return None;
        };
        if !was.token.token.is_empty() && new {
            self.halt(stop(Step::Again, "OvrC ended the new sign-in right away."), None).await;
            return None;
        }
        if e.account.lock().unwrap().quiet.not_before.is_some_and(|t| t > Instant::now()) {
            return None;
        }
        e.busy_signing.store(true, Ordering::SeqCst);
        self.told();
        let good = self.renew_with(email, password, was).await;
        e.busy_signing.store(false, Ordering::SeqCst);
        self.told();
        good.then_some(Renewed::Signed)
    }

    /// Nobody said anything about the password. Once more in a minute; after that a person has to press the button,
    /// or the program is opened again. Nothing of this is written down.
    fn unanswered(&self) {
        let mut a = self.engine.account.lock().unwrap();
        a.quiet.failed += 1;
        a.quiet.not_before = Some(Instant::now() + PAUSE);
        if a.quiet.failed >= UNANSWERED {
            a.quiet.stopped = Some(stop(Step::Again, NO_ANSWER));
        }
    }

    /// The one quiet sign-in.
    async fn renew_with(&self, email: String, password: Secret, was: Kept) -> bool {
        let key = match self.find_key().await {
            Ok(k) => k,
            Err(_) => {
                if self.same_turn().is_ok() {
                    self.unanswered();
                }
                return false;
            }
        };
        let mut h = Half { email, password, keep: true, key, device: was.device, action: None, phone: None, terms: None, rounds: 1 };
        let (device, next) = self.engine.way.sign(&h.keys(), &h.login(), &[&h.email, h.password.as_str()]).await;
        if self.same_turn().is_err() {
            return false;
        }
        h.device = device.or(h.device);
        {
            let mut a = self.engine.account.lock().unwrap();
            a.kept.device = h.device.clone();
            a.kept.token.key = h.key.clone();
        }
        match next {
            Next::In(token) => {
                {
                    let mut a = self.engine.account.lock().unwrap();
                    (a.kept.token.token, a.kept.token.at) = (token, now());
                    a.quiet = Quiet::default();
                    self.engine.way.renewed(a.keys());
                }
                if self.engine.account.lock().unwrap().in_store {
                    self.save().await;
                }
                return true;
            }
            // No code is sent now, or his phone would ring because somebody looked at something at night.
            Next::Code { action, phone } => {
                (h.action, h.phone) = (Some((action, Instant::now() + HALF)), phone);
                self.halt(stop(Step::Code, WANTS_CODE), Some(h)).await;
            }
            Next::Terms { action } => {
                h.terms = Some((action, Instant::now() + HALF));
                self.halt(stop(Step::Terms, NEW_TERMS), Some(h)).await;
            }
            Next::Other => self.halt(stop(Step::Other, SOMETHING), None).await,
            Next::Refused(_) => self.halt(stop(Step::Password, NOT_ANY_MORE), None).await,
            Next::Browser => self.halt(stop(Step::Again, BROWSER), None).await,
            _ => self.unanswered(),
        }
        false
    }

    // --------------------------------------------------------------- a person signs in

    pub async fn sign_in(&self, a: &Args) -> AreaResult {
        let _one = self.engine.signing.lock().await;
        self.same_turn()?;
        let (email, password) = (a.opt_str("email")?.map(str::trim).filter(|s| !s.is_empty()), a.opt_str("password")?.filter(|s| !s.is_empty()));
        let keep = a.opt_bool("keep")?;
        let mut h = match (email, password) {
            (Some(e), Some(p)) => {
                let acc = self.engine.account.lock().unwrap();
                // The device token belongs to a person: not sent along for another one.
                let device = match &acc.half {
                    Some(h) if same(Some(&h.email), e) => h.device.clone(),
                    _ => acc.kept.device.clone().filter(|_| same(acc.kept.who.email.as_deref(), e)),
                };
                Half { email: e.into(), password: Secret::new(p), keep: keep.unwrap_or(true), key: Secret::default(), device, action: None, phone: None, terms: None, rounds: 0 }
            }
            (None, None) if a.bool_or("again", false)? => self.once_more().ok_or_else(|| AreaError::bad_request("Type the email and the password."))?,
            _ => return Err(AreaError::bad_request("The email and the password are both needed.")),
        };
        h.keep = keep.unwrap_or(h.keep);
        self.begin_sign_in(h).await
    }

    /// The sign-in from the start, with what is still held or kept.
    fn once_more(&self) -> Option<Half> {
        let a = self.engine.account.lock().unwrap();
        if let Some(h) = &a.half {
            return Some(Half { action: None, terms: None, rounds: 0, ..h.clone() });
        }
        Some(Half {
            email: a.kept.who.email.clone()?,
            password: a.kept.who.password.clone()?,
            keep: !a.no_keep,
            key: Secret::default(),
            device: a.kept.device.clone(),
            action: None,
            phone: None,
            terms: None,
            rounds: 0,
        })
    }

    /// `v1/users/login`, once.
    async fn begin_sign_in(&self, mut h: Half) -> AreaResult {
        // Without the key no password goes out.
        h.key = self.find_key().await?;
        let answer = self.engine.way.sign(&h.keys(), &h.login(), &[&h.email, h.password.as_str()]).await;
        self.go_on(h, answer, false).await
    }

    /// The loop of a sign-in, one answer at a time: what is next?
    async fn go_on(&self, mut h: Half, (device, next): (Option<Secret>, Next), code: bool) -> AreaResult {
        self.same_turn()?;
        h.device = device.or(h.device);
        h.rounds += 1;
        match next {
            Next::In(token) => self.finish(h, token).await,
            Next::Code { action, phone } if h.rounds <= ROUNDS => {
                h.action = Some((action, Instant::now() + HALF));
                h.phone = phone.or(h.phone);
                self.send_code(h, false).await
            }
            Next::Terms { action } => {
                (h.action, h.terms) = (None, Some((action, Instant::now() + HALF)));
                self.hold(h, stop(Step::Terms, NEW_TERMS)).await
            }
            Next::Other => self.hold(h, stop(Step::Other, SOMETHING)).await,
            // The same step goes on: the person can type the code once more.
            Next::Refused(says) if code => Err(refused(says, "OvrC did not accept this code.")),
            Next::Refused(says) => {
                let kept = {
                    let a = self.engine.account.lock().unwrap();
                    a.kept.who.password.as_ref() == Some(&h.password) && same(a.kept.who.email.as_deref(), &h.email)
                };
                if kept {
                    self.halt(stop(Step::Password, NOT_ANY_MORE), None).await;
                } else {
                    // What was typed is not kept. An unfinished one with the same password is over too.
                    let mut a = self.engine.account.lock().unwrap();
                    if a.half.as_ref().is_some_and(|o| o.password == h.password) {
                        a.half = None;
                        a.kept.who.stopped = None;
                    }
                }
                Err(refused(says, NOT_ACCEPTED))
            }
            Next::Browser => Err(AreaError::new(502, "browser_wanted", BROWSER)),
            Next::NoAnswer => Err(Trouble::new(Kind::NoAnswer).into()),
            Next::Busy => Err(Trouble::new(Kind::Busy).into()),
            _ => Err(Trouble::new(Kind::Strange).into()),
        }
    }

    /// A person's sign-in waits for the person. Nothing of it goes into the store before it is finished.
    async fn hold(&self, h: Half, s: Stopped) -> AreaResult {
        self.same_turn()?;
        {
            let mut a = self.engine.account.lock().unwrap();
            // The one from before is not used beside it.
            a.kept.token.token = Secret::default();
            a.kept.who.stopped = Some(s);
            a.quiet = Quiet::default();
            a.half = Some(h);
        }
        if self.engine.way.has_token() {
            self.engine.way.set(None);
            self.forget_answers();
        }
        self.told();
        Ok(self.status())
    }

    /// Ask OvrC for a code, once. `asked`: a person pressed "Send a new code".
    async fn send_code(&self, mut h: Half, asked: bool) -> AreaResult {
        let Some((action, _)) = h.action.clone() else { return Err(Trouble::new(Kind::Strange).into()) };
        let (device, next) = self.engine.way.sign(&h.keys(), &Call::SendCode { action: action.clone() }, &[&h.email, h.password.as_str(), action.as_str()]).await;
        self.same_turn()?;
        h.device = device.or(h.device);
        let sent = match &next {
            Next::Fine => Ok(true),
            Next::Code { action, phone } => {
                h.action = Some((action.clone(), Instant::now() + HALF));
                h.phone = phone.clone().or(h.phone);
                Ok(true)
            }
            Next::Browser => Err(AreaError::new(502, "browser_wanted", BROWSER)),
            Next::Refused(says) if asked => Err(refused(says.clone(), "OvrC did not send a new code.")),
            Next::Busy if asked => Err(Trouble::new(Kind::Busy).into()),
            Next::NoAnswer if asked => Err(Trouble::new(Kind::NoAnswer).into()),
            _ => Ok(false),
        };
        // It is not known whether the login sent one already: the card comes up in any case.
        let how = if sent == Ok(true) { h.how() } else { "OvrC did not say that it sent a code. If none comes, press \"Send a new code\".".into() };
        let mut out = self.hold(h, stop(Step::Code, WANTS_CODE)).await?;
        sent?;
        out["how"] = json!(how);
        Ok(out)
    }

    /// The code, or a new one.
    pub async fn sign_in_code(&self, a: &Args) -> AreaResult {
        let _one = self.engine.signing.lock().await;
        self.same_turn()?;
        let half = self.engine.account.lock().unwrap().half.clone();
        let live = half.filter(|h| h.action.as_ref().is_some_and(|x| x.1 > Instant::now()));
        if a.bool_or("again", false)? {
            return match live {
                Some(h) => self.send_code(h, true).await,
                // The half sign-in is over: from the start, without asking for the password.
                None => {
                    let h = self.once_more().ok_or_else(|| AreaError::conflict("This sign-in is over. Sign in with email and password."))?;
                    self.begin_sign_in(h).await
                }
            };
        }
        let code: String = a.opt_str("code_secret")?.unwrap_or("").split_whitespace().collect();
        if code.is_empty() || code.len() > 32 {
            return Err(AreaError::bad_request("Type the code."));
        }
        let h = live.ok_or_else(|| AreaError::conflict("The time for this code is over. Press \"Send me the code\"."))?;
        let action = h.action.as_ref().map(|x| x.0.clone()).unwrap_or_default();
        let answer = self.engine.way.sign(&h.keys(), &Call::VerifyCode { action: action.clone(), code: Secret::new(&code) }, &[&h.email, h.password.as_str(), action.as_str(), &code]).await;
        self.go_on(h, answer, true).await
    }

    pub async fn sign_out(&self) -> AreaResult {
        // First of all: nothing goes out any more, and what is on its way is not written down.
        self.engine.way.set(None);
        let _one = self.engine.signing.lock().await;
        let _two = self.engine.waking.lock().await;
        let old = { let a = self.engine.account.lock().unwrap(); (a.half.is_none() && !a.kept.token.token.is_empty()).then(|| a.keys()) };
        let had = {
            let mut a = self.engine.account.lock().unwrap();
            let (had, store) = (a.in_store, a.store);
            *a = Account { looked: Some(Instant::now()), store, ..Default::default() };
            had
        };
        self.engine.way.set(None);
        self.forget_answers();
        let gone = self.engine.store.clear().await;
        self.told();
        if gone == Err(Closed) && had {
            self.engine.account.lock().unwrap().in_store = true;
            return Err(AreaError::internal("You are signed out, but the password store of this computer did not let go of the sign-in. Unlock it and press \"Sign out\" again."));
        }
        // OvrC is told as well, so that nobody goes on with the old sign-in. It is forgotten here in any case.
        if let Some(keys) = old {
            let call = Call::Rest { what: Rest::SignOut, on: Vec::new(), ask: Vec::new(), body: Some(json!({})) };
            let _ = tokio::time::timeout(Duration::from_secs(5), self.engine.way.sign(&keys, &call, &[])).await;
        }
        Ok(json!({ "signed_in": false }))
    }

    // --------------------------------------------------------------- terms, and a lost password

    /// OvrC's terms and what it does with your data, in words. Also while a sign-in waits for them.
    pub async fn terms(&self) -> AreaResult {
        let (a, b) = self.both_terms().await?;
        let waits = self.engine.account.lock().unwrap().half.as_ref().is_some_and(|h| h.terms.as_ref().is_some_and(|t| t.1 > Instant::now()));
        Ok(json!({ "at": now(), "terms": { "id": a.0, "says": a.1 }, "privacy": { "id": b.0, "says": b.1 }, "wants_yes": waits }))
    }
    async fn both_terms(&self) -> AreaResult<((String, String), (String, String))> {
        let half = self.engine.account.lock().unwrap().half.clone();
        let mut out = Vec::new();
        for (what, id) in [(Rest::Terms, "termsOfServiceId"), (Rest::Privacy, "privacyPolicyId")] {
            let call = Call::Rest { what, on: Vec::new(), ask: Vec::new(), body: None };
            let v = match &half {
                Some(h) => self.engine.way.ask_with(&h.keys(), &call).await,
                None => {
                    self.need_account()?;
                    self.ask(call, Tries::Once).await
                }
            }?;
            out.push(crate::takeover::terms_in(&v, id)?);
        }
        let b = out.pop().unwrap_or_default();
        Ok((out.pop().unwrap_or_default(), b))
    }
    /// The person read them and says yes. Only to the ones that were shown, and only while a sign-in waits for it.
    pub async fn terms_accept(&self, a: &Args) -> AreaResult {
        let _one = self.engine.signing.lock().await;
        self.same_turn()?;
        let half = self.engine.account.lock().unwrap().half.clone();
        let (h, action) = half.and_then(|h| h.terms.clone().filter(|t| t.1 > Instant::now()).map(|t| (h, t.0))).ok_or_else(|| AreaError::conflict("OvrC does not wait for this any more. Press \"Sign in again\"."))?;
        let (t, p) = self.both_terms().await?;
        if a.str("terms")? != t.0 || a.str("privacy")? != p.0 {
            return Err(AreaError::conflict("OvrC has other terms by now. Read them again. Nothing was sent."));
        }
        self.ctx.before_change("OvrC POST v1/users/accepttermsofservice", "termsOfServiceId, privacyPolicyId, nextActionId")?;
        let body = json!({ "termsOfServiceId": t.0, "privacyPolicyId": p.0, "nextActionId": action.as_str() });
        let answer = self.engine.way.sign(&h.keys(), &Call::Rest { what: Rest::TermsYes, on: Vec::new(), ask: Vec::new(), body: Some(body) }, &[&h.email, h.password.as_str(), action.as_str()]).await;
        // As after a code: the answer is the next step of the sign-in. Without one the sign-in begins again.
        match answer {
            (device, Next::Fine) => self.begin_sign_in(Half { action: None, terms: None, device: device.or(h.device.clone()), ..h }).await,
            answer => self.go_on(Half { terms: None, ..h }, answer, false).await,
        }
    }
    /// OvrC mails him a link with which he makes a new password. Works without a sign-in.
    pub async fn password_lost(&self, a: &Args) -> AreaResult {
        let e = crate::takeover::email_of(a.str("email")?)?;
        self.ctx.before_change("OvrC POST v1/users/forgotpassword", "username")?;
        self.without_token(Rest::PasswordLost, json!({ "username": e }), &[&e]).await?;
        Ok(json!({ "sent": true, "says": "OvrC sends a mail if it knows this address. Copy the link in it and put it here, with the new password." }))
    }
    /// The link out of that mail, and the new password.
    pub async fn password_new(&self, a: &Args) -> AreaResult {
        let (link, new) = (a.str("link_secret")?.trim(), a.str("new_secret")?);
        let id = link.split(['?', '&', '#']).find_map(|p| p.strip_prefix("id=")).or_else(|| link.split(['?', '#']).next()?.trim_end_matches('/').rsplit('/').next()).unwrap_or("");
        let id = crate::wire::Ext::new(id).map_err(|_| AreaError::bad_request("This is not the link out of OvrC's mail."))?.to_string();
        if new.chars().count() < 6 || new.len() > 128 {
            return Err(AreaError::bad_request("The new password is too short."));
        }
        self.ctx.before_change("OvrC POST v1/users/forgotpasswordcomplete", "forgotPasswordId, newPassword")?;
        self.without_token(Rest::PasswordNew, json!({ "forgotPasswordId": id, "newPassword": new }), &[&id, new]).await?;
        Ok(json!({ "sent": true, "says": "The new password is set. Sign in with it now." }))
    }
    async fn without_token(&self, what: Rest, body: Value, secrets: &[&str]) -> AreaResult<()> {
        let keys = Keys { token: Secret::default(), key: self.find_key().await?, device: None };
        match self.engine.way.sign(&keys, &Call::Rest { what, on: Vec::new(), ask: Vec::new(), body: Some(body) }, secrets).await.1 {
            Next::Fine => Ok(()),
            Next::Refused(says) => Err(refused(says, "OvrC said no to this.")),
            Next::Browser => Err(AreaError::new(502, "browser_wanted", "OvrC only takes this from a web browser right now. Do it on OvrC's own page.")),
            Next::Busy => Err(Trouble::new(Kind::Busy).into()),
            Next::NoAnswer => Err(Trouble::new(Kind::NoAnswer).into()),
            _ => Err(Trouble::new(Kind::Strange).into()),
        }
    }
    /// He changed it from here, so the kept one is the new one.
    pub(crate) async fn password_is_now(&self, new: Secret) {
        self.engine.account.lock().unwrap().kept.who.password = Some(new);
        if self.engine.account.lock().unwrap().in_store {
            self.save().await;
        }
    }

    // --------------------------------------------------------------- the key

    /// The key of the public web app, read out of its own files at every sign-in. No secret goes there.
    async fn find_key(&self) -> AreaResult<Secret> {
        // Not reaching OvrC is another thing than a web page that changed, and the person is told which. The page
        // of a guest network that wants a sign-in first has none of the scripts, and a file that did not come, or a
        // web page in its place, says nothing about the key.
        let files = self.engine.way.app_file("/").await.map(|page| scripts(&page)).unwrap_or_default();
        let mut read_all = !files.is_empty();
        for f in files {
            match self.engine.way.app_file(&f).await {
                Ok(js) if js.trim_start().starts_with('<') => read_all = false,
                Ok(js) => {
                    if let Some(k) = key_in(&js) {
                        return Ok(Secret::new(k));
                    }
                }
                Err(_) => read_all = false,
            }
        }
        let last = self.engine.account.lock().unwrap().kept.token.key.clone();
        if !last.is_empty() {
            return Ok(last);
        }
        Err(if read_all { AreaError::new(502, "key_not_found", NO_KEY) } else { AreaError::new(502, "cannot_reach", NO_WAY) })
    }

    // --------------------------------------------------------------- the browser

    pub async fn sign_in_paste(&self, a: &Args) -> AreaResult {
        let _one = self.engine.signing.lock().await;
        self.same_turn()?;
        let keys = pasted(a.str("text_secret")?)?;
        // Proved with one read before it is kept.
        let me = self.engine.way.ask_with(&keys, &Call::Me).await.map_err(|t| match t.kind {
            Kind::SignedOut | Kind::BadQuestion | Kind::NotAllowed => refused(None, "OvrC did not accept this sign-in. It may have run out. Sign in at app.ovrc.com again and copy a new line."),
            _ => t.into(),
        })?;
        let k = Kept {
            // No password is in it: when it runs out, it has to be pasted again.
            who: Who { email: who(&me), password: None, since: now(), stopped: None },
            token: Token { token: keys.token, key: keys.key, at: now() },
            device: keys.device,
        };
        self.start(k, a.opt_bool("keep")?.unwrap_or(true)).await
    }
}

/// A name for the signed-in person, when the answer has one.
fn who(me: &Value) -> Option<String> {
    let inner = ["user", "data", "item", "me"].iter().filter_map(|k| me.get(*k));
    std::iter::once(me).chain(inner).find_map(|v| ["email", "userName", "username", "name"].iter().find_map(|k| v.get(*k)?.as_str()).filter(|s| !s.trim().is_empty())).map(str::to_string)
}

/// The script files a page names, only those of the web app itself, twelve at most.
pub(crate) fn scripts(page: &str) -> Vec<String> {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<(script|link)\b([^>]*)>").expect("rule"));
    static AT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?is)\b(src|href|rel|type)\s*=\s*["']?([^"'\s>]+)"#).expect("rule"));
    let (mut out, mut more): (Vec<String>, Vec<String>) = Default::default();
    for t in TAG.captures_iter(page) {
        let get = |n: &str| AT.captures_iter(&t[2]).find(|a| a[1].eq_ignore_ascii_case(n)).map(|a| a[2].to_string());
        let at = if t[1].eq_ignore_ascii_case("script") { get("src") } else { get("href").filter(|_| get("rel").is_some_and(|r| r.eq_ignore_ascii_case("modulepreload"))) };
        let Some(at) = at else { continue };
        let ours = [format!("https://{}/", wire::APP), format!("//{}/", wire::APP)];
        let path = match ours.iter().find_map(|o| at.strip_prefix(o.as_str())) {
            Some(p) => format!("/{p}"),
            None if at.contains("//") || at.contains(':') => continue,
            None => format!("/{}", at.trim_start_matches("./").trim_start_matches('/')),
        };
        // The main script is usually a module: those first.
        let first = t[1].eq_ignore_ascii_case("script") && get("type").is_some_and(|t| t.eq_ignore_ascii_case("module"));
        if first { out.push(path) } else { more.push(path) }
    }
    out.append(&mut more);
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out.truncate(12);
    out
}

/// The key in a script of the web app: `VITE_X_API_KEY:"..."` nearest to the address of the API, or
/// else the header the page sets with it. 40 lower-case letters and digits. (`VITE_INTEROP_X_API_KEY`
/// is another one.) Two different ones equally near: none.
pub(crate) fn key_in(js: &str) -> Option<String> {
    static AT: LazyLock<Regex> = LazyLock::new(|| Regex::new("VITE_API_URL[\"'`]?\\s*:\\s*[\"'`]https://api\\.ovrc\\.com/?[\"'`]").expect("rule"));
    static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new("\\bVITE_X_API_KEY[\"'`]?\\s*:\\s*[\"'`]([a-z0-9]{40})[\"'`]").expect("rule"));
    static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new("defaults\\.headers\\.common\\[[\"'`]X-API-KEY[\"'`]\\]\\s*=\\s*[\"'`]([a-z0-9]{40})[\"'`]").expect("rule"));
    let urls: Vec<usize> = AT.find_iter(js).map(|m| m.start()).collect();
    if urls.is_empty() {
        return None;
    }
    let mut near: Vec<(usize, &str)> = KEY.captures_iter(js).filter_map(|c| Some((urls.iter().map(|u| u.abs_diff(c.get(0).map_or(0, |m| m.start()))).min()?, c.get(1)?.as_str()))).collect();
    if near.is_empty() {
        near = HEADER.captures_iter(js).filter_map(|c| Some((0, c.get(1)?.as_str()))).collect();
    }
    let best = near.iter().map(|n| n.0).min()?;
    let mut keys = near.iter().filter(|n| n.0 == best).map(|n| n.1);
    let one = keys.next()?;
    keys.all(|k| k == one).then(|| one.to_string())
}

/// The two headers, and the device token when there is one, out of a request that was copied in the browser ("Copy as cURL" for bash and for
/// Windows, PowerShell, fetch). Everything else in it is forgotten.
pub(crate) fn pasted(text: &str) -> AreaResult<Keys> {
    static START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bcurl(?:\.exe)?\s|\bInvoke-WebRequest\b|\bfetch\(").expect("rule"));
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)https?://[^\s"'^`]+"#).expect("rule"));
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)["'\s]authorization["']?\s*[:=]\s*["']?\s*Bearer\s+([A-Za-z0-9._~+/=-]+)"#).expect("rule"));
    static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)["'\s]x-api-key["']?\s*[:=]\s*["']?\s*([A-Za-z0-9._~+/=-]+)"#).expect("rule"));
    static DEVICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)["'\s]x-device-token["']?\s*[:=]\s*["']?\s*([A-Za-z0-9._~+/=-]+)"#).expect("rule"));
    // Windows cmd: ^ stands before what is special, and at the end of a line.
    let text = if text.contains("^\"") { text.replace("^\r\n", " ").replace("^\n", " ").replace('^', "") } else { text.replace('`', " ") };
    let starts: Vec<usize> = START.find_iter(&text).map(|m| m.start()).collect();
    let mut ours = false;
    for (i, s) in starts.iter().enumerate() {
        let one = &text[*s..starts.get(i + 1).copied().unwrap_or(text.len())];
        let to_api = ADDRESS.find(one).is_some_and(|a| a.as_str().to_ascii_lowercase().starts_with(&format!("https://{}/", wire::API)));
        if !to_api {
            continue;
        }
        ours = true;
        if let (Some(t), Some(k)) = (TOKEN.captures(one), KEY.captures(one)) {
            return Ok(Keys { token: Secret::new(&t[1]), key: Secret::new(&k[1]), device: DEVICE.captures(one).map(|d| Secret::new(&d[1])) });
        }
    }
    Err(AreaError::bad_request(if ours {
        "This line has no sign-in in it. Click another line to api.ovrc.com and copy again."
    } else {
        "This is not a request to api.ovrc.com. In the browser: F12, Network, click a line to api.ovrc.com, right-click, Copy, Copy as cURL."
    }))
}
