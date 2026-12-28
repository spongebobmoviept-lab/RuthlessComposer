//! From-scratch Composer Pro certificate enrollment.
//!
//! A fresh machine with only a dealer email + password gets its client certificate the same
//! way Composer Pro does on activation: it makes its own EC P-384 key, sends a CSR to the
//! Control4 licensing service, and the service checks the dealer sign-in, signs and returns the
//! certificate. The private key never leaves this machine. The exchange was recorded from a real
//! activation on 2026-12-25, see `protocol/COMPOSER-PRO-ACTIVATION.md`. This code itself
//! got a certificate from the real service on 2026-12-28, and a real controller accepted it.
//!
//! A certificate counts as one Composer Pro license of the dealer. So the identity of this machine
//! (its name and key) is written down BEFORE the first request and used again on every later one.
//! Order of the requests, as in the recording: `ActivateComposerPro`, and when the service says that
//! the maximum of licenses is reached, `ReauthorizeComposerPro` with the same fields. (The bodies were
//! not recorded; the second request is 6 bytes longer, which is what the longer name takes twice.)
//! `IsComposerProLicenseActive` is asked first: the name is the one Composer uses for this computer, so a license it has
//! already is renewed and no second one is taken.

use super::account::{Https, Transport};
use crate::error::{Error, Result};
use crate::http::Request;
use openssl::asn1::{Asn1Time, Asn1TimeRef};
use openssl::ec::{EcGroup, EcKey};
use openssl::hash::MessageDigest;
use openssl::nid::Nid;
use openssl::pkey::{PKey, Private};
use openssl::x509::{X509NameBuilder, X509Req, X509ReqBuilder, X509};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The licensing service host and SOAP endpoint.
pub const LICENSING_HOST: &str = "services.control4.com";
const LICENSING_PATH: &str = "/Security/v1_0/Licensing.asmx";
const NS: &str = "https://services.control4.com/security/v1_0";
/// Sent as the version of the asking program. What Composer writes there was not recorded.
const VERSION: &str = "3.4.2";
/// The identity of this machine in the settings folder: the request and its key.
const FILE: &str = "dealer-identity.pem";
/// A stable per-machine name, kept only when the computer has no readable name of its own (see [`stable_id`]).
const MACHINE_ID: &str = "machine-id";

/// Why there is no certificate.
#[derive(Debug)]
pub enum Refusal {
    /// Every Composer Pro license of the dealer is in use, and this machine has none of them.
    NoLicenseFree,
    /// The service said no, in its own words.
    Said(String),
    /// It could not be asked, or its answer was not understood.
    Other(Error),
}
impl From<Error> for Refusal {
    fn from(e: Error) -> Self { Refusal::Other(e) }
}

/// A client identity: made here, before it is signed.
pub struct Identity {
    /// The private key, PKCS#8 PEM. Keep it on this machine only; never log it.
    pub key_pem: String,
    /// `Composer_<email>_<computer name>`; the CSR's subject CN and the license key.
    pub common_name: String,
    /// The PKCS#10 certificate request sent to the service.
    pub csr_pem: String,
}

/// The name of this computer as Composer writes it: capitals, 15 characters at most. Seen in two real certificates.
/// When the real name cannot be read, a STABLE per-machine id kept in `folder` is used instead of a fresh random
/// one, so a re-enroll on this machine keeps the same common name and never takes a second license seat.
fn computer_name(folder: &Path) -> Result<String> {
    let said = std::env::var("COMPUTERNAME").ok()
        .or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok())
        .or_else(|| std::process::Command::new("hostname").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()));
    match said.as_deref().and_then(short_name) {
        Some(n) => Ok(n),
        None => stable_id(folder),
    }
}
fn short_name(said: &str) -> Option<String> {
    let n: String = said.trim().split('.').next()?.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(15).collect();
    (!n.is_empty()).then(|| n.to_ascii_uppercase())
}
/// For a computer whose real name cannot be read: a name made once from random bytes and kept in the settings
/// folder (its own file, so it survives even if the identity is lost), then reused on every later run. Reusing it
/// keeps the certificate's common name constant for this machine, so re-enrolling never burns a fresh license seat.
fn stable_id(folder: &Path) -> Result<String> {
    let p = folder.join(MACHINE_ID);
    if let Some(n) = std::fs::read_to_string(&p).ok().as_deref().and_then(short_name) {
        return Ok(n);
    }
    let n = random()?;
    // Not kept, it would be another name next time, and another license.
    std::fs::create_dir_all(folder)?;
    std::fs::write(&p, &n)?;
    Ok(n)
}
/// Random bytes as hex. Only used to seed [`stable_id`] the first time.
fn random() -> Result<String> {
    let mut b = [0u8; 7];
    openssl::rand::rand_bytes(&mut b).map_err(ssl)?;
    Ok(b.iter().map(|x| format!("{x:02X}")).collect())
}

