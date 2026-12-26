//! Control4's support page, tech.control4.com: driver documentation, articles and patches, for a dealer who is signed in.
//!
//! The way in was read on Dec 25, 2026 from the public pages, without signing in: the button "Control4 Portal" is a data
//! call that gives an address, the address leads to the dealer portal with a question (SAML), the dealer portal takes the
//! dealer account and its answer is handed to the support page. Up to the password this was tried against the real site.
//! What comes after it, and every answer of a signed-in page, is only known second hand: it is read with care, and
//! what does not fit is said and not guessed.
//!
//! The password is used for one request and never kept. The session lives in memory only. Nothing of either is ever in
//! a log, an answer or an error. The manners are those of [`crate::net`]: one request after the other with half a second
//! between, only what somebody asked for, and answers are kept.

use crate::links::{join, split};
use crate::list::Device;
use crate::net::AGENT;
use crate::page::{entities, escape};
use c4_ctx::c4_core::cloud::{Https, Transport};
use c4_ctx::c4_core::http::{urlencode, Reply, Request};
use c4_ctx::{json, AreaError, AreaResult, Value};
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const HOST: &str = "tech.control4.com";
const HOME: &str = "https://tech.control4.com/s/";
const LOGIN: &str = "https://tech.control4.com/s/login/?language=en_US";
const DATA: &str = "https://tech.control4.com/s/sfsites/aura?r=1";
const PORTAL: &str = "dealer.control4.com";
const PORTAL_DATA: &str = "https://dealer-api.control4.com";
/// The button "Control4 Portal". The other two are for Snap One and for the dealers of Europe.
const BUTTON: &str = "0LE38000000009D";
/// The dealer portals have numbers; 1 is the American one.
const AMERICA: u8 = 1;
const FORM: &str = "application/x-www-form-urlencoded; charset=UTF-8";
/// How long an answer is good.
const FRESH: Duration = Duration::from_secs(30 * 60);
const PAUSE: Duration = Duration::from_millis(500);
const ARTICLE: &str = "link/tech.control4.com/s/article/";
const DETAIL: &str = "link/tech.control4.com/s/detail/";

/// Why something did not work.
#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    Offline,
    /// The dealer portal said no, in its own words.
    Refused(String),
    /// Nobody is signed in, or not any more.
    SignedOut,
    /// The way leads to a site this program does not know.
    Outside(String),
    Unknown(&'static str),
}
impl From<Trouble> for AreaError {
    fn from(t: Trouble) -> AreaError {
        match t {
            Trouble::Offline => AreaError::new(502, "offline", "Control4's support page cannot be reached right now. What is saved on this computer still opens."),
            Trouble::Refused(said) => AreaError::new(403, "refused", format!("Control4 did not accept the dealer account for its support page. It said: {said}")),
            Trouble::SignedOut => AreaError::new(403, "sign_in", "Control4's support page shows this only after a dealer sign-in. Sign in with your dealer account to read it here."),
            Trouble::Outside(host) => AreaError::new(502, "unknown_answer", format!("Control4's support page answered in a way this program does not know: it leads to {host}.")),
            Trouble::Unknown(what) => AreaError::new(502, "unknown_answer", format!("Control4's support page answered in a way this program does not know ({what}).")),
        }
    }
}
type Done<T> = Result<T, Trouble>;

/// The hosts the sign-in goes through; `my.site.com` is the support page under its own name at Salesforce.
fn ours(host: &str) -> bool {
    host == "control4.com" || host.ends_with(".control4.com") || host == "control4.my.site.com"
}

// ---------------------------------------------------------------- the session

