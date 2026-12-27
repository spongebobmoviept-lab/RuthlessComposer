//! A GitHub on this computer, just enough of it, for the tests. Nothing here leaves the machine.
#![allow(dead_code)]
use area::{Value, json};
use field::github::{Github, Keychain, Token};
use field::service::Service;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct Seen { pub method: String, pub path: String, pub key: String, pub body: Value }
#[derive(Default)]
pub struct Hub {
    pub seen: Vec<Seen>,
    pub private: bool,
    pub issues: Vec<Value>,
    pub files: std::collections::BTreeMap<String, String>,
    pub releases: Value,
    /// The public page: versions, issues of the maker, and whether it is there at all.
    pub open: Value,
    pub notices: Vec<Value>,
    pub down: bool,
    /// The questions of this hour are used up: the interface answers no more, the pages for a browser still do.
    pub limited: bool,
    pub assets: std::collections::BTreeMap<String, Vec<u8>>,
    pub approved: bool,
    /// The next issue is made, but the answer gets lost.
    pub lose_answer: bool,
    pub scopes: String,
    pub short_token: bool,
    /// Requests to the storage server with the key of the user in them.
    pub leaked: usize,
}
pub struct Fake { pub hub: Arc<Mutex<Hub>>, pub url: String, pub addr: std::net::SocketAddr }

impl Fake {
    pub fn new() -> Fake {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let hub = Arc::new(Mutex::new(Hub { private: true, releases: json!([]), open: json!([]), ..Hub::default() }));
        let h = hub.clone();
        std::thread::spawn(move || for s in l.incoming().flatten() { let h = h.clone(); std::thread::spawn(move || { let _ = serve(s, h, addr); }); });
        Fake { hub, url: format!("http://{addr}"), addr }
    }
    pub fn count(&self, method: &str, part: &str) -> usize { self.hub.lock().unwrap().seen.iter().filter(|s| s.method == method && s.path.contains(part)).count() }
    /// Everything that was ever sent, as one text, files decoded.
    pub fn all_text(&self) -> String { let h = self.hub.lock().unwrap(); format!("{:?} {:?} {:?}", h.issues, h.files, h.seen.iter().filter(|s| !s.path.contains("/contents/")).map(|s| format!("{} {}", s.path, s.body)).collect::<Vec<_>>()) }
    /// The same version on the public page instead.
    pub fn release_open(&self, version: &str, notes: &str, file: Vec<u8>) {
        self.release(version, notes, file, None);
        let mut h = self.hub.lock().unwrap();
        let v = h.releases.as_array_mut().unwrap().pop().unwrap();
        let v: Value = serde_json::from_str(&v.to_string().replace("/repos/demo/composer/", "/repos/maker/open/")).unwrap();
        h.open.as_array_mut().unwrap().push(v);
    }
    pub fn notice(&self, number: u64, who: &str, title: &str, body: &str, labels: &[&str]) {
        let l: Vec<Value> = labels.iter().map(|l| json!({ "name": l })).collect();
        self.hub.lock().unwrap().notices.push(json!({ "number": number, "state": "open", "title": title, "body": body, "user": { "login": who }, "labels": l, "created_at": "2026-12-26T10:00:00Z" }));
    }
    pub fn release(&self, version: &str, notes: &str, file: Vec<u8>, sum: Option<&str>) {
        use sha2::Digest;
        let name = field::update::file_name(version);
        let have: String = sha2::Sha256::digest(&file).iter().map(|b| format!("{b:02x}")).collect();
        let mut h = self.hub.lock().unwrap();
        let (a, b) = (format!("{version}-1"), format!("{version}-2"));
        let v = json!({ "tag_name": format!("v{version}"), "name": "", "body": notes, "published_at": "2026-12-20T10:00:00Z", "assets": [
            { "name": name, "url": format!("{}/repos/demo/composer/releases/assets/{a}", self.url), "size": file.len() }, { "name": "SHA256SUMS", "url": format!("{}/repos/demo/composer/releases/assets/{b}", self.url), "size": 100 }] });
        h.releases.as_array_mut().unwrap().push(v);
        h.assets.insert(a, file);
        h.assets.insert(b, format!("{}  {name}\n", sum.unwrap_or(&have)).into_bytes());
    }
    /// Like `release`, but a pre-release (a test version): only a tester is offered it.
    pub fn release_pre(&self, version: &str, notes: &str, file: Vec<u8>, sum: Option<&str>) {
        self.release(version, notes, file, sum);
        if let Some(v) = self.hub.lock().unwrap().releases.as_array_mut().unwrap().last_mut() { v["prerelease"] = json!(true); }
    }
}