/// Make a new EC P-384 key and a CSR whose CN is `Composer_<email>_<computer name>`.
pub fn new_identity(email: &str, computer: &str) -> Result<Identity> {
    let common_name = format!("Composer_{email}_{computer}");
    let group = EcGroup::from_curve_name(Nid::SECP384R1).map_err(ssl)?;
    let ec = EcKey::generate(&group).map_err(ssl)?;
    let pkey = PKey::from_ec_key(ec).map_err(ssl)?;

    let mut name = X509NameBuilder::new().map_err(ssl)?;
    // A certificate holds 64 characters there, which openssl checks.
    name.append_entry_by_text("CN", &common_name).map_err(|_| Error::Invalid("this email address is too long for a certificate".into()))?;
    let name = name.build();

    let mut req = X509ReqBuilder::new().map_err(ssl)?;
    req.set_subject_name(&name).map_err(ssl)?;
    req.set_pubkey(&pkey).map_err(ssl)?;
    req.sign(&pkey, MessageDigest::sha256()).map_err(ssl)?;
    let req = req.build();

    Ok(Identity { key_pem: pem(pkey.private_key_to_pem_pkcs8())?, common_name, csr_pem: pem(req.to_pem())? })
}
fn pem(r: std::result::Result<Vec<u8>, openssl::error::ErrorStack>) -> Result<String> {
    String::from_utf8(r.map_err(ssl)?).map_err(|e| Error::Invalid(e.to_string()))
}

/// The identity kept in `folder`, when it was made for this email.
fn kept(folder: &Path, email: &str) -> Option<Identity> {
    let text = std::fs::read_to_string(folder.join(FILE)).ok()?;
    let at = text.find("-----BEGIN PRIVATE KEY-----")?;
    let (csr, key) = text.split_at(at);
    let req = X509Req::from_pem(csr.as_bytes()).ok()?;
    let pkey = PKey::private_key_from_pem(key.as_bytes()).ok()?;
    if !req.public_key().ok()?.public_eq(&pkey) { return None }
    let common_name = req.subject_name().entries_by_nid(Nid::COMMONNAME).next()?.data().to_string().ok()?;
    let who = common_name.strip_prefix("Composer_")?.rsplit_once('_')?.0;
    who.eq_ignore_ascii_case(email).then(|| Identity { key_pem: key.to_string(), common_name: common_name.clone(), csr_pem: csr.to_string() })
}
/// Written so that only the owner can read it. One for another email is put aside, never written over: its license
/// may still be in use.
fn keep(folder: &Path, id: &Identity) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let p = folder.join(FILE);
    if p.exists() {
        let free: PathBuf = (1..).map(|n| folder.join(format!("dealer-identity-{n}.pem"))).find(|p| !p.exists()).unwrap_or_else(|| p.with_extension("old"));
        std::fs::rename(&p, free)?;
    }
    let part = p.with_extension("part");
    let _ = std::fs::remove_file(&part);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&part)?;
    std::io::Write::write_all(&mut f, format!("{}{}", id.csr_pem, id.key_pem).as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&part, &p)?;
    Ok(())
}

fn ssl(e: openssl::error::ErrorStack) -> Error {
    Error::Tls(e.to_string())
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}
fn plain(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#xD;", "").replace("&amp;", "&")
}

/// The SOAP 1.1 envelope of one operation.
fn envelope(op: &str, fields: &[(&str, &str)]) -> String {
    let inner: String = fields.iter().map(|(n, v)| format!("<{n}>{}</{n}>", escaped(v))).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<soap:Envelope xmlns:soap=\"http://schemas.xmlsoap.org/soap/envelope/\">\
<soap:Body><{op} xmlns=\"{NS}\">{inner}</{op}></soap:Body></soap:Envelope>"
    )
}