struct Cookie {
    name: String,
    value: String,
    domain: String,
    /// For the hosts below it too.
    wide: bool,
    path: String,
}
#[derive(Default)]
struct Jar(Vec<Cookie>);
impl Jar {
    fn take(&mut self, host: &str, r: &Reply) {
        'next: for (_, line) in r.headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("Set-Cookie")) {
            let mut parts = line.split(';').map(str::trim);
            let Some((name, value)) = parts.next().and_then(|p| p.split_once('=')) else { continue };
            let mut c = Cookie { name: name.trim().into(), value: value.trim().into(), domain: host.into(), wide: false, path: "/".into() };
            let mut gone = c.value.is_empty();
            for (k, v) in parts.filter_map(|p| p.split_once('=')) {
                match k.to_ascii_lowercase().as_str() {
                    // Only for this host and the ones above it that are ours too.
                    "domain" => {
                        let d = v.trim_start_matches('.').to_ascii_lowercase();
                        if !ours(&d) || host != d && !host.ends_with(&format!(".{d}")) {
                            continue 'next;
                        }
                        (c.domain, c.wide) = (d, true);
                    }
                    "path" if v.starts_with('/') => c.path = v.into(),
                    "max-age" => gone |= v.trim().parse::<i64>().is_ok_and(|n| n <= 0),
                    "expires" => gone |= v.contains("1970"),
                    _ => {}
                }
            }
            self.0.retain(|o| (&o.name, &o.domain, &o.path) != (&c.name, &c.domain, &c.path));
            if !gone {
                self.0.push(c);
            }
        }
    }
    fn line(&self, host: &str, path: &str) -> String {
        let below = |c: &Cookie| path.starts_with(&c.path) && (c.path.ends_with('/') || matches!(path.as_bytes().get(c.path.len()), None | Some(b'/' | b'?')));
        let fits = |c: &&Cookie| (host == c.domain || c.wide && host.ends_with(&format!(".{}", c.domain))) && below(c);
        self.0.iter().filter(fits).map(|c| format!("{}={}", c.name, c.value)).collect::<Vec<_>>().join("; ")
    }
    fn value(&self, name: &str) -> Option<String> {
        self.0.iter().find(|c| c.name == name).map(|c| c.value.clone())
    }
}

/// What a data call has to bring along: which program the page is, and its token.
#[derive(Clone)]
struct App {
    context: String,
    token: String,
}
#[derive(Default)]
struct State {
    jar: Jar,
    /// Only there while somebody is signed in.
    app: Option<App>,
    user: String,
    last: Option<Instant>,
    kept: HashMap<String, (Instant, Done<Vec<Hit>>)>,
    /// What was found, by the name in its address: to open an article its number is needed.
    seen: HashMap<String, Hit>,
    /// The search for driver documentation goes by its older name.
    older: bool,
    /// The list of patches: what it holds, and its name.
    patches: Option<(String, String)>,
}

/// One thing the support page has.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hit {
    /// The number of the record.
    pub record: String,
    /// The name in its address. Empty: it is opened by its number.
    pub name: String,
    pub title: String,
    pub kind: String,
    /// `2026-03-04`, when the page says it.
    pub date: String,
    pub line: String,
}
impl Hit {
    /// The name of it as a guide.
    pub fn id(&self) -> String {
        if self.name.is_empty() { format!("{DETAIL}{}", self.record) } else { format!("{ARTICLE}{}", self.name) }
    }
}

/// What was found, and what could not be looked through.
#[derive(Debug, Default)]
pub struct Found {
    pub hits: Vec<Hit>,
    pub missing: Vec<&'static str>,
    pub problem: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Part { Drivers, Articles, Patches }
impl Part {
    fn name(self) -> &'static str {
        match self { Part::Drivers => "Driver documentation", Part::Articles => "Support articles", Part::Patches => "Patches" }
    }
    /// What one of them is called.
    fn one(self) -> &'static str {
        match self { Part::Drivers => "Driver documentation", Part::Articles => "Support article", Part::Patches => "Patch" }
    }
}

pub struct Support {
    line: Arc<dyn Transport>,
    pause: Duration,
    state: tokio::sync::Mutex<State>,
    /// Who is signed in, and why nobody is any more. Told without waiting for a request that runs.
    told: Mutex<(Option<String>, Option<String>)>,
}

/// The one support page of this program.
pub fn page() -> Arc<Support> {
    static PAGE: OnceLock<Arc<Support>> = OnceLock::new();
    PAGE.get_or_init(|| Arc::new(Support::new(Arc::new(Https::default()), PAUSE))).clone()
}
/// Sign in at the support page with the dealer account. For the program's own dealer sign-in, right after it: the person
/// types name and password once. It is no op, so that no AI and no script can start it. The password is not kept.
pub async fn sign_in(user: &str, password: &str) -> AreaResult {
    page().sign_in(user, password).await
}
/// Is this a page of the support page that can be read here right now?
pub fn readable(link: &str) -> bool {
    page().signed_in() && crate::links::id_of(link).is_some_and(|id| is_page(&id))
}
pub fn is_page(id: &str) -> bool {
    id.starts_with(ARTICLE) || id.starts_with(DETAIL)
}

