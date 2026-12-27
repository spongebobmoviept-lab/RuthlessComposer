//! The controller's own HTTPS service (port 443): driver files and status. No cloud.
//!
//! A port of `engine/c4rest.py`. `POST /api/v1/localjwt` with the dealer client certificate
//! returns a local token; that token then allows `GET`/`PUT` on `/api/v1/drivers/files`.
//! A `PUT` of the raw driver bytes is how Composer installs a driver file.
//!
//! Proven by the Python engine on a 4.3.0 controller. From this crate it is checked
//! against a stand-in server only (`tests/rest_loopback.rs`): **untested live**.

use crate::director::{ConnectOptions, Identity};
use crate::error::{Error, Result};
use crate::guard;
use crate::http::{self, quote, urlencode, Reply, Request};
use crate::net::Dialer;
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;

/// The controller's HTTPS port.
pub const REST_PORT: u16 = 443;

/// One driver file as the controller lists it. Fields the controller did not send are
/// empty; `raw` keeps everything it did send.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct DriverFile {
    /// File name (`light_v2.c4z`).
    pub filename: String,
    /// The whole row as received.
    pub raw: Value,
}

/// Client for the controller's `/api/v1` service.
///
/// One request per connection, like the Python client. The local token is fetched on the
/// first call that needs it and kept for the life of this value.
#[derive(Debug)]
pub struct ControllerRest {
    dialer: Dialer,
    host_header: String,
    /// The name this controller is marked look only by (see [`guard::set_host_read_only`]).
    system: String,
    practice: Option<std::sync::Arc<guard::Practice>>,
    timeout: Duration,
    token: Mutex<Option<String>>,
}

impl ControllerRest {
    /// The service on `host:443`, reached over TLS with the client certificate and no
    /// server-certificate check (as the Director session does).
    pub fn new(host: &str, identity: &Identity) -> ControllerRest {
        ControllerRest::with_port(host, REST_PORT, identity, &ConnectOptions::default())
    }

    /// The same on another port or with other TLS options.
    pub fn with_port(host: &str, port: u16, identity: &Identity, opts: &ConnectOptions) -> ControllerRest {
        ControllerRest::over(Dialer::tls(host, port, identity, opts), &host_header(host, port, REST_PORT)).system(host)
    }

    /// Through a tunnel's `https` service, where the tunnel's own TLS already ends at the
    /// controller: plain HTTP to a loopback port (Python: `plain=True`).
    pub fn plain(host: &str, port: u16) -> ControllerRest {
        ControllerRest::over(
            Dialer::tcp(host, port, Duration::from_secs(15)),
            &host_header(host, port, 80),
        )
    }

    /// Over any dialer (for example a relay service opened by the remote transport).
    /// `host_header` is what goes in the `Host` header.
    pub fn over(dialer: Dialer, host_header: &str) -> ControllerRest {
        ControllerRest {
            dialer,
            host_header: host_header.to_string(),
            system: host_header.to_string(),
            practice: None,
            timeout: Duration::from_secs(30),
            token: Mutex::new(None),
        }
    }

    /// The name this controller is marked look only by, when it is not the host of the address:
    /// the controller id of a remote system.
    pub fn system(mut self, name: &str) -> ControllerRest {
        self.system = name.to_string();
        self
    }

    /// For a practice run: reading works, installing stops and is written down in `run`.
    pub fn practice(mut self, run: Option<std::sync::Arc<guard::Practice>>) -> ControllerRest {
        self.practice = run;
        self
    }

    /// Time limit for one request, connection included (default 30 s). A large driver
    /// file on a slow link may need more.
    pub fn timeout(mut self, timeout: Duration) -> ControllerRest {
        self.timeout = timeout;
        self
    }