/// The text of the first `<tag>…</tag>` pair, un-escaped.
fn tag(body: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let s = body.find(&open)? + open.len();
    let e = body[s..].find(&format!("</{tag}>"))? + s;
    Some(plain(body[s..e].trim()))
}

/// A signed certificate (PEM) returned by the service, with the key that matches it.
pub struct Issued {
    /// The private key, PKCS#8 PEM. Never log it.
    pub key_pem: String,
    /// The certificate Control4 signed for that key.
    pub cert_pem: String,
    /// The name this computer has at Control4. It holds the dealer's email.
    pub common_name: String,
}

async fn ask(t: &Arc<dyn Transport>, op: &str, fields: &[(&str, &str)]) -> std::result::Result<String, Refusal> {
    let req = Request::new("POST", LICENSING_HOST, LICENSING_PATH)
        .header("Content-Type", "text/xml; charset=utf-8")
        .header("SOAPAction", format!("\"{NS}/{op}\""))
        .body(envelope(op, fields).into_bytes());
    let reply = t.send(LICENSING_HOST, req).await?;
    let text = reply.text();
    if let Some(f) = tag(&text, "faultstring") {
        if f.contains("license maximum") { return Err(Refusal::NoLicenseFree) }
        // "Code 400: ..." means nothing to a person.
        let f = f.split_once(": ").filter(|(c, _)| c.starts_with("Code ")).map_or(f.as_str(), |(_, w)| w).to_string();
        return Err(Refusal::Said(f));
    }
    tag(&text, &format!("{op}Result")).ok_or_else(|| Refusal::Other(Error::Invalid(format!("the licensing service answered with {} and no result", reply.status))))
}

/// Get the certificate of this machine. `folder` is the settings folder, where its identity is kept.
pub async fn enroll_with(t: Arc<dyn Transport>, email: &str, password: &str, folder: &Path) -> std::result::Result<Issued, Refusal> {
    let email = email.trim();
    let id = match kept(folder, email) {
        Some(id) => id,
        None => { let id = new_identity(email, &computer_name(folder)?)?; keep(folder, &id)?; id }
    };
    let fields = [("email", email), ("password", password), ("certificateRequest", id.csr_pem.as_str()), ("commonName", id.common_name.as_str()), ("version", VERSION)];
    // This computer may have its license already, and a second one would be wasted.
    let has = match ask(&t, "IsComposerProLicenseActive", &[("commonName", &id.common_name)]).await {
        Ok(a) => a.eq_ignore_ascii_case("true"),
        // It does not know the name.
        Err(Refusal::Said(_)) => false,
        Err(e) => return Err(e),
    };
    let answer = if has {
        ask(&t, "ReauthorizeComposerPro", &fields).await?
    } else {
        match ask(&t, "ActivateComposerPro", &fields).await {
            Err(Refusal::NoLicenseFree) => match ask(&t, "ReauthorizeComposerPro", &fields).await {
                // It has none to renew: what is wrong is still that none is free.
                Err(Refusal::Said(_)) => return Err(Refusal::NoLicenseFree),
                r => r?,
            },
            r => r?,
        }
    };
    let cert = X509::from_pem(answer.as_bytes()).map_err(|_| Error::Invalid("the licensing service sent no certificate".into()))?;
    let key = PKey::private_key_from_pem(id.key_pem.as_bytes()).map_err(ssl)?;
    if !cert.public_key().map_err(ssl)?.public_eq(&key) { return Err(Error::Invalid("the certificate that came back belongs to another key".into()).into()) }
    Ok(Issued { cert_pem: pem(cert.to_pem())?, key_pem: id.key_pem, common_name: id.common_name })
}

/// The same over the real internet.
pub async fn enroll(email: &str, password: &str, folder: &Path) -> std::result::Result<Issued, Refusal> {
    enroll_with(Arc::new(Https { timeout: std::time::Duration::from_secs(45) }), email, password, folder).await
}

// ---------------------------------------------------------------- the certificate on this computer's disk