impl Support {
    pub fn new(line: Arc<dyn Transport>, pause: Duration) -> Support {
        Support { line, pause, state: Default::default(), told: Default::default() }
    }
    pub fn signed_in(&self) -> bool {
        self.told.lock().unwrap().0.is_some()
    }
    pub fn status(&self) -> Value {
        let t = self.told.lock().unwrap();
        json!({ "signed_in": t.0.is_some(), "user": t.0, "why": t.1 })
    }
    fn tell(&self, user: Option<String>, why: Option<String>) {
        *self.told.lock().unwrap() = (user, why);
    }

    pub async fn sign_in(&self, user: &str, password: &str) -> AreaResult {
        let mut s = self.state.lock().await;
        if s.app.is_some() && s.user == user {
            return Ok(self.status());
        }
        *s = State { last: s.last, ..Default::default() };
        self.tell(None, None);
        match self.way_in(&mut s, user, password).await {
            Ok(()) => {
                s.user = user.to_string();
                self.tell(Some(user.to_string()), None);
                Ok(self.status())
            }
            Err(t) => {
                *s = State { last: s.last, ..Default::default() };
                let e = AreaError::from(t);
                self.tell(None, Some(e.message.clone()));
                Err(e)
            }
        }
    }
    /// The support page is told to end the session; here it is gone whatever it answers.
    pub async fn sign_out(&self) -> Value {
        let mut s = self.state.lock().await;
        self.tell(None, None);
        if s.app.take().is_some() {
            let _ = self.ask(&mut s, "https://tech.control4.com/secur/logout.jsp", None).await;
        }
        *s = State { last: s.last, ..Default::default() };
        self.status()
    }

    /// Press the button: what the support page asks the dealer portal.
    async fn question(&self, s: &mut State) -> Done<String> {
        let (_, page) = self.go(s, LOGIN.into(), None).await?;
        let (context, _) = app_of(&page.text()).ok_or(Trouble::Unknown("its sign-in page has changed"))?;
        let guest = App { context, token: "null".into() };
        let said = self.data(s, &guest, "apex://applauncher.SocialLoginController/ACTION$getSamlSsoUrlNoCache", json!({ "startUrl": "/s/", "samlId": BUTTON })).await?;
        let Said::Value(Value::String(way)) = said else { return Err(Trouble::Unknown("its button Control4 Portal has changed")) };
        let r = self.ask(s, &way, None).await?;
        let to = r.header("Location").and_then(|l| join(&way, l)).unwrap_or_default();
        let question = match split(&to) {
            Some((host, path)) if host == PORTAL && path.contains("SAMLRequest=") => path.split_once('?').map(|(_, q)| q.to_string()),
            _ => None,
        };
        question.ok_or(Trouble::Unknown("it does not lead to the dealer portal"))
    }
    async fn way_in(&self, s: &mut State, user: &str, password: &str) -> Done<()> {
        // The button first: when this has changed, the password is not sent at all.
        let question = self.question(s).await?;
        let body = json!({ "username": user, "password": password, "currentPortal": AMERICA }).to_string();
        let r = self.ask(s, &format!("{PORTAL_DATA}/api/authentication/login"), Some(("application/json", body))).await?;
        let v: Value = serde_json::from_slice(&r.body).unwrap_or_default();
        if let Some(said) = v["authError"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
            // Never its own words when they hold what was typed.
            let said = if !password.is_empty() && said.contains(password) { "no." } else { said };
            return Err(Trouble::Refused(said.chars().take(200).collect()));
        }
        if v["isSecondaryAttempt"] == true {
            return Err(Trouble::Unknown("this account belongs to its portal for Europe"));
        }
        let ticket = v["jwt"]["token"].as_str().filter(|t| !t.is_empty()).ok_or(Trouble::Unknown("the dealer portal gave no ticket"))?;
        let on = format!("{PORTAL_DATA}/saml/SingleSignOnService?{}&{question}", urlencode(&[("token", ticket), ("source", "community")]));
        self.go(s, on, None).await?;
        self.enter(s).await.map_err(|t| if t == Trouble::SignedOut { Trouble::Unknown("the dealer account was accepted, but the page did not let it in") } else { t })
    }