impl Default for Fake {
    fn default() -> Self {
        Self::new()
    }
}

fn serve(s: TcpStream, hub: Arc<Mutex<Hub>>, addr: std::net::SocketAddr) -> std::io::Result<()> {
    let mut r = BufReader::new(s.try_clone()?);
    let mut s = s;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line)? == 0 { return Ok(()) }
        let mut p = line.split_whitespace();
        let (method, path) = (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string());
        let (mut len, mut key, mut host) = (0usize, String::new(), String::new());
        loop {
            let mut h = String::new();
            r.read_line(&mut h)?;
            let h = h.trim();
            if h.is_empty() { break }
            let (k, v) = h.split_once(':').unwrap_or((h, ""));
            match k.to_lowercase().as_str() { "content-length" => len = v.trim().parse().unwrap_or(0), "authorization" => key = v.trim().into(), "host" => host = v.trim().into(), _ => {} }
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body)?;
        let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let mut h = hub.lock().unwrap();
        h.seen.push(Seen { method: method.clone(), path: path.clone(), key: key.clone(), body: body.clone() });
        let mut head = String::new();
        let mut raw: Option<Vec<u8>> = None;
        let known = key == "Bearer test-key-0001" || key == "Bearer renewed-key";
        let (code, v) = if let Some(id) = path.strip_prefix("/storage/") {
            if host.starts_with("localhost") && !key.is_empty() { h.leaked += 1 }
            raw = h.assets.get(id).cloned();
            (200, Value::Null)
        } else if path == "/login/device/code" { (200, json!({ "device_code": "dev-1", "user_code": "WDJB-MJHT", "verification_uri": "https://github.com/login/device", "interval": 1, "expires_in": 900 })) }
        else if path == "/login/oauth/access_token" {
            if body["grant_type"] == "refresh_token" { (200, if body["refresh_token"] == "renew-1" { json!({ "access_token": "renewed-key", "refresh_token": "renew-2", "expires_in": 28800 }) } else { json!({ "error": "bad_refresh_token" }) }) }
            else if h.approved { (200, if h.short_token { json!({ "access_token": "test-key-0001", "refresh_token": "renew-1", "expires_in": 10 }) } else { json!({ "access_token": "test-key-0001" }) }) } else { (200, json!({ "error": "authorization_pending" })) }
        }
        else if path.starts_with("/repos/maker/open/") && method == "GET" {
            assert!(key.is_empty(), "the public page is read without a key");
            if h.limited { head = "Retry-After: 1200\r\nX-RateLimit-Remaining: 0\r\n".into(); (403, json!({ "message": "API rate limit exceeded" })) }
            else if h.down { (404, json!({ "message": "Not Found" })) }
            else if path.contains("/issues") { (200, Value::Array(h.notices.clone())) }
            else if let Some(id) = path.strip_prefix("/repos/maker/open/releases/assets/") { head = format!("Location: http://localhost:{}/storage/{id}\r\n", addr.port()); (302, Value::Null) }
            else { (200, h.open.clone()) }
        }
        else if let Some(f) = path.strip_prefix("/maker/open/releases/download/v") {
            assert!(key.is_empty(), "no key goes to the page of the release");
            let (version, name) = f.split_once('/').unwrap();
            head = format!("Location: http://localhost:{}/storage/{version}-{}\r\n", addr.port(), if name == "SHA256SUMS" { 2 } else { 1 });
            (302, Value::Null)
        }
        else if !known { (401, json!({ "message": "Bad credentials" })) }
        else if path == "/user" { if !h.scopes.is_empty() { head = format!("X-OAuth-Scopes: {}\r\n", h.scopes) } (200, json!({ "login": "demo" })) }
        else if path.starts_with("/user/repos") { (200, json!([{ "full_name": "demo/composer", "private": true }, { "full_name": "demo/open", "private": false }])) }
        else if path == "/repos/demo/composer" { (200, json!({ "full_name": "demo/composer", "private": h.private, "has_issues": true })) }
        else if path == "/repos/demo/open" { (200, json!({ "full_name": "demo/open", "private": false })) }
        else if let Some(f) = path.strip_prefix("/repos/demo/composer/contents/") {
            if method == "PUT" { use base64::Engine; let t = String::from_utf8(base64::engine::general_purpose::STANDARD.decode(body["content"].as_str().unwrap()).unwrap()).unwrap(); if h.files.contains_key(f) { (422, json!({ "message": "sha was not supplied" })) } else { h.files.insert(f.into(), t); (201, json!({ "content": {} })) } } else { (200, json!({})) }
        }
        else if path.starts_with("/repos/demo/composer/issues") {
            let number = path.rsplit('/').next().and_then(|n| n.parse::<usize>().ok());
            match (method.as_str(), number) {
                ("POST", _) => {
                    let n = h.issues.len() + 1;
                    let mut i = body.clone();
                    i["number"] = json!(n); i["html_url"] = json!(format!("https://github.com/demo/composer/issues/{n}"));
                    h.issues.push(i.clone());
                    if std::mem::take(&mut h.lose_answer) { return Ok(()) }
                    (201, i)
                }
                ("PATCH", Some(n)) => { h.issues[n - 1]["body"] = body["body"].clone(); (200, h.issues[n - 1].clone()) }
                _ => { let label = path.split("labels=").nth(1).unwrap_or("").to_string(); (200, Value::Array(h.issues.iter().filter(|i| i["labels"].as_array().unwrap().iter().any(|l| *l == label.as_str())).cloned().collect())) }
            }
        }
        else if let Some(id) = path.strip_prefix("/repos/demo/composer/releases/assets/") { head = format!("Location: http://localhost:{}/storage/{id}\r\n", addr.port()); (302, Value::Null) }
        else if path.starts_with("/repos/demo/composer/releases") { (200, h.releases.clone()) }
        else { (404, json!({ "message": "Not Found" })) };
        drop(h);
        let out = raw.unwrap_or_else(|| v.to_string().into_bytes());
        write!(s, "HTTP/1.1 {code} X\r\n{head}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n", out.len())?;
        s.write_all(&out)?;
        s.flush()?;
    }
}

