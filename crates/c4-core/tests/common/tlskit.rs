//! Throw-away certificates and a controller REST stand-in for the loopback tests.
#![allow(dead_code)]

use openssl::asn1::Asn1Time;
use openssl::bn::{BigNum, MsbOption};
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::ssl::{SslContext, SslContextBuilder, SslMethod, SslVerifyMode};
use openssl::x509::extension::{BasicConstraints, KeyUsage};
use openssl::x509::{X509NameBuilder, X509};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// A certificate with `common_name`. With `issuer` it is signed by that CA, otherwise it
/// is self-signed; `ca` marks it as a certificate authority.
pub fn make_cert(common_name: &str, issuer: Option<(&X509, &PKey<Private>)>, ca: bool) -> (X509, PKey<Private>) {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut name = X509NameBuilder::new().unwrap();
    name.append_entry_by_text("CN", common_name).unwrap();
    let name = name.build();
    let mut b = X509::builder().unwrap();
    b.set_version(2).unwrap();
    let mut serial = BigNum::new().unwrap();
    serial.rand(64, MsbOption::MAYBE_ZERO, false).unwrap();
    b.set_serial_number(&serial.to_asn1_integer().unwrap()).unwrap();
    b.set_subject_name(&name).unwrap();
    b.set_issuer_name(issuer.map(|(c, _)| c.subject_name()).unwrap_or(&name)).unwrap();
    b.set_pubkey(&key).unwrap();
    b.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
    b.set_not_after(&Asn1Time::days_from_now(2).unwrap()).unwrap();
    if ca {
        b.append_extension(BasicConstraints::new().critical().ca().build().unwrap()).unwrap();
        b.append_extension(KeyUsage::new().critical().key_cert_sign().crl_sign().build().unwrap())
            .unwrap();
    }
    b.sign(issuer.map(|(_, k)| k).unwrap_or(&key), MessageDigest::sha256()).unwrap();
    (b.build(), key)
}

/// A folder under the test's own temporary folder, removed when dropped.
pub struct Files {
    pub dir: PathBuf,
}