/// How long a certificate still has: days then seconds from now (negative once it has ended). A
/// `Copy` value, so the longest-lasting of several can be kept without holding a borrow of its cert.
fn remaining(t: &Asn1TimeRef) -> (i32, i32) {
    match Asn1Time::days_from_now(0).ok().and_then(|now| now.diff(t).ok()) {
        Some(d) => (d.days, d.secs),
        None => (i32::MIN, 0),
    }
}
/// A certificate is still good (it ends after now).
fn after_now(t: &Asn1TimeRef) -> bool {
    remaining(t) > (0, 0)
}
/// The private key in a PEM file, if it is one.
fn key_of(p: &Path) -> Option<PKey<Private>> {
    PKey::private_key_from_pem(&std::fs::read(p).ok()?).ok()
}
/// The certificate in a PEM file, if it is one.
fn cert_of(p: &Path) -> Option<X509> {
    X509::from_pem(&std::fs::read(p).ok()?).ok()
}

/// A dealer certificate with its key kept in `folder`, good right now, the one that lasts longest.
/// `None` when none is usable. The files are written by [`store_issued`] as `dealer-cert-<mark>.pem`
/// and `dealer-key-<mark>.pem`, and the file picker keeps its own under the same names; but any `.pem`
/// here whose key matches a still-good certificate is taken, so a pair copied in by hand is found too.
/// Nothing that is expired, unreadable or without a matching key is ever returned.
pub fn stored_pair(folder: &Path) -> Option<(PathBuf, PathBuf)> {
    let pems: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pem")))
        .collect();
    let keys: Vec<(PathBuf, PKey<Private>)> = pems.iter().filter_map(|p| Some((p.clone(), key_of(p)?))).collect();
    let mut best: Option<(PathBuf, PathBuf, (i32, i32))> = None;
    for cp in &pems {
        let Some(cert) = cert_of(cp) else { continue };
        let left = remaining(cert.not_after());
        if left <= (0, 0) { continue }
        let Ok(pubkey) = cert.public_key() else { continue };
        // Prefer a separate key file; fall back to one file holding both. The identity of this computer holds the same
        // key: it comes after the file that belongs to the certificate, in whatever order the folder is listed.
        let last = |path: &Path| (path == cp.as_path(), path.file_name().is_some_and(|n| n == FILE), path.to_path_buf());
        let Some((kp, _)) = keys.iter().filter(|(_, k)| pubkey.public_eq(k)).min_by_key(|(path, _)| last(path)) else { continue };
        if best.as_ref().is_none_or(|&(.., b)| left > b) {
            best = Some((cp.clone(), kp.clone(), left));
        }
    }
    best.map(|(c, k, _)| (c, k))
}

/// True when the certificate and key at these paths are a matching pair that is still good. Used to
/// decide whether the identity in hand can still connect, or a fresh one is needed.
pub fn usable(cert_path: &Path, key_path: &Path) -> bool {
    let Some(cert) = cert_of(cert_path) else { return false };
    if !after_now(cert.not_after()) { return false }
    match (cert.public_key(), key_of(key_path)) {
        (Ok(pubkey), Some(k)) => pubkey.public_eq(&k),
        _ => false,
    }
}

