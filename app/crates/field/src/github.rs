//! GitHub: the private repository (signing in with a short code, reports, releases), and the public page (releases and
//! notices, read without signing in). Blocking calls, only
//! ever used on worker threads.
use area::{Value, json};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::time::Duration;

/// Why something did not work, sorted by what has to happen next.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// No internet, or GitHub does not answer. Try later.
    Offline(String),
    /// Asked too often. Try again after so many seconds.
    Wait(u64),
    /// The sign-in is no longer good.
    SignIn,
    /// The person has to do something.
    Stop(String),
}
impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::Offline(_) => write!(f, "GitHub could not be reached. This is done as soon as there is internet."),
            Trouble::Wait(s) => write!(f, "GitHub asks to wait {} minutes. This goes on by itself.", s.div_ceil(60)),
            Trouble::SignIn => write!(f, "The connection to GitHub has ended. Connect it again."),
            Trouble::Stop(s) => write!(f, "{s}"),
        }
    }
}
type Res<T> = Result<T, Trouble>;
fn stop<T>(s: impl Into<String>) -> Res<T> { Err(Trouble::Stop(s.into())) }

/// What the keychain holds. Never printed.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Token { pub token: String, #[serde(default)] pub refresh: String, /** Seconds since 1970; 0: does not run out. */ #[serde(default)] pub until: u64 }
impl std::fmt::Debug for Token { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "Token(hidden)") } }