    /// Read the first page of somebody who is signed in: with it every data call can be made.
    async fn enter(&self, s: &mut State) -> Done<()> {
        s.app = None;
        let (at, page) = self.go(s, HOME.into(), None).await?;
        let html = page.text();
        let (context, start) = app_of(&html).ok_or(Trouble::Unknown("its first page has changed"))?;
        if context.contains("loginApp") || at.contains("/login") {
            return Err(Trouble::SignedOut);
        }
        let start = join(&at, &start).ok_or(Trouble::Unknown("its first page has changed"))?;
        let boot = self.ask(s, &start, None).await?.text();
        static TOKEN: Lazy<Regex> = Lazy::new(|| Regex::new(r#""token"\s*:\s*"([^"]{8,})""#).expect("a fixed pattern"));
        // Its newer way: the name of the cookie that holds the token ("token cookie" backwards).
        static NAMED: Lazy<Regex> = Lazy::new(|| Regex::new(r#""eikoocnekot"\s*:\s*"([^"]+)""#).expect("a fixed pattern"));
        static LIST: Lazy<Regex> = Lazy::new(|| Regex::new(r"recordlist/(\w*[Pp]atch\w*)/([\w-]+)").expect("a fixed pattern"));
        let all = [boot.as_str(), html.as_str()];
        let in_cookie = || all.iter().find_map(|t| NAMED.captures(t)).and_then(|c| s.jar.value(&c[1]));
        let token = all.iter().find_map(|t| TOKEN.captures(t)).map(|c| c[1].to_string()).or_else(in_cookie);
        s.patches = all.iter().find_map(|t| LIST.captures(t)).map(|c| (c[1].to_string(), c[2].to_string()));
        s.app = Some(App { context, token: token.ok_or(Trouble::Unknown("its first page has no token"))? });
        Ok(())
    }

    // ------------------------------------------------------------ requests

    async fn ask(&self, s: &mut State, url: &str, body: Option<(&str, String)>) -> Done<Reply> {
        let (host, path) = split(url).ok_or(Trouble::Unknown("it gave an address that is none"))?;
        if !ours(&host) {
            return Err(Trouble::Outside(host));
        }
        if let Some(w) = s.last.and_then(|l| self.pause.checked_sub(l.elapsed())) {
            tokio::time::sleep(w).await;
        }
        let how = if body.is_some() { "POST" } else { "GET" };
        let mut q = Request::new(how, &host, &path).header("User-Agent", AGENT).header("Accept", "*/*").header("Connection", "close");
        let cookies = s.jar.line(&host, &path);
        if !cookies.is_empty() {
            q = q.header("Cookie", cookies);
        }
        if let Some((kind, body)) = body {
            let from = if host.starts_with("dealer") { PORTAL } else { HOST };
            q = q.header("Origin", format!("https://{from}")).header("Content-Type", kind).body(body.into_bytes());
        }
        let r = self.line.send(&host, q).await;
        s.last = Some(Instant::now());
        // What follows the question mark holds tickets.
        let short = path.split('?').next().unwrap_or_default();
        let r = r.map_err(|_| {
            tracing::info!(target: "docs", "support: {how} {host}{short}: no answer");
            Trouble::Offline
        })?;
        tracing::info!(target: "docs", "support: {how} {host}{short}: {} ({} bytes)", r.status, r.body.len());
        s.jar.take(&host, &r);
        Ok(r)
    }
    /// Follow the way to its end, as a browser does: redirects, forms that send themselves, and pages that only lead on.
    async fn go(&self, s: &mut State, mut url: String, mut form: Option<String>) -> Done<(String, Reply)> {
        for _ in 0..12 {
            let r = self.ask(s, &url, form.take().map(|f| (FORM, f))).await?;
            let on = match (r.status, r.header("Location")) {
                (301..=303 | 307 | 308, Some(l)) => join(&url, l).map(|u| (u, None)),
                (500.., _) => return Err(Trouble::Offline),
                _ => onward(&r.text(), &url),
            };
            match on {
                Some(o) => (url, form) = o,
                None => return Ok((url, r)),
            }
        }
        Err(Trouble::Unknown("it leads in circles"))
    }
    async fn data(&self, s: &mut State, app: &App, action: &str, params: Value) -> Done<Said> {
        let message = json!({ "actions": [{ "id": "1;a", "descriptor": action, "callingDescriptor": "UNKNOWN", "params": params }] }).to_string();
        let form = urlencode(&[("message", &message), ("aura.context", &app.context), ("aura.pageURI", "/s/"), ("aura.token", &app.token)]);
        let r = self.ask(s, DATA, Some((FORM, form))).await?;
        match r.status {
            500.. => Err(Trouble::Offline),
            // It sends to its sign-in page.
            301..=303 | 401 => Ok(Said::Over),
            _ => Ok(said(&r.text())),
        }
    }
    /// A data call of somebody who is signed in.
    async fn call(&self, s: &mut State, what: &'static str, action: &str, params: Value) -> Done<Value> {
        for again in [false, true] {
            let app = s.app.clone().ok_or(Trouble::SignedOut)?;
            match self.data(s, &app, action, params.clone()).await? {
                Said::Value(v) => return Ok(v),
                // The site was renewed since: its first page is read again.
                Said::Renewed if !again => self.enter(s).await?,
                Said::Over => return Err(Trouble::SignedOut),
                Said::No | Said::Renewed => {
                    tracing::info!(target: "docs", "support: {what}: {action} was not understood");
                    return Err(Trouble::Unknown(what));
                }
            }
        }
        Err(Trouble::Unknown(what))
    }
    /// The session has run out.
    fn over(&self, s: &mut State) {
        if s.app.take().is_some() || self.signed_in() {
            *s = State { last: s.last, ..Default::default() };
            self.tell(None, Some("The sign-in at Control4's support page has run out.".into()));
        }
    }

    // ------------------------------------------------------------ what it has

    async fn part(&self, s: &mut State, part: Part, text: &str) -> Done<Vec<Hit>> {
        // The list of patches is short: it is read once, and searched here.
        let key = if part == Part::Patches { part.name().to_string() } else { format!("{}|{}", part.name(), text.to_lowercase()) };
        s.kept.retain(|_, (on, _)| on.elapsed() < FRESH);
        // What was not understood once is not asked for with every other word.
        if let Some((_, Err(t))) = s.kept.get(part.name()) {
            return Err(t.clone());
        }
        let all = match s.kept.get(&key) {
            Some((_, r)) => r.clone()?,
            None => {
                let r = self.fetch(s, part, text).await;
                match &r {
                    Ok(h) => {
                        for h in h.iter().filter(|h| !h.name.is_empty()) {
                            s.seen.insert(h.name.to_lowercase(), h.clone());
                        }
                        s.kept.insert(key, (Instant::now(), r.clone()));
                    }
                    Err(Trouble::Unknown(_)) => {
                        s.kept.insert(part.name().into(), (Instant::now(), r.clone()));
                    }
                    Err(_) => {}
                }
                r?
            }
        };
        if part != Part::Patches {
            return Ok(all);
        }
        let words = crate::search::words(text);
        Ok(all.into_iter().filter(|h| { let t = format!("{} {}", h.title, h.line).to_lowercase(); words.iter().all(|w| t.contains(w)) }).collect())
    }
    async fn fetch(&self, s: &mut State, part: Part, text: &str) -> Done<Vec<Hit>> {
        let v = match part {
            Part::Drivers => {
                let what = "driver documentation";
                let params = json!({ "searchTerm": text, "controlMethod": "", "deviceType": "" });
                // Salesforce has two ways to call such a class. Which one the page uses is not known.
                let new = json!({ "namespace": "", "classname": "KnowledgeSearchController", "method": "searchForArticles", "params": params, "cacheable": false, "isContinuation": false });
                let r = if s.older { Err(Trouble::Unknown(what)) } else { self.call(s, what, "aura://ApexActionController/ACTION$execute", new).await };
                match r {
                    Err(Trouble::Unknown(_)) => {
                        let v = self.call(s, what, "apex://KnowledgeSearchController/ACTION$searchForArticles", params).await?;
                        s.older = true;
                        v
                    }
                    r => r?,
                }
            }
            Part::Articles => self.call(s, "support articles", "aura://SearchUiController/ACTION$searchResultsKeyword", json!({ "q": text, "objectApiName": "Knowledge__kav", "options": { "pageSize": 25 } })).await?,
            Part::Patches => {
                let (object, list) = s.patches.clone().ok_or(Trouble::Unknown("patches"))?;
                self.call(s, "patches", "aura://ListUiController/ACTION$getListRecordsByName", json!({ "objectApiName": object, "listViewApiName": list, "pageSize": 200 })).await?
            }
        };
        hits(&v, part).ok_or(match part { Part::Drivers => Trouble::Unknown("driver documentation"), Part::Articles => Trouble::Unknown("support articles"), Part::Patches => Trouble::Unknown("patches") })
    }
    async fn parts(&self, s: &mut State, ask: &[(Part, &str)]) -> Done<Found> {
        let mut out = Found::default();
        for (part, text) in ask {
            match self.part(s, *part, text).await {
                Ok(h) => for h in h { if !out.hits.iter().any(|o| o.id() == h.id()) { out.hits.push(h) } },
                Err(t @ Trouble::Unknown(_)) => {
                    out.missing.push(part.name());
                    out.problem.get_or_insert(AreaError::from(t).message);
                }
                Err(Trouble::SignedOut) => {
                    self.over(s);
                    return Err(Trouble::SignedOut);
                }
                Err(t) => return Err(t),
            }
        }
        Ok(out)
    }

    /// Search the support page. Signed out it finds nothing.
    pub async fn search(&self, text: &str) -> Done<Found> {
        let mut s = self.state.lock().await;
        if text.trim().is_empty() || s.app.is_none() {
            return Ok(Found::default());
        }
        let text = text.trim();
        let mut f = self.parts(&mut s, &[(Part::Drivers, text), (Part::Articles, text), (Part::Patches, text)]).await?;
        // What has the words in its name comes first; the rest stays as the page gave it.
        let words = crate::search::words(text);
        f.hits.sort_by_key(|h| { let t = h.title.to_lowercase(); !words.iter().all(|w| t.contains(w)) });
        Ok(f)
    }
    /// What is surely for this model.
    pub async fn of_device(&self, d: &Device) -> Done<Found> {
        let mut s = self.state.lock().await;
        let model = d.model.trim();
        let own = squeeze(model);
        // "TV" or "Lamp" is no model.
        let vague = own.len() < 3 || own.len() < 6 && !own.contains(|c: char| c.is_ascii_digit());
        if vague || s.app.is_none() {
            return Ok(Found::default());
        }
        // One answer for all devices of a maker. Control4's own are many: there the model is asked for.
        let maker = d.maker.trim();
        let whose = if maker.is_empty() || maker.eq_ignore_ascii_case("control4") { model } else { maker };
        let mut f = self.parts(&mut s, &[(Part::Drivers, whose), (Part::Articles, model)]).await?;
        f.hits.retain(|h| fits(&h.title, model) || fits(&h.name, model));
        Ok(f)
    }

    /// An article as a page to read, and what it is.
    pub async fn article(&self, id: &str) -> Done<(Hit, String)> {
        let mut s = self.state.lock().await;
        if s.app.is_none() {
            return Err(Trouble::SignedOut);
        }
        let r = self.record(&mut s, id).await;
        if r == Err(Trouble::SignedOut) {
            self.over(&mut s);
        }
        r
    }
    async fn record(&self, s: &mut State, id: &str) -> Done<(Hit, String)> {
        let end = |p: &str| id.strip_prefix(p).map(|r| r.split(['?', '/']).next().unwrap_or("").to_string()).filter(|r| !r.is_empty());
        let mut hit = match (end(DETAIL), end(ARTICLE)) {
            (Some(record), _) => s.kept.values().filter_map(|(_, r)| r.as_ref().ok()).flatten().find(|h| h.record == record).cloned().unwrap_or(Hit { record, kind: "Support page".into(), ..Default::default() }),
            (_, Some(name)) => {
                let low = name.to_lowercase();
                if !s.seen.contains_key(&low) {
                    // Its number is only told by a search: the name in the address is made of the title.
                    let text = name.replace(['-', '_'], " ");
                    for part in [Part::Articles, Part::Drivers] {
                        match self.part(s, part, &text).await {
                            Ok(_) | Err(Trouble::Unknown(_)) if !s.seen.contains_key(&low) => {}
                            Ok(_) | Err(Trouble::Unknown(_)) => break,
                            Err(t) => return Err(t),
                        }
                    }
                }
                s.seen.get(&low).cloned().ok_or(Trouble::Unknown("this article was not found by its name"))?
            }
            _ => return Err(Trouble::Unknown("this is not one of its pages")),
        };
        let v = self.call(s, "an article", "aura://RecordUiController/ACTION$getRecordWithLayouts", json!({ "recordId": hit.record, "layoutTypes": ["Full"], "modes": ["View"], "optionalFields": [] })).await?;
        if hit.title.is_empty() {
            hit.title = text(&v, "Title").or(text(&v, "Name")).unwrap_or_default();
        }
        let html = written(&v, &hit.title).ok_or(Trouble::Unknown("an article"))?;
        Ok((hit, html))
    }
    /// A picture in an article.
    pub async fn picture(&self, link: &str) -> Done<Vec<u8>> {
        let mut s = self.state.lock().await;
        if s.app.is_none() {
            return Err(Trouble::SignedOut);
        }
        match self.go(&mut s, link.into(), None).await? {
            (_, r) if r.status == 200 => Ok(r.body),
            _ => Err(Trouble::Unknown("a picture")),
        }
    }
}

// ---------------------------------------------------------------- reading its pages

fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(n)) => {
                out.push(n);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Which program a page of the site is, for its data calls, and the address of the script that starts it.
fn app_of(html: &str) -> Option<(String, String)> {
    static START: Lazy<Regex> = Lazy::new(|| Regex::new(r#"["'](/[^"'\s]*/sfsites/l/([^"'/\s]+)/bootstrap\.js[^"'\s]*)["']"#).expect("a fixed pattern"));
    let c = START.captures(html)?;
    let v: Value = serde_json::from_str(&unquote(&c[2])).ok()?;
    if v["fwuid"].as_str().is_none_or(str::is_empty) || v["app"].as_str().is_none_or(str::is_empty) {
        return None;
    }
    let context = json!({ "mode": v["mode"], "fwuid": v["fwuid"], "app": v["app"], "loaded": v["loaded"], "dn": [], "globals": {}, "uad": true });
    Some((context.to_string(), entities(&c[1])))
}

/// Where a page leads that shows nothing itself: a form with the answer of the sign-in, or a line of script.
fn onward(html: &str, base: &str) -> Option<(String, Option<String>)> {
    static INPUT: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<input\b[^>]*>").expect("a fixed pattern"));
    static ACTION: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<form\b[^>]*>").expect("a fixed pattern"));
    static SCRIPT: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?:\burl\s*=|location(?:\.href)?\s*=|location\.(?:replace|assign)\(|handleRedirect\()\s*["']([^"'\s]+)["']"#).expect("a fixed pattern"));
    static META: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?is)<meta[^>]+http-equiv=["']?refresh["']?[^>]+url=([^"'>\s]+)"#).expect("a fixed pattern"));
    if html.contains("SAMLResponse") {
        let to = ACTION.find(html).and_then(|f| crate::page::attribute(f.as_str(), "action")).and_then(|a| join(base, &a))?;
        let fields: Vec<(String, String)> = INPUT.find_iter(html).filter_map(|i| Some((crate::page::attribute(i.as_str(), "name")?, crate::page::attribute(i.as_str(), "value").unwrap_or_default()))).collect();
        let fields: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        return Some((to, Some(urlencode(&fields))));
    }
    // A page of the site itself has such lines too, in the middle of much else.
    if html.len() > 20_000 || html.contains("/sfsites/") && html.contains("bootstrap.js") {
        return None;
    }
    let to = SCRIPT.captures(html).or_else(|| META.captures(html))?[1].replace("\\/", "/").replace("\\u0026", "&").replace("\\x26", "&");
    let to = join(base, &entities(&to)).filter(|t| t != base)?;
    Some((to, None))
}

#[derive(Debug, PartialEq)]
enum Said {
    Value(Value),
    /// The site was renewed: its first page has to be read again.
    Renewed,
    /// Nobody is signed in any more.
    Over,
    No,
}
/// The answer of a data call. It may stand between marks that keep it from being run as a script.
fn said(text: &str) -> Said {
    if text.contains("aura:clientOutOfSync") {
        return Said::Renewed;
    }
    let low = text.trim_start();
    if text.contains("aura:invalidSession") || low.starts_with("<") && text.contains("/login") {
        return Said::Over;
    }
    let Some(v) = text.find('{').and_then(|at| serde_json::Deserializer::from_str(&text[at..]).into_iter::<Value>().next()?.ok()) else { return Said::No };
    let a = &v["actions"][0];
    if a["state"] == "SUCCESS" { Said::Value(a["returnValue"].clone()) } else { Said::No }
}

/// A field of a record, as an Apex class gives it (`"Title": "x"`) or as Salesforce's own calls do.
fn text(o: &Value, key: &str) -> Option<String> {
    let f = &o["fields"][key];
    [&o[key], &f["displayValue"], &f["value"]].into_iter().filter_map(Value::as_str).map(str::trim).find(|t| !t.is_empty()).map(str::to_string)
}
fn day_of(s: &str) -> Option<String> {
    let d = s.get(..10)?;
    (d.len() == 10 && d.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() })).then(|| d.to_string())
}
/// Every record in an answer. `None`: this is not a list of records.
fn hits(v: &Value, part: Part) -> Option<Vec<Hit>> {
    fn walk(v: &Value, part: Part, deep: usize, lists: &mut usize, out: &mut Vec<Hit>) -> bool {
        if deep > 8 {
            return true;
        }
        match v {
            Value::Array(l) => {
                *lists += 1;
                l.iter().all(|v| v.is_object() && walk(v, part, deep + 1, lists, out))
            }
            Value::Object(o) => {
                let record = ["Id", "id"].iter().find_map(|k| v[*k].as_str());
                let title = text(v, "Title").or_else(|| text(v, "Name"));
                if let (Some(record), Some(title)) = (record.filter(|r| (15..=18).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_alphanumeric())), title) {
                    let own = v["recordTypeInfo"]["name"].as_str().filter(|n| part == Part::Articles && !n.is_empty() && *n != "Master");
                    let date = ["Patch_Release_Date__c", "LastPublishedDate", "LastModifiedDate"].iter().find_map(|k| v[*k].as_str().or(v["fields"][*k]["value"].as_str())).or(v["lastModifiedDate"].as_str());
                    let os = [text(v, "Affected_OS__c"), text(v, "Affected_OS_End__c")].into_iter().flatten().collect::<Vec<_>>().join(" to ");
                    let line = [text(v, "Patch_Version__c").map(|n| format!("Version {n}")), (!os.is_empty()).then(|| format!("for OS {os}")), text(v, "Summary")].into_iter().flatten().collect::<Vec<_>>().join(", ");
                    out.push(Hit { record: record.into(), name: text(v, "UrlName").unwrap_or_default(), title: entities(&title), kind: own.unwrap_or(part.one()).into(), date: date.and_then(day_of).unwrap_or_default(), line });
                    return true;
                }
                // Around the list stand counts, tokens and the like.
                o.values().filter(|v| v.is_array() || v.is_object()).all(|v| match v {
                    Value::Array(l) if l.iter().any(|v| !v.is_object()) => true,
                    v => walk(v, part, deep + 1, lists, out),
                })
            }
            _ => false,
        }
    }
    let (mut lists, mut out) = (0, Vec::new());
    let whole = walk(v, part, 0, &mut lists, &mut out);
    // Rows without one that can be read are something else than an empty list.
    let rows = |v: &Value| v.as_array().is_some_and(|a| !a.is_empty());
    let left = out.is_empty() && (rows(v) || rows(&v["returnValue"]) || rows(&v["records"]));
    (whole && lists > 0 && !left).then_some(out)
}

/// A record as a page: its long texts under their names, the short facts before them.
fn written(v: &Value, title: &str) -> Option<String> {
    static TAGS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)</?(p|br|div|span|ul|ol|li|table|b|strong|a|img|h[1-6])\b[^>]*>").expect("a fixed pattern"));
    let (mut facts, mut long) = (String::new(), String::new());
    for (key, f) in v["fields"].as_object()? {
        let Some(value) = f["value"].as_str().map(str::trim).filter(|t| !t.is_empty()) else { continue };
        // Its own fields only: the rest is who made it, its language and the like.
        let own = key.strip_suffix("__c");
        if own.is_none() && key != "Summary" {
            continue;
        }
        let name = own.unwrap_or(key).replace('_', " ");
        let shown = f["displayValue"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or(value);
        if TAGS.is_match(value) {
            long.push_str(&format!("<h2>{}</h2><div>{value}</div>", escape(&name)));
        } else if value.len() > 120 || value.contains('\n') {
            long.push_str(&format!("<h2>{}</h2><p>{}</p>", escape(&name), escape(value).replace('\n', "<br>")));
        } else {
            facts.push_str(&format!("<tr><th>{}</th><td>{}</td></tr>", escape(&name), escape(&day_of(shown).unwrap_or(shown.into()))));
        }
    }
    if facts.is_empty() && long.is_empty() {
        return None;
    }
    let facts = if facts.is_empty() { facts } else { format!("<table>{facts}</table>") };
    Some(format!("<main><h1>{}</h1>{facts}{long}</main>", escape(title)))
}

fn squeeze(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
/// The model stands in the text as whole words, however its dashes were written: "EA-1" is in "EA1 controller" and
/// neither in "EA-10" nor in "area 1".
fn fits(text: &str, model: &str) -> bool {
    let words: Vec<String> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(squeeze).collect();
    let all = squeeze(model);
    let short = model.to_lowercase().strip_prefix("c4-").map(squeeze).filter(|m| m.len() > 3);
    [Some(all), short].into_iter().flatten().any(|m| (0..words.len()).any(|from| {
        let mut so_far = String::new();
        words[from..].iter().any(|w| {
            so_far.push_str(w);
            so_far == m
        })
    }))
}

#[cfg(test)]
mod tests;