/// Keep an issued certificate with its key in `folder`, under names the picker and [`stored_pair`]
/// both read. The name carries a fingerprint of the certificate, so a new one never writes over an
/// older one that may still be wanted. Both files are written so only this person can read them.
pub fn store_issued(folder: &Path, issued: &Issued) -> Result<(PathBuf, PathBuf)> {
    let cert = X509::from_pem(issued.cert_pem.as_bytes()).map_err(ssl)?;
    let mark: String = cert.digest(MessageDigest::sha256()).map_err(ssl)?.iter().take(8).map(|b| format!("{b:02x}")).collect();
    std::fs::create_dir_all(folder).map_err(io)?;
    let cp = folder.join(format!("dealer-cert-{mark}.pem"));
    let kp = folder.join(format!("dealer-key-{mark}.pem"));
    write_private(&cp, issued.cert_pem.as_bytes())?;
    write_private(&kp, issued.key_pem.as_bytes())?;
    Ok((cp, kp))
}
fn io(e: std::io::Error) -> Error { Error::Invalid(e.to_string()) }
/// Writes a file that only this person can read, through a `.part` file so a half write is never seen.
fn write_private(p: &Path, t: &[u8]) -> Result<()> {
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(io)?; }
    let part = p.with_extension("part");
    let _ = std::fs::remove_file(&part);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    std::io::Write::write_all(&mut o.open(&part).map_err(io)?, t).map_err(io)?;
    std::fs::rename(&part, p).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Reply;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Mutex;

    /// As long as real ones are: with a whole GUID behind it the name was too long for a certificate.
    const WHO: &str = "firstname.lastname@example.com";
    const PASS: &str = "p&w<d\"'";

    /// A folder of its own for one test, gone afterwards.
    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Tmp { let p = std::env::temp_dir().join(format!("c4-enroll-{}", random().unwrap())); std::fs::create_dir_all(&p).unwrap(); Tmp(p) }
        fn path(&self) -> &Path { &self.0 }
    }
    impl Drop for Tmp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    /// A made-up licensing service: signs what it is sent, counts licenses, and can lose the answer with the certificate.
    #[derive(Default)]
    struct Service { free: Mutex<usize>, active: Mutex<Vec<String>>, seen: Mutex<Vec<String>>, lose: Mutex<bool>, wrong_key: bool }
    impl Service {
        fn new(free: usize) -> Arc<Service> { Arc::new(Service { free: Mutex::new(free), ..Default::default() }) }
        fn ops(&self) -> Vec<String> { self.seen.lock().unwrap().iter().map(|s| s.split(' ').next().unwrap().to_string()).collect() }
        fn sign(&self, csr: &str) -> String {
            let req = X509Req::from_pem(csr.as_bytes()).unwrap();
            assert!(req.verify(&req.public_key().unwrap()).unwrap());
            let ca = PKey::from_ec_key(EcKey::generate(&EcGroup::from_curve_name(Nid::SECP384R1).unwrap()).unwrap()).unwrap();
            let mut c = X509::builder().unwrap();
            c.set_subject_name(req.subject_name()).unwrap();
            c.set_issuer_name(req.subject_name()).unwrap();
            if self.wrong_key { c.set_pubkey(&ca).unwrap() } else { c.set_pubkey(&req.public_key().unwrap()).unwrap() }
            c.set_not_before(&openssl::asn1::Asn1Time::days_from_now(0).unwrap()).unwrap();
            c.set_not_after(&openssl::asn1::Asn1Time::days_from_now(1000).unwrap()).unwrap();
            c.sign(&ca, MessageDigest::sha256()).unwrap();
            String::from_utf8(c.build().to_pem().unwrap()).unwrap()
        }
    }
    impl Transport for Service {
        fn send<'a>(&'a self, host: &'a str, r: Request) -> Pin<Box<dyn Future<Output = Result<Reply>> + Send + 'a>> {
            Box::pin(async move {
                assert_eq!((host, r.path.as_str(), r.method.as_str()), (LICENSING_HOST, LICENSING_PATH, "POST"));
                let body = String::from_utf8(r.body.clone().unwrap()).unwrap();
                let op = ["IsComposerProLicenseActive", "ActivateComposerPro", "ReauthorizeComposerPro"].into_iter().find(|o| body.contains(&format!("<{o} "))).unwrap();
                let cn = tag(&body, "commonName").unwrap();
                self.seen.lock().unwrap().push(format!("{op} {cn}"));
                if op != "IsComposerProLicenseActive" { assert_eq!((tag(&body, "email").unwrap().as_str(), tag(&body, "password").unwrap().as_str()), (WHO, PASS)) }
                let (mut free, mut active) = (self.free.lock().unwrap(), self.active.lock().unwrap());
                let fault = |t: &str| (400, format!("<soap:Fault><faultstring>Code 400: {t}</faultstring></soap:Fault>"));
                let (status, body) = match op {
                    "IsComposerProLicenseActive" => (200, format!("<{op}Result>{}</{op}Result>", active.contains(&cn))),
                    "ActivateComposerPro" if *free == 0 => fault("Composer Pro license maximum has been reached"),
                    "ReauthorizeComposerPro" if !active.contains(&cn) => fault("Unable to locate current license or license is not active"),
                    _ => {
                        if op == "ActivateComposerPro" { *free -= 1; active.push(cn) }
                        (200, format!("<{op}Result>{}</{op}Result>", self.sign(&tag(&body, "certificateRequest").unwrap())))
                    }
                };
                if op == "ActivateComposerPro" && std::mem::take(&mut *self.lose.lock().unwrap()) { return Err(Error::Timeout { method: "POST".into() }) }
                Ok(Reply { status, reason: String::new(), headers: vec![], body: body.into_bytes() })
            })
        }
    }

    #[tokio::test]
    async fn a_new_computer_gets_one_and_later_ones_take_no_second_license() {
        let (d, s) = (Tmp::new(), Service::new(2));
        let a = enroll_with(s.clone(), WHO, PASS, d.path()).await.ok().unwrap();
        assert!(a.common_name.starts_with(&format!("Composer_{WHO}_")) && a.cert_pem.contains("BEGIN CERTIFICATE"));
        let b = enroll_with(s.clone(), WHO, PASS, d.path()).await.ok().unwrap();
        assert_eq!((a.common_name, a.key_pem), (b.common_name, b.key_pem));
        assert_eq!(*s.free.lock().unwrap(), 1, "one license for this computer, however often it asks");
    }
    #[tokio::test]
    async fn an_answer_that_was_lost_costs_nothing() {
        let (d, s) = (Tmp::new(), Service::new(1));
        *s.lose.lock().unwrap() = true;
        assert!(matches!(enroll_with(s.clone(), WHO, PASS, d.path()).await, Err(Refusal::Other(Error::Timeout { .. }))));
        assert!(enroll_with(s.clone(), WHO, PASS, d.path()).await.is_ok());
        assert_eq!(s.ops(), ["IsComposerProLicenseActive", "ActivateComposerPro", "IsComposerProLicenseActive", "ReauthorizeComposerPro"]);
    }
    #[tokio::test]
    async fn no_free_license_is_told_and_the_next_try_works() {
        let (d, s) = (Tmp::new(), Service::new(0));
        assert!(matches!(enroll_with(s.clone(), WHO, PASS, d.path()).await, Err(Refusal::NoLicenseFree)));
        assert_eq!(s.ops()[1..], ["ActivateComposerPro", "ReauthorizeComposerPro"], "the order of the recording");
        *s.free.lock().unwrap() = 1;
        assert!(enroll_with(s.clone(), WHO, PASS, d.path()).await.is_ok());
    }
    #[tokio::test]
    async fn a_certificate_for_another_key_is_not_taken() {
        let (d, s) = (Tmp::new(), Arc::new(Service { free: Mutex::new(1), wrong_key: true, ..Default::default() }));
        assert!(matches!(enroll_with(s, WHO, PASS, d.path()).await, Err(Refusal::Other(_))));
    }
    #[tokio::test]
    async fn a_computer_that_composer_has_a_license_on_takes_no_second_one() {
        let (d, s) = (Tmp::new(), Service::new(1));
        s.active.lock().unwrap().push(format!("Composer_{WHO}_{}", computer_name(d.path()).unwrap()));
        assert!(enroll_with(s.clone(), WHO, PASS, d.path()).await.is_ok());
        assert_eq!((s.ops(), *s.free.lock().unwrap()), (vec!["IsComposerProLicenseActive".to_string(), "ReauthorizeComposerPro".into()], 1));
    }
    #[test]
    fn the_name_of_the_computer_is_written_as_windows_writes_it() {
        assert_eq!(short_name("Front-Desk.example.com\n").as_deref(), Some("FRONT-DESK"));
        assert_eq!(short_name("a-very-long-computer-name").as_deref(), Some("A-VERY-LONG-COM"));
        assert_eq!(short_name(" \n"), None);
        assert!(new_identity(WHO, "A-VERY-LONG-COM").is_ok());
    }
    #[test]
    fn the_fallback_name_is_stable_so_no_second_seat_is_taken() {
        let d = Tmp::new();
        let a = stable_id(d.path()).unwrap();
        let b = stable_id(d.path()).unwrap();
        assert_eq!(a, b, "a machine with no readable name must get the SAME name on a second run");
        assert!(d.path().join(MACHINE_ID).exists(), "the stable id is kept in the settings folder");
        assert!(!a.is_empty() && a == a.to_ascii_uppercase() && a.chars().all(|c| c.is_ascii_alphanumeric()));
    }
    #[test]
    fn the_real_computer_name_is_used_and_no_stable_id_is_made_when_there_is_one() {
        // This test host has a name of its own, so computer_name uses it and never creates a stable id.
        let d = Tmp::new();
        let n = computer_name(d.path()).unwrap();
        assert!(!n.is_empty());
        assert!(!d.path().join(MACHINE_ID).exists(), "no stable id is written when the computer has a real name");
    }
    #[test]
    fn another_dealer_gets_an_identity_of_its_own_and_the_first_is_kept() {
        let d = Tmp::new();
        let (a, b) = (new_identity("a@example.com", "A").unwrap(), new_identity("b@example.com", "B").unwrap());
        keep(d.path(), &a).unwrap();
        assert!(kept(d.path(), "A@example.com").is_some_and(|k| k.common_name == a.common_name) && kept(d.path(), "b@example.com").is_none());
        keep(d.path(), &b).unwrap();
        assert!(kept(d.path(), "b@example.com").is_some());
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 2);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(d.path().join(FILE)).unwrap().permissions()) & 0o777, 0o600);
    }

    /// A self-signed certificate and its key as PEM, good until `days` from now (negative = already ended).
    fn made(days: i64) -> (String, String) {
        let key = PKey::from_ec_key(EcKey::generate(&EcGroup::from_curve_name(Nid::SECP384R1).unwrap()).unwrap()).unwrap();
        let mut nm = X509NameBuilder::new().unwrap();
        nm.append_entry_by_text("CN", "Test Dealer").unwrap();
        let nm = nm.build();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let mut c = X509::builder().unwrap();
        c.set_subject_name(&nm).unwrap();
        c.set_issuer_name(&nm).unwrap();
        c.set_pubkey(&key).unwrap();
        c.set_not_before(&Asn1Time::from_unix(now - 86400).unwrap()).unwrap();
        c.set_not_after(&Asn1Time::from_unix(now + days * 86400).unwrap()).unwrap();
        c.sign(&key, MessageDigest::sha256()).unwrap();
        (String::from_utf8(c.build().to_pem().unwrap()).unwrap(), String::from_utf8(key.private_key_to_pem_pkcs8().unwrap()).unwrap())
    }
    fn write(d: &Path, name: &str, body: &str) -> PathBuf { let p = d.join(name); std::fs::write(&p, body).unwrap(); p }

    #[test]
    fn a_kept_pair_is_found_the_longest_lasting_wins_and_expired_is_ignored() {
        let t = Tmp::new();
        let (oc, ok) = made(-10);
        write(t.path(), "dealer-cert-old.pem", &oc);
        let okp = write(t.path(), "dealer-key-old.pem", &ok);
        assert!(!usable(write(t.path(), "x.pem", &oc).as_path(), okp.as_path()), "an ended certificate is not usable");
        let (c1, k1) = made(100);
        write(t.path(), "dealer-cert-a.pem", &c1);
        write(t.path(), "dealer-key-a.pem", &k1);
        let (c2, k2) = made(800);
        let cp2 = write(t.path(), "dealer-cert-b.pem", &c2);
        let kp2 = write(t.path(), "dealer-key-b.pem", &k2);
        let (gc, gk) = stored_pair(t.path()).expect("a good pair is found");
        assert_eq!(std::fs::read_to_string(&gc).unwrap(), c2, "the one that lasts longest wins");
        assert!(usable(&gc, &gk) && (gc, gk) == (cp2, kp2));
    }

    #[test]
    fn an_issued_certificate_is_stored_private_and_then_found() {
        let t = Tmp::new();
        let (c, k) = made(1000);
        let issued = Issued { cert_pem: c, key_pem: k, common_name: "Composer_a@b.c_PC".into() };
        let (cp, kp) = store_issued(t.path(), &issued).unwrap();
        assert!(cp.exists() && kp.exists() && usable(&cp, &kp));
        assert_eq!(stored_pair(t.path()), Some((cp, kp.clone())));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&kp).unwrap().permissions()) & 0o777, 0o600);
    }

    #[test]
    fn a_cert_with_no_matching_key_is_not_a_pair() {
        let t = Tmp::new();
        let (c, _) = made(100);
        let (_, other_key) = made(100);
        write(t.path(), "dealer-cert-x.pem", &c);
        write(t.path(), "dealer-key-x.pem", &other_key);
        assert_eq!(stored_pair(t.path()), None, "a certificate whose key is not here is not taken");
    }
}