#[derive(Clone, Debug)]
pub struct Code { pub device: String, pub user: String, pub page: String, pub every: u64, pub until: u64 }
pub enum Poll { NotYet, Slower, Done(Token) }
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Release { pub version: String, pub title: String, pub notes: String, pub date: String, /** Its name on GitHub, "v0.2.0". */ #[serde(skip)] pub tag: String, #[serde(skip)] pub files: Vec<Asset> }
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Asset { pub name: String, pub url: String, pub size: u64, pub digest: String }

/// Something the owner tells everybody who uses the program. `fixed`: from this version on it is no trouble any more.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Notice { pub number: u64, pub title: String, pub text: String, pub date: String, pub important: bool, pub fixed: String }

/// Where a person tells of a problem on the public page: the form with the title filled in. Nothing is sent by opening
/// it. Windows cuts a web address after some 2000 letters, so the report itself goes there over the clipboard.
pub fn issue_page(repo: &str, title: &str) -> String {
    let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    let mut head = String::new();
    for c in title.chars() { let e = enc(c.encode_utf8(&mut [0; 4])); if head.len() + e.len() > 900 { break } head.push_str(&e) }
    format!("https://github.com/{repo}/issues/new?title={head}&body={}", enc(&kit::keys::named("Paste here (Ctrl+A, then Ctrl+V). Your report is copied already.")))
}

#[derive(Clone)]
pub struct Github { api: String, web: String, agent: ureq::Agent }
fn seconds() -> u64 { crate::report::now() / 1000 }

impl Github {
    pub fn new() -> Github {
        // For tests only, and only a server on this very computer.
        let fake = std::env::var("COMPOSER_GITHUB_TEST").ok().filter(|u| u.starts_with("http://127.0.0.1:"));
        match fake { Some(u) => Github::at(&u, &u), None => Github::at("https://api.github.com", "https://github.com") }
    }
    pub fn at(api: &str, web: &str) -> Github {
        let c = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(15))).timeout_recv_response(Some(Duration::from_secs(30))).timeout_global(Some(Duration::from_secs(1800))).http_status_as_error(false).user_agent("composer").tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build()).build();
        Github { api: api.into(), web: web.into(), agent: c.new_agent() }
    }
    fn call(&self, method: &str, url: &str, token: Option<&str>, body: Option<&Value>) -> Res<(u16, Value, ureq::http::HeaderMap)> {
        let mut b = ureq::http::Request::builder().method(method).uri(url).header("Accept", if url.starts_with(&self.api) && token.is_some() { "application/vnd.github+json" } else { "application/json" }).header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(t) = token { b = b.header("Authorization", format!("Bearer {t}")) }
        let off = |e: ureq::Error| Trouble::Offline(e.to_string());
        let r = match body {
            Some(v) => self.agent.run(b.header("Content-Type", "application/json").body(v.to_string()).map_err(|_| Trouble::Stop("This repository name cannot be used.".into()))?),
            None => self.agent.run(b.body(()).map_err(|_| Trouble::Stop("This repository name cannot be used.".into()))?),
        };
        let mut r = r.map_err(off)?;
        let (code, head) = (r.status().as_u16(), r.headers().clone());
        let text = r.body_mut().with_config().limit(32 << 20).read_to_string().map_err(off)?;
        let v = serde_json::from_str(&text).unwrap_or(Value::Null);
        Ok((code, v, head))
    }
    /// A call with the token; the usual refusals are sorted here.
    fn ask(&self, method: &str, path: &str, t: &Token, body: Option<&Value>) -> Res<(u16, Value)> { self.sorted(method, path, Some(t), body) }
    /// Reading only. Without a key it is what everybody can see.
    fn look(&self, path: &str, t: Option<&Token>) -> Res<(u16, Value)> { self.sorted("GET", path, t, None) }
    fn sorted(&self, method: &str, path: &str, t: Option<&Token>, body: Option<&Value>) -> Res<(u16, Value)> {
        let (code, v, head) = self.call(method, &format!("{}{path}", self.api), t.map(|t| t.token.as_str()), body)?;
        let num = |h: &str| head.get(h).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
        match code {
            401 if t.is_some() => Err(Trouble::SignIn),
            403 | 429 if num("retry-after").is_some() || num("x-ratelimit-remaining") == Some(0) || code == 429 => Err(Trouble::Wait(num("retry-after").or_else(|| num("x-ratelimit-reset").map(|r| r.saturating_sub(seconds()))).unwrap_or(60).clamp(5, 7200))),
            500.. => Err(Trouble::Offline(format!("GitHub answered {code}"))),
            _ => Ok((code, v)),
        }
    }

    // ------------------------------------------------------------ signing in

    pub fn start(&self, client: &str) -> Res<Code> {
        let (code, v, _) = self.call("POST", &format!("{}/login/device/code", self.web), None, Some(&json!({ "client_id": client })))?;
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        if code >= 500 { return Err(Trouble::Offline(format!("GitHub answered {code}"))) }
        if s("device_code").is_empty() || s("user_code").is_empty() { return stop("GitHub did not accept this program's registration, so signing in with a code is not possible.") }
        let page = s("verification_uri");
        Ok(Code { device: s("device_code"), user: s("user_code"), page: if page.is_empty() { "https://github.com/login/device".into() } else { page }, every: v["interval"].as_u64().unwrap_or(5).max(1), until: seconds() + v["expires_in"].as_u64().unwrap_or(900) })
    }
    pub fn poll(&self, client: &str, device: &str) -> Res<Poll> {
        let (_, v, _) = self.call("POST", &format!("{}/login/oauth/access_token", self.web), None, Some(&json!({ "client_id": client, "device_code": device, "grant_type": "urn:ietf:params:oauth:grant-type:device_code" })))?;
        match v["error"].as_str() {
            None => token(&v).map(Poll::Done).ok_or(Trouble::Offline("no token".into())),
            Some("authorization_pending") => Ok(Poll::NotYet),
            Some("slow_down") => Ok(Poll::Slower),
            Some("expired_token") => stop("The code has run out. Start again to get a new one."),
            Some("access_denied") => stop("The sign-in was refused on GitHub."),
            Some(_) => stop("GitHub did not accept the sign-in. Start again."),
        }
    }
    pub fn renew(&self, client: &str, refresh: &str) -> Res<Token> {
        let (code, v, _) = self.call("POST", &format!("{}/login/oauth/access_token", self.web), None, Some(&json!({ "client_id": client, "refresh_token": refresh, "grant_type": "refresh_token" })))?;
        if code >= 500 { return Err(Trouble::Offline(format!("GitHub answered {code}"))) }
        token(&v).ok_or(Trouble::SignIn)
    }
    /// Who it is. A sign-in that opens every repository of the account is refused.
    pub fn who(&self, t: &Token) -> Res<String> {
        let (code, v, head) = self.call("GET", &format!("{}/user", self.api), Some(&t.token), None)?;
        if code == 401 { return Err(Trouble::SignIn) }
        if code != 200 { return Err(Trouble::Offline(format!("GitHub answered {code}"))) }
        // Only the old kind of key has scopes, and "repo" is every repository.
        if head.get("x-oauth-scopes").and_then(|h| h.to_str().ok()).is_some_and(|s| s.split(',').any(|s| s.trim() == "repo" || s.trim() == "public_repo")) { return stop("This key opens every repository of the account. Use one that is limited to a single repository (a \"fine-grained\" key).") }
        Ok(v["login"].as_str().unwrap_or("").to_string())
    }

    // ------------------------------------------------------------ the repository

    /// The private repositories this sign-in can open.
    pub fn repositories(&self, t: &Token) -> Res<Vec<String>> {
        let (_, v) = self.ask("GET", "/user/repos?visibility=private&sort=updated&per_page=100", t, None)?;
        Ok(v.as_array().into_iter().flatten().filter(|r| r["private"] == true).filter_map(|r| r["full_name"].as_str().map(str::to_string)).collect())
    }
    /// Asked before every upload. Anything but a clear "private" is a no.
    pub fn must_be_private(&self, t: &Token, repo: &str) -> Res<()> {
        if !good_repo(repo) { return stop("Type it as owner/name.") }
        let (code, v) = self.ask("GET", &format!("/repos/{repo}"), t, None)?;
        if code == 404 || code == 403 { return stop(format!("The repository {repo} was not found, or this sign-in may not open it.")) }
        if code != 200 || v["private"] != true { return stop(format!("The repository {repo} is not private. Nothing is sent to it. Make it private on GitHub, or choose another one.")) }
        if !v["full_name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(repo)) { return stop("The repository has another name now. Choose it again.") }
        if v["has_issues"] == false { return stop(format!("Issues are switched off in {repo}. Switch them on in its settings on GitHub.")) }
        Ok(())
    }
    /// Put a text file there. Doing it twice is harmless.
    pub fn put_file(&self, t: &Token, repo: &str, path: &str, text: &str) -> Res<()> {
        let (code, _) = self.ask("PUT", &format!("/repos/{repo}/contents/{path}"), t, Some(&json!({ "message": format!("Log {}", path.rsplit('/').next().unwrap_or("")), "content": base64::engine::general_purpose::STANDARD.encode(text) })))?;
        match code { 200 | 201 => Ok(()), 422 | 409 => { let (c, _) = self.ask("GET", &format!("/repos/{repo}/contents/{path}"), t, None)?; if c == 200 { Ok(()) } else { Err(Trouble::Offline("the log could not be stored".into())) } } 403 | 404 => stop("This sign-in may not write files in the repository. It needs \"Contents: read and write\"."), c => Err(Trouble::Offline(format!("GitHub answered {c}"))) }
    }
    pub fn new_issue(&self, t: &Token, repo: &str, title: &str, body: &str, labels: &[&str]) -> Res<(u64, String)> {
        let (code, v) = self.ask("POST", &format!("/repos/{repo}/issues"), t, Some(&json!({ "title": title, "body": body, "labels": labels })))?;
        match (code, v["number"].as_u64()) {
            (201, Some(n)) => Ok((n, v["html_url"].as_str().unwrap_or("").to_string())),
            (403 | 404 | 410, _) => stop("This sign-in may not write issues in the repository. It needs \"Issues: read and write\"."),
            _ => Err(Trouble::Offline(format!("GitHub answered {code}"))),
        }
    }
    /// Issues with this label: number, address, text.
    pub fn issues(&self, t: &Token, repo: &str, label: &str) -> Res<Vec<(u64, String, String)>> {
        let (code, v) = self.ask("GET", &format!("/repos/{repo}/issues?state=all&per_page=100&labels={label}"), t, None)?;
        if code != 200 { return Err(Trouble::Offline(format!("GitHub answered {code}"))) }
        Ok(v.as_array().into_iter().flatten().filter(|i| i["pull_request"].is_null()).filter_map(|i| Some((i["number"].as_u64()?, i["html_url"].as_str().unwrap_or("").to_string(), i["body"].as_str().unwrap_or("").to_string()))).collect())
    }
    pub fn change_issue(&self, t: &Token, repo: &str, number: u64, body: &str) -> Res<()> {
        let (code, v) = self.ask("PATCH", &format!("/repos/{repo}/issues/{number}"), t, Some(&json!({ "body": body, "state": "open" })))?;
        // Read back: the text has to be the new one.
        if code == 200 && v["body"].as_str().is_some_and(|b| b.trim() == body.trim()) { Ok(()) } else { Err(Trouble::Offline(format!("GitHub answered {code}"))) }
    }

    // ------------------------------------------------------------ the public page

    /// What the owner tells everybody: his own open issues with the label "notice". Anybody can open an issue on a
    /// public page, so who wrote it is looked at here and not left to the question.
    pub fn notices(&self, repo: &str) -> Res<Vec<Notice>> {
        let owner = repo.split('/').next().unwrap_or("");
        let (code, v) = self.look(&format!("/repos/{repo}/issues?state=open&creator={owner}&per_page=20&labels=notice"), None)?;
        if code != 200 { return stop("The page with notices cannot be reached.") }
        let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        Ok(v.as_array().into_iter().flatten().filter(|i| i["pull_request"].is_null() && i["state"] != "closed" && i["user"]["login"].as_str().is_some_and(|l| l.eq_ignore_ascii_case(owner))).filter_map(|i| {
            let label = |n: &str| i["labels"].as_array().into_iter().flatten().any(|l| l["name"].as_str().or(l.as_str()).is_some_and(|l| l.eq_ignore_ascii_case(n)));
            if !label("notice") { return None }
            let (mut fixed, mut text) = (String::new(), vec![]);
            for l in s(i, "body").lines() {
                let low = l.trim().to_lowercase();
                match low.strip_prefix("fixed in").map(|v| v.trim_matches([' ', ':', '.', 'v'])) { Some(v) if crate::update::number(v).is_some() => fixed = v.into(), _ => text.push(l.to_string()) }
            }
            Some(Notice { number: i["number"].as_u64()?, title: s(i, "title").trim().chars().take(160).collect(), text: text.join("\n").trim().chars().take(4000).collect(), date: s(i, "created_at").chars().take(10).collect(), important: label("important"), fixed })
        }).filter(|n| !n.title.is_empty()).collect())
    }

    // ------------------------------------------------------------ releases

    /// `tests`: testers only — also return pre-releases (test versions). Off, so for everyone else,
    /// drafts and pre-releases are left out and only finished versions come back.
    pub fn releases(&self, t: Option<&Token>, repo: &str, tests: bool) -> Res<Vec<Release>> {
        let (code, v) = self.look(&format!("/repos/{repo}/releases?per_page=30"), t)?;
        if code != 200 && t.is_none() { return stop("The page with new versions cannot be reached.") }
        if code != 200 { return stop("The releases of the repository could not be read. The sign-in needs \"Contents: read\".") }
        let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        Ok(v.as_array().into_iter().flatten().filter(|r| r["draft"] != true && (tests || r["prerelease"] != true)).map(|r| Release {
            version: s(r, "tag_name").trim_start_matches('v').to_string(), tag: s(r, "tag_name"), title: s(r, "name"), notes: s(r, "body"), date: s(r, "published_at").chars().take(10).collect(),
            files: r["assets"].as_array().into_iter().flatten().map(|a| Asset { name: s(a, "name"), url: s(a, "url"), size: a["size"].as_u64().unwrap_or(0), digest: s(a, "digest").trim_start_matches("sha256:").to_string() }).collect(),
        }).collect())
    }
    /// The same file of a public release at the address a browser takes. The number of questions GitHub answers in an hour does not
    /// count there. None: the release or the file has a name that could turn into another address.
    pub fn direct(&self, repo: &str, r: &Release, a: &Asset) -> Option<Asset> {
        let plain = |s: &str| !s.is_empty() && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        (good_repo(repo) && plain(&r.tag) && plain(&a.name)).then(|| Asset { url: format!("{}/{repo}/releases/download/{}/{}", self.web, r.tag, a.name), ..a.clone() })
    }
    /// Download a file of a release. The key is not passed on to the storage it is kept in.
    pub fn download(&self, t: Option<&Token>, a: &Asset, mut each: impl FnMut(&[u8]) -> std::io::Result<()>) -> Res<()> {
        // The key goes to the interface of GitHub only.
        if !a.url.starts_with(&format!("{}/", self.api)) && (t.is_some() || !a.url.starts_with(&format!("{}/", self.web))) { return stop("The release points to another place than GitHub.") }
        let mut b = self.agent.get(&a.url).header("Accept", "application/octet-stream");
        if let Some(t) = t { b = b.header("Authorization", format!("Bearer {}", t.token)) }
        let r = b.call().map_err(|e| Trouble::Offline(e.to_string()))?;
        match r.status().as_u16() { 200 => {} 401 => return Err(Trouble::SignIn), c => return Err(Trouble::Offline(format!("GitHub answered {c}"))) }
        let mut body = r.into_body().into_reader();
        let mut buf = vec![0; 1 << 16];
        loop {
            let n = body.read(&mut buf).map_err(|e| Trouble::Offline(e.to_string()))?;
            if n == 0 { return Ok(()) }
            each(&buf[..n]).map_err(|e| Trouble::Stop(format!("The update could not be saved: {e}")))?;
        }
    }
}