    /// One request under `/api/v1/`. `auth` adds the local token (fetching it first if
    /// needed). A status of 300 or more is an error that names the method, the path
    /// without its query, and the status.
    pub async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
        auth: bool,
        content_type: Option<&str>,
    ) -> Result<Vec<u8>> {
        if method != "GET" {
            let call = format!("{method} {path}");
            if let Some(run) = self.practice.clone().or_else(|| guard::PRACTICE.try_with(|p| p.clone()).ok()) {
                run.stop(&call, format!("{} bytes", body.as_ref().map_or(0, Vec::len)));
                return Err(Error::Practice { call });
            }
            if guard::is_host_read_only(&self.system) {
                return Err(Error::ReadOnly { call });
            }
            guard::sends();
        }
        let token = if auth { Some(self.ensure_token().await?) } else { None };
        self.checked(method, path, body, token.as_deref(), content_type).await
    }

    async fn checked(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
        token: Option<&str>,
        content_type: Option<&str>,
    ) -> Result<Vec<u8>> {
        let reply = self.exchange(method, path, body, token, content_type).await?;
        if reply.status >= 300 {
            return Err(Error::Fault {
                method: format!("{method} {}", path.split('?').next().unwrap_or(path)),
                message: format!("HTTP {}", reply.status),
            });
        }
        Ok(reply.body)
    }

    async fn exchange(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
        token: Option<&str>,
        content_type: Option<&str>,
    ) -> Result<Reply> {
        let mut req = Request::new(method, &self.host_header, &format!("/api/v1/{path}")).header("Accept", "application/json");
        if let Some(t) = token {
            req = req.header("Authorization", format!("Bearer {t}"));
        }
        if let Some(ct) = content_type {
            req = req.header("Content-Type", ct);
        }
        req.body = body;
        let what = format!("{method} {}", path.split('?').next().unwrap_or(path));
        let work = async {
            let mut stream = self.dialer.dial().await?;
            http::send(&mut stream, &req).await
        };
        // Driver files can be large (a door station is 70 MB+) and slow over a relay tunnel; the 30 s
        // default is meant for small calls. Give the driver endpoint far more room.
        let limit = if path.starts_with("drivers/files/") { self.timeout.max(Duration::from_secs(900)) } else { self.timeout };
        tokio::time::timeout(limit, work)
            .await
            .map_err(|_| Error::Timeout { method: what })?
    }

    async fn ensure_token(&self) -> Result<String> {
        if let Some(t) = self.token.lock().unwrap().clone() {
            return Ok(t);
        }
        self.login().await
    }

    /// `POST localjwt`: trade the client certificate for the controller's local token.
    /// The token is kept inside this value and returned; do not log it.
    pub async fn login(&self) -> Result<String> {
        let body = self.checked("POST", "localjwt", Some(Vec::new()), None, None).await?;
        let v: Value = serde_json::from_slice(&body)
            .map_err(|e| Error::Invalid(format!("the controller's token reply is not JSON: {e}")))?;
        let token = v
            .get("token")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Invalid("the controller's token reply has no token".to_string()))?
            .to_string();
        *self.token.lock().unwrap() = Some(token.clone());
        Ok(token)
    }

    /// Forget the local token (the next call that needs one fetches a new one).
    pub fn forget_token(&self) {
        *self.token.lock().unwrap() = None;
    }

    async fn json(&self, method: &str, path: &str, auth: bool) -> Result<Value> {
        let body = self.request(method, path, None, auth, None).await?;
        serde_json::from_slice(&body).map_err(|e| Error::Invalid(format!("the controller's reply is not JSON: {e}")))
    }

    /// `GET director_info` (no token needed).
    pub async fn info(&self) -> Result<Value> {
        self.json("GET", "director_info", false).await
    }

    /// `GET status` (no token needed).
    pub async fn status(&self) -> Result<Value> {
        self.json("GET", "status", false).await
    }

    /// `GET drivers/files?query={"isProxy":..,"isAgent":..}`: the driver files on the
    /// controller of one kind. All four combinations together are every file.
    pub async fn list_drivers(&self, agents: bool, proxies: bool) -> Result<Value> {
        self.json("GET", &list_drivers_path(agents, proxies), true).await
    }

    /// Every driver file on the controller (the four `list_drivers` combinations), by file
    /// name, without duplicates.
    pub async fn list_all_drivers(&self) -> Result<Vec<DriverFile>> {
        let mut out: Vec<DriverFile> = Vec::new();
        for agents in [false, true] {
            for proxies in [false, true] {
                let v = self.list_drivers(agents, proxies).await?;
                for row in v.as_array().into_iter().flatten() {
                    let Some(name) = row.get("filename").and_then(Value::as_str) else { continue };
                    if !out.iter().any(|d| d.filename.eq_ignore_ascii_case(name)) {
                        out.push(DriverFile {
                            filename: name.to_string(),
                            raw: row.clone(),
                        });
                    }
                }
            }
        }
        out.sort_by_key(|d| d.filename.to_lowercase());
        Ok(out)
    }

    /// `GET drivers/files/<name>/info`.
    pub async fn driver_info(&self, filename: &str) -> Result<Value> {
        self.json("GET", &format!("drivers/files/{}/info", quote(filename)), true)
            .await
    }

    /// `GET drivers/files/<name>`: the driver file's bytes.
    pub async fn get_driver(&self, filename: &str) -> Result<Vec<u8>> {
        self.request("GET", &format!("drivers/files/{}", quote(filename)), None, true, None)
            .await
    }

    /// `PUT drivers/files/<name>`: install or replace a driver file, then read its info
    /// back from the controller. Refuses a name that is not `.c4i`/`.c4z` and a `.c4z`
    /// that is not a zip file, before anything is sent.
    ///
    /// The info is `Null` when the controller has none: 3.4.2 answers 404 for some two
    /// seconds, 4.3.0 always does when `driver.xml` begins with an XML declaration. The
    /// driver is there and works in both cases; to be sure read the file back
    /// ([`ControllerRest::put_driver_verified`]).
    pub async fn put_driver(&self, filename: &str, content: &[u8]) -> Result<Value> {
        check_driver_file(filename, content)?;
        self.request(
            "PUT",
            &format!("drivers/files/{}", quote(filename)),
            Some(content.to_vec()),
            true,
            Some("application/octet-stream"),
        )
        .await?;
        match self.driver_info(filename).await {
            Err(Error::Fault { message, .. }) if message == "HTTP 404" => Ok(Value::Null),
            said => said,
        }
    }

    /// `DELETE drivers/files/<name>`: take a driver file off the controller. It does **not**
    /// look whether a device uses it: ask first. 3.4.2 lists the file two seconds longer.
    pub async fn delete_driver(&self, filename: &str) -> Result<()> {
        self.request("DELETE", &format!("drivers/files/{}", quote(filename)), None, true, None).await.map(drop)
    }

    /// [`ControllerRest::put_driver`], then read the file back and compare every byte
    /// (what the Python `smart_add.ControllerFiles.put` does).
    pub async fn put_driver_verified(&self, filename: &str, content: &[u8]) -> Result<Value> {
        let info = self.put_driver(filename, content).await?;
        // An older controller needs a moment before it hands out the new file.
        for _ in 0..20 {
            match self.get_driver(filename).await {
                Ok(back) if back == content => return Ok(info),
                Ok(_) | Err(Error::Fault { .. }) => tokio::time::sleep(Duration::from_millis(500)).await,
                Err(e) => return Err(e),
            }
        }
        Err(Error::Invalid(format!("{filename} did not read back the same")))
    }

    // -------------------------------------------------------------- files beside the project
    //
    // Sounds, pictures, wallpaper. The controller opens what is below `/media`, `/tmp`, `/mnt/internal`,
    // `/opt/control4/var/drivers` and `/opt/ovrc-fob/data`; the rest is 403. **live** on 3.4.2 and 4.3.0.

    /// `GET storage/<path>`: what a folder holds, `(name, kind)`; the kinds are `file`, `directory` and `symbolic`
    /// (a link). Empty when there is no such folder. A link to a folder can be listed like a folder.
    pub async fn list_folder(&self, path: &str) -> Result<Vec<(String, String)>> {
        let list = match self.json("GET", &storage(path), true).await {
            Err(Error::Fault { message, .. }) if message == "HTTP 404" => return Ok(vec![]),
            said => said?,
        };
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        Ok(list.as_array().into_iter().flatten().map(|f| (text(f, "name"), text(f, "type"))).filter(|(n, _)| is_plain(n)).collect())
    }

    /// All files below a folder, named from there (`custom/lake.jpg`). Links in it are not followed.
    pub async fn files_below(&self, path: &str) -> Result<Vec<String>> {
        let (mut out, mut open) = (vec![], vec![String::new()]);
        while let Some(at) = open.pop() {
            for (name, kind) in self.list_folder(&format!("{path}/{at}")).await? {
                match kind.as_str() {
                    "file" => out.push(format!("{at}{name}")),
                    "directory" if at.matches('/').count() < 8 => open.push(format!("{at}{name}/")),
                    _ => {}
                }
            }
        }
        out.sort();
        Ok(out)
    }

    /// One file, by its path on the controller.
    pub async fn get_file(&self, path: &str) -> Result<Vec<u8>> {
        self.request("GET", &storage(path), None, true, None).await
    }

    /// Put a file there, over an old one, and read it back. Its folder is made first: a real controller answers 500
    /// to a file for a folder it does not have.
    pub async fn put_file(&self, path: &str, content: &[u8]) -> Result<()> {
        if let Some((folder, _)) = path.rsplit_once('/') {
            if self.json("GET", &storage(folder), true).await.is_err() {
                self.make_folder(folder).await?;
            }
        }
        // The web service loses its own temporary file now and then (a virtual controller does so often) and says 500.
        for again in [true, true, true, true, true, true, true, false] {
            match self.request("PUT", &format!("{}?filetype=file", storage(path)), Some(content.to_vec()), true, Some("application/octet-stream")).await {
                Err(Error::Fault { message, .. }) if again && message == "HTTP 500" => tokio::time::sleep(Duration::from_millis(200)).await,
                said => { said?; break }
            }
        }
        if self.get_file(path).await? != content {
            return Err(Error::Invalid(format!("{path} did not read back the same")));
        }
        Ok(())
    }

    /// Make a folder, and those above it.
    pub async fn make_folder(&self, path: &str) -> Result<()> {
        self.request("PUT", &format!("{}?filetype=directory", storage(path)), None, true, None).await.map(drop)
    }

    /// Delete a file, or a folder with everything in it.
    pub async fn delete_file(&self, path: &str) -> Result<()> {
        self.request("DELETE", &storage(path), None, true, None).await.map(drop)
    }
}