/// A keychain in memory.
#[derive(Clone, Default)]
pub struct Chain(pub Arc<Mutex<Option<Token>>>);
impl Keychain for Chain {
    fn get(&self) -> Result<Option<Token>, String> { Ok(self.0.lock().unwrap().clone()) }
    fn set(&self, t: &Token) -> Result<(), String> { *self.0.lock().unwrap() = Some(t.clone()); Ok(()) }
    fn clear(&self) -> Result<(), String> { *self.0.lock().unwrap() = None; Ok(()) }
}
pub struct Dir(pub PathBuf);
impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
pub fn dir() -> Dir {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("field-test-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}
pub fn service(d: &Dir, url: &str, chain: &Chain) -> Arc<Service> {
    let conf = d.0.join("field.json");
    if !conf.exists() { std::fs::write(&conf, r#"{ "client_id": "test-client" }"#).unwrap() }
    Service::new(d.0.clone(), d.0.clone(), d.0.join("app"), Github::at(url, url), Box::new(chain.clone()))
}
/// Signed in, with the repository chosen.
pub fn ready(d: &Dir, f: &Fake) -> Arc<Service> {
    let s = service(d, &f.url, &Chain::default());
    s.connect_with_key("test-key-0001").unwrap();
    s.call("github_repository", json!({ "name": "demo/composer" })).unwrap();
    s
}