impl Files {
    pub fn new(tag: &str) -> Files {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("kit-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Files { dir }
    }
    pub fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A TLS server context with this certificate. `want_client_cert` asks for (and accepts
/// any) client certificate, like a controller does.
pub fn server_ctx(cert: &X509, key: &PKey<Private>, want_client_cert: bool) -> SslContext {
    let mut b = SslContextBuilder::new(SslMethod::tls_server()).unwrap();
    b.set_certificate(cert).unwrap();
    b.set_private_key(key).unwrap();
    if want_client_cert {
        b.set_verify_callback(SslVerifyMode::PEER, |_, _| true);
    }
    b.build()
}

/// One HTTP request as a stand-in server saw it.
#[derive(Debug, Clone)]
pub struct Seen {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Seen {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// The state of the controller REST stand-in: driver files by name, and what was asked.
#[derive(Default)]
pub struct RestState {
    pub files: Mutex<BTreeMap<String, Vec<u8>>>,
    pub seen: Mutex<Vec<Seen>>,
    /// Files that are there, but that the list does not name.
    pub unlisted: Mutex<Vec<String>>,
    /// Files beside the project, by their path without the first slash (`media/images/a.jpg`). They can only be read here.
    pub beside: Mutex<BTreeMap<String, Vec<u8>>>,
}

pub const LOCAL_TOKEN: &str = "LOCAL-TOKEN-FOR-TESTS";

/// Read one request, answer it like the controller's `/api/v1` service, close.
/// `has_client_cert` says whether the TLS peer showed a certificate (`localjwt` needs it).
pub async fn serve_rest<S: AsyncRead + AsyncWrite + Unpin>(mut s: S, state: Arc<RestState>, has_client_cert: bool) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        match s.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("").to_string());
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect();
    let len: usize = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        match s.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    let seen = Seen { method: method.clone(), target: target.clone(), headers, body: body.clone() };
    let authed = seen.header("authorization") == Some(&format!("Bearer {LOCAL_TOKEN}")[..]);
    state.seen.lock().unwrap().push(seen);

    let path = target.strip_prefix("/api/v1/").unwrap_or("?");
    let json = |v: serde_json::Value| (200u16, "application/json", v.to_string().into_bytes());
    let (status, ctype, out): (u16, &str, Vec<u8>) = if method == "POST" && path == "localjwt" {
        if has_client_cert {
            json(serde_json::json!({ "token": LOCAL_TOKEN }))
        } else {
            (401, "application/json", b"{\"error\":\"no certificate\"}".to_vec())
        }
    } else if method == "GET" && path == "director_info" {
        json(serde_json::json!({ "name": "stand-in", "version": "0.0.0" }))
    } else if method == "GET" && path == "status" {
        json(serde_json::json!({ "status": "ok" }))
    } else if !authed {
        (401, "application/json", b"{\"error\":\"Unauthorized\"}".to_vec())
    } else if method == "GET" && path.starts_with("drivers/files?") {
        // Like the controller: one list per kind. The stand-in calls .c4z files "not a
        // proxy, not an agent" and everything else a proxy.
        let files = state.files.lock().unwrap();
        let (agents, proxies) = (path.contains("isAgent%22%3Atrue"), path.contains("isProxy%22%3Atrue"));
        let unlisted = state.unlisted.lock().unwrap();
        let rows: Vec<serde_json::Value> = files
            .iter()
            .filter(|(n, _)| !unlisted.contains(n))
            .filter(|(n, _)| !agents && (n.to_lowercase().ends_with(".c4z") != proxies))
            .map(|(n, b)| serde_json::json!({ "filename": n, "size": b.len() }))
            .collect();
        json(serde_json::Value::Array(rows))
    } else if let (Some(at), "GET") = (path.strip_prefix("storage/"), method.as_str()) {
        let (at, all) = (at.trim_matches('/'), state.beside.lock().unwrap());
        let below: Vec<&str> = all.keys().filter_map(|k| k.strip_prefix(at)?.strip_prefix('/')).collect();
        let mut rows: Vec<serde_json::Value> = below.iter().map(|k| match k.split_once('/') { Some((d, _)) => serde_json::json!({ "name": d, "type": "directory" }), None => serde_json::json!({ "name": k, "type": "file" }) }).collect();
        rows.dedup();
        match all.get(at) {
            Some(b) => (200, "application/octet-stream", b.clone()),
            None if !rows.is_empty() => json(serde_json::Value::Array(rows)),
            None => (404, "application/json", b"{}".to_vec()),
        }
    } else if let Some(rest) = path.strip_prefix("drivers/files/") {
        let (name, info) = match rest.strip_suffix("/info") {
            Some(n) => (n, true),
            None => (rest, false),
        };
        let name = name.replace("%20", " ");
        let mut files = state.files.lock().unwrap();
        match (method.as_str(), info) {
            ("GET", true) => match files.get(&name) {
                Some(b) => json(serde_json::json!({ "filename": name, "size": b.len() })),
                None => (404, "application/json", b"{}".to_vec()),
            },
            ("GET", false) => match files.get(&name) {
                Some(b) => (200, "application/octet-stream", b.clone()),
                None => (404, "application/json", b"{}".to_vec()),
            },
            ("PUT", false) => {
                files.insert(name, body);
                json(serde_json::json!({ "ok": true }))
            }
            _ => (405, "application/json", b"{}".to_vec()),
        }
    } else {
        (404, "application/json", b"{}".to_vec())
    };
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        out.len()
    );
    let _ = s.write_all(head.as_bytes()).await;
    let _ = s.write_all(&out).await;
    let _ = s.flush().await;
    let _ = s.shutdown().await;
}