/// `/media/announcements/Door bell.wav` as the web service wants it.
fn storage(path: &str) -> String {
    path.split('/').filter(|p| !p.is_empty()).fold("storage".to_string(), |all, p| format!("{all}/{}", quote(p)))
}
/// A name without a path in it.
fn is_plain(name: &str) -> bool {
    !(name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']))
}

/// The checks `put_driver` makes before sending.
pub fn check_driver_file(filename: &str, content: &[u8]) -> Result<()> {
    let lower = filename.to_lowercase();
    if !(lower.ends_with(".c4i") || lower.ends_with(".c4z")) {
        return Err(Error::Invalid("driver files end in .c4i or .c4z".to_string()));
    }
    if filename.contains('/') || filename.contains('\\') {
        return Err(Error::Invalid("a driver file name has no folder in it".to_string()));
    }
    if lower.ends_with(".c4z") && !content.starts_with(b"PK") {
        return Err(Error::Invalid("not a valid .c4z file".to_string()));
    }
    Ok(())
}

/// The path (under `/api/v1/`) of the driver list of one kind.
pub fn list_drivers_path(agents: bool, proxies: bool) -> String {
    let q = format!("{{\"isProxy\":{proxies},\"isAgent\":{agents}}}");
    format!("drivers/files?{}", urlencode(&[("query", &q)]))
}

fn host_header(host: &str, port: u16, default_port: u16) -> String {
    // http.client leaves the port out when it is the scheme's default.
    let h = if host.contains(':') { format!("[{host}]") } else { host.to_string() };
    if port == default_port {
        h
    } else {
        format!("{h}:{port}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_path_matches_python() {
        // urlencode({"query": json.dumps({"isProxy": False, "isAgent": True}, separators=(",", ":"))})
        assert_eq!(
            list_drivers_path(true, false),
            "drivers/files?query=%7B%22isProxy%22%3Afalse%2C%22isAgent%22%3Atrue%7D"
        );
    }

    #[test]
    fn bad_driver_files_are_refused_before_sending() {
        assert!(check_driver_file("notes.txt", b"PK").is_err());
        assert!(check_driver_file("x.c4z", b"<devicedata>").is_err());
        assert!(check_driver_file("../x.c4i", b"<devicedata>").is_err());
        assert!(check_driver_file("x.c4i", b"<devicedata>").is_ok());
        assert!(check_driver_file("X.C4Z", b"PK\x03\x04").is_ok());
    }

    #[test]
    fn host_header_like_http_client() {
        assert_eq!(host_header("192.0.2.10", 443, 443), "192.0.2.10");
        assert_eq!(host_header("127.0.0.1", 40123, 80), "127.0.0.1:40123");
    }
}