impl Default for Github {
    fn default() -> Self {
        Self::new()
    }
}
fn token(v: &Value) -> Option<Token> { let t = v["access_token"].as_str().filter(|t| !t.is_empty())?; Some(Token { token: t.into(), refresh: v["refresh_token"].as_str().unwrap_or("").into(), until: v["expires_in"].as_u64().map_or(0, |s| seconds() + s) }) }
/// `owner/name`, and nothing that could turn into another address.
pub fn good_repo(s: &str) -> bool { let ok = |p: &str| !p.is_empty() && p.len() <= 100 && p != "." && p != ".." && p.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')); s.split_once('/').is_some_and(|(a, b)| ok(a) && ok(b)) }

// ---------------------------------------------------------------- keychain

/// Where the token is. The keychain of the computer, or memory when there is none: then the
/// connection lasts until the program is closed. Never a file.
pub trait Keychain: Send + Sync {
    fn get(&self) -> Result<Option<Token>, String>;
    fn set(&self, t: &Token) -> Result<(), String>;
    fn clear(&self) -> Result<(), String>;
}
pub struct System;
impl System { fn entry() -> Result<keyring::v1::Entry, String> { keyring::v1::Entry::new("c4composer", "github").map_err(|e| e.to_string()) } }
impl Keychain for System {
    fn get(&self) -> Result<Option<Token>, String> { match Self::entry()?.get_password() { Ok(s) => Ok(serde_json::from_str(&s).ok()), Err(keyring::v1::Error::NoEntry) => Ok(None), Err(e) => Err(e.to_string()) } }
    fn set(&self, t: &Token) -> Result<(), String> {
        let s = serde_json::to_string(t).map_err(|e| e.to_string())?;
        Self::entry()?.set_password(&s).map_err(|e| e.to_string())?;
        if self.get()?.as_ref() == Some(t) { Ok(()) } else { Err("the keychain did not keep it".into()) }
    }
    fn clear(&self) -> Result<(), String> { match Self::entry()?.delete_credential() { Ok(()) | Err(keyring::v1::Error::NoEntry) => Ok(()), Err(e) => Err(e.to_string()) } }
}
