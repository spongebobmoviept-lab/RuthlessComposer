//! What is in a certificate file: which of the two files it is, whose it is, and how long it is good. Read before anything
//! goes to a controller, so that a mix-up is told by what it is. A key is only compared; it is never shown, kept or logged.
use openssl::{asn1::Asn1Time, hash::MessageDigest, nid::Nid, pkcs12::Pkcs12, pkey::PKey, provider::Provider, x509::{X509, X509NameRef}};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// This long before the end the program begins to say so.
const SOON: i64 = 45;
const DAY: i64 = 86_400;

/// What a dealer wants to know about a certificate. No secret is in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Facts { /** Made out to. */ pub name: String, /** Who issued it. */ pub by: String, /** Seconds since 1970. */ pub from: i64, pub until: i64, /** Tells this one from every other. */ pub print: String }
impl Facts {
    fn read(c: &X509) -> Option<Facts> {
        let zero = Asn1Time::from_unix(0).ok()?;
        let at = |t: &openssl::asn1::Asn1TimeRef| zero.diff(t).ok().map(|d| d.days as i64 * DAY + d.secs as i64);
        Some(Facts { name: name(c.subject_name()), by: name(c.issuer_name()), from: at(c.not_before())?, until: at(c.not_after())?, print: hex(&c.digest(MessageDigest::sha256()).ok()?) })
    }
    pub fn ended(&self) -> bool { self.until <= crate::desk::now() }
    /// It ends in the next weeks.
    pub fn soon(&self) -> bool { !self.ended() && self.until - crate::desk::now() < SOON * DAY }
    fn early(&self) -> bool { self.from > crate::desk::now() }
    pub fn good(&self) -> bool { !self.ended() && !self.early() }
    /// "Good until Dec 1, 2029 (2 years and 11 months from now)", or why not.
    pub fn says(&self) -> String {
        let left = (self.until - crate::desk::now()) / DAY;
        if self.ended() { format!("This certificate ended on {}. A newer one is needed. If that day is still to come, set the clock of this computer.", day(self.until)) }
        else if self.early() { format!("This certificate only begins on {}. If that day is over, set the clock of this computer.", day(self.from)) }
        else if self.soon() { format!("This certificate ends {}, on {}. Get a new one now.", match kit::when::secs(self.until).days().unwrap_or(left) { 0 => "today".to_string(), 1 => "tomorrow".into(), n => format!("in {n} days") }, day(self.until)) }
        else { format!("Good until {} ({} from now)", day(self.until), span(left)) }
    }
}
/// What is in a certificate that has not been written yet.
pub fn facts(pem: &str) -> Option<Facts> { X509::from_pem(pem.as_bytes()).ok().and_then(|c| Facts::read(&c)) }
fn hex(b: &[u8]) -> String { b.iter().take(6).map(|b| format!("{b:02x}")).collect() }
fn name(n: &X509NameRef) -> String { [Nid::COMMONNAME, Nid::ORGANIZATIONNAME].into_iter().find_map(|k| n.entries_by_nid(k).next().and_then(|e| e.data().to_string().ok())).unwrap_or_default() }
pub fn day(at: i64) -> String { kit::when::secs(at).date() }
fn span(days: i64) -> String {
    let some = |n: i64, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    let months = days * 12 / 365;
    if days < 90 { some(days, "day") } else if months < 12 { some(months, "month") } else if months % 12 == 0 { some(months / 12, "year") } else { format!("{} and {}", some(months / 12, "year"), some(months % 12, "month")) }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind { /** A certificate, a key, or both, as text. */ Text, /** The same as bare bytes: it has to be written as text first. */ Bytes, /** A key with a password of its own. */ LockedKey, /** A .p12 or .pfx. */ Locked, Zip, Other, Gone }
/// One file, looked at.
#[derive(Clone, Debug)]
pub struct Seen { pub path: PathBuf, pub kind: Kind, pub cert: Option<Facts>, /** The public half, to see what belongs together. */ cert_half: Vec<u8>, key_half: Vec<u8> }
impl Seen {
    pub fn is_key(&self) -> bool { !self.key_half.is_empty() || self.kind == Kind::LockedKey }
    pub fn opens(&self, cert: &Seen) -> bool { !self.key_half.is_empty() && self.key_half == cert.cert_half }
    pub fn called(&self) -> String { called(&self.path) }
}
/// The name of the file, without its folder.
pub fn called(p: &Path) -> String { p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()) }
fn holds(t: &[u8], w: &str) -> bool { t.windows(w.len()).any(|x| x == w.as_bytes()) }

pub fn look(p: &Path) -> Seen {
    let mut s = Seen { path: p.into(), kind: Kind::Other, cert: None, cert_half: vec![], key_half: vec![] };
    if !p.is_file() { s.kind = if p.exists() { Kind::Other } else { Kind::Gone }; return s }
    // No certificate is that large; of the rest only the beginning is looked at.
    let mut t = vec![];
    if std::fs::File::open(p).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, 1 << 20), &mut t)).is_err() { return s }
    if t.starts_with(b"PK\x03\x04") { s.kind = Kind::Zip; return s }
    if t.len() >= 1 << 20 { return s }
    let (cert, key) = if holds(&t, "-----BEGIN ") {
        // Locked: OpenSSL would ask for the password where this program was started from, and wait.
        let locked = holds(&t, "BEGIN ENCRYPTED PRIVATE KEY") || holds(&t, "Proc-Type: 4,ENCRYPTED");
        let key = if locked || !holds(&t, "PRIVATE KEY-----") { None } else { PKey::private_key_from_pem_callback(&t, |_| Ok(0)).ok() };
        let cert = X509::stack_from_pem(&t).ok().and_then(own_first).and_then(|v| v.into_iter().next());
        if locked { s.kind = Kind::LockedKey } else if key.is_some() || cert.is_some() { s.kind = Kind::Text }
        (cert, key)
    } else {
        let (cert, key) = (X509::from_der(&t).ok(), PKey::private_key_from_der(&t).ok());
        if cert.is_some() || key.is_some() { s.kind = Kind::Bytes } else if Pkcs12::from_der(&t).is_ok() { s.kind = Kind::Locked }
        (cert, key)
    };
    if let Some(c) = &cert { s.cert = Facts::read(c); s.cert_half = c.public_key().and_then(|k| k.public_key_to_der()).unwrap_or_default() }
    s.key_half = key.and_then(|k| k.public_key_to_der().ok()).unwrap_or_default();
    // Nothing is left on the list of errors of this thread for somebody else to find.
    let _ = openssl::error::ErrorStack::get();
    s
}

/// The dealer's own certificate in front, what follows is who issued it: a connection takes the first one.
fn own_first(mut v: Vec<X509>) -> Option<Vec<X509>> {
    let issues = |c: &X509, all: &[X509]| all.iter().any(|o| { let same = |a: &X509NameRef, b: &X509NameRef| a.to_der().ok() == b.to_der().ok(); same(o.issuer_name(), c.subject_name()) && !same(o.subject_name(), c.subject_name()) });
    let i = (0..v.len()).find(|&i| !issues(&v[i], &v)).or((!v.is_empty()).then_some(0))?;
    v[..=i].rotate_right(1);
    Some(v)
}
/// The two files of a pair as they are kept: the certificates alone, in the right order, and the key as it is. And the mark.
pub fn copy(cert: &str, key: &str) -> Option<(Vec<u8>, Vec<u8>, String)> {
    let f = check(cert, key).ok()?;
    let all = X509::stack_from_pem(&std::fs::read(cert.trim()).ok()?).ok().and_then(own_first)?;
    let mut text = vec![];
    for c in all { text.extend(c.to_pem().ok()?) }
    let k = PKey::private_key_from_pem_callback(&std::fs::read(key.trim()).ok()?, |_| Ok(0)).ok()?.private_key_to_pem_pkcs8().ok()?;
    Some((text, k, f.print))
}

/// Why two files cannot be used, as a sentence that says what to do.
#[derive(Clone, Debug, PartialEq)]
pub struct Bad { pub text: String, /** Each is good, only in the place of the other. */ pub swapped: bool }
/// Look at the two files the way a connection will use them.
pub fn check(cert: &str, key: &str) -> Result<Facts, Bad> {
    let bad = |text: String| Err(Bad { text, swapped: false });
    let (cert, key) = (cert.trim(), key.trim());
    match (cert.is_empty(), key.is_empty()) {
        (true, true) => return bad("Choose the certificate and its key first.".into()),
        (true, false) => return bad("The certificate file is still missing. Choose it, too.".into()),
        (false, true) => return bad("The key file is still missing. Choose the key that was made with this certificate.".into()),
        _ => {}
    }
    let (c, k) = (look(Path::new(cert)), look(Path::new(key)));
    for (s, what) in [(&c, "certificate"), (&k, "key")] {
        let n = s.called();
        match s.kind {
            Kind::Gone => { let at = s.path.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| format!(" in {}", p.display())).unwrap_or_default(); return bad(format!("The {what} file \"{n}\" is not there any more{at}. Put it back, or choose the certificate again.")) }
            Kind::Zip | Kind::Locked => return bad(advice(s)),
            Kind::LockedKey if what == "key" || s.cert.is_none() => return bad(advice(s)),
            Kind::Bytes => return bad(format!("\"{n}\" is saved in a form a connection cannot use as it is. Take it with \"Choose...\": then it is made into the right one.")),
            _ => {}
        }
    }
    if c.cert.is_none() && c.is_key() && k.cert.is_some() && !k.is_key() { return Err(Bad { text: "The two files stand in each other's place: the certificate is in the box of the key.".into(), swapped: true }) }
    let Some(f) = c.cert.clone() else { return bad(format!("\"{}\" {}. Choose the certificate file.", c.called(), if c.is_key() { "is a key, not a certificate" } else { "has no certificate in it" })) };
    if !k.is_key() { return bad(format!("\"{}\" {}. Choose the key file that was made with this certificate.", k.called(), if k.cert.is_some() { "is a certificate, not a key" } else { "has no key in it" })) }
    if !k.opens(&c) { return bad(format!("\"{}\" and \"{}\" do not belong together. Choose the key that was made with this certificate.", c.called(), k.called())) }
    Ok(f)
}
/// What to do with a file that is neither of the two as it is.
pub fn advice(s: &Seen) -> String {
    let n = s.called();
    match s.kind {
        Kind::Zip => format!("\"{n}\" is a packed file. Unpack it first, then choose the certificate and its key out of it."),
        Kind::Locked => format!("\"{n}\" is locked with a password. Take it with \"Choose...\": it asks for the password and makes the certificate and its key out of it."),
        Kind::LockedKey => format!("The key in \"{n}\" is locked with a password. Take it with \"Choose...\", together with its certificate: it asks for the password."),
        Kind::Gone => format!("There is no file \"{n}\". Look whether it was moved."),
        _ => format!("\"{n}\" has no certificate and no key in it. They end in .pem, .crt, .cer or .key; one file with both ends in .p12 or .pfx."),
    }
}
thread_local! { static KNOWN: RefCell<HashMap<(String, String), (Instant, Rc<Result<Facts, Bad>>)>> = RefCell::default(); }
/// The same for a screen that asks in every frame: the files are read again every two seconds.
pub fn checked(cert: &str, key: &str) -> Rc<Result<Facts, Bad>> {
    let k = (cert.trim().to_string(), key.trim().to_string());
    KNOWN.with_borrow_mut(|m| {
        if let Some((at, r)) = m.get(&k) && at.elapsed() < Duration::from_secs(2) { return r.clone() }
        if m.len() > 40 { m.clear() }
        let r = Rc::new(check(&k.0, &k.1));
        m.insert(k, (Instant::now(), r.clone()));
        r
    })
}
/// The files were just written or chosen: look again.
pub fn forget() { KNOWN.with_borrow_mut(|m| m.clear()) }

/// The certificate and its key out of a locked file, as text, and what is in it.
pub struct Opened { pub cert: Vec<u8>, pub key: Vec<u8>, pub facts: Facts }
const WRONG: &str = "The password does not open this file. Look at capital letters, and type it again.";
/// Open a .p12 or .pfx. Also one that was locked the way older Windows computers do it.
pub fn open_locked(file: &[u8], password: &str) -> Result<Opened, String> {
    let p12 = Pkcs12::from_der(file).map_err(|_| "This is not a certificate file ending in .p12 or .pfx. Choose another file.".to_string())?;
    let all = match p12.parse2(password) {
        Ok(a) => a,
        Err(e) if wrong(&e) => return Err(WRONG.into()),
        // Current computers leave out the old ways until they are asked for them.
        Err(_) => {
            let old = older();
            p12.parse2(password).map_err(|e| if wrong(&e) || old { WRONG } else { "This file is locked in an old way that this computer cannot open. The password may be right. Have it saved again as a new .p12 (locked with AES), or open it on another computer." }.to_string())?
        }
    };
    let (Some(cert), Some(key)) = (all.cert, all.pkey) else { return Err("This file does not hold both a certificate and its key. Have it saved again together with the private key.".into()) };
    let odd = |_| "The certificate in this file could not be read. Have it saved again.".to_string();
    let facts = Facts::read(&cert).ok_or_else(|| odd(()))?;
    let mut pem = cert.to_pem().map_err(|_| odd(()))?;
    for c in all.ca.iter().flatten() { pem.extend(c.to_pem().map_err(|_| odd(()))?) }
    Ok(Opened { cert: pem, key: key.private_key_to_pem_pkcs8().map_err(|_| odd(()))?, facts })
}
fn wrong(e: &openssl::error::ErrorStack) -> bool { e.errors().iter().any(|e| e.reason().is_some_and(|r| r.contains("mac verify"))) }
/// The old ways to lock a file. Stays for as long as the program runs; false: this computer does not have them.
fn older() -> bool {
    static OLD: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OLD.get_or_init(|| { let p = Provider::try_load(None, "legacy", true); let _ = openssl::error::ErrorStack::get(); p.map(std::mem::forget).is_ok() })
}
/// A key with a password of its own, as text without one, and the mark of its public half.
pub fn open_key(file: &[u8], password: &str) -> Result<(Vec<u8>, String), String> {
    let open = || PKey::private_key_from_pem_passphrase(file, password.as_bytes());
    let k = open().or_else(|_| { older(); open() }).map_err(|_| { let _ = openssl::error::ErrorStack::get(); WRONG.to_string() })?;
    key_text(&k)
}
fn key_text(k: &PKey<openssl::pkey::Private>) -> Result<(Vec<u8>, String), String> {
    let odd = |_| "The key in this file could not be read. Have it saved again.".to_string();
    let half = k.public_key_to_der().map_err(odd)?;
    Ok((k.private_key_to_pem_pkcs8().map_err(odd)?, hex(&openssl::hash::hash(MessageDigest::sha256(), &half).map_err(odd)?)))
}
/// A certificate or key of bare bytes, written as text: (is it the certificate, the text, its mark).
pub fn as_text(p: &Path) -> Result<(bool, Vec<u8>, String), String> {
    let t = std::fs::read(p).map_err(|e| format!("\"{}\" could not be read: {e}.", called(p)))?;
    if let Ok(c) = X509::from_der(&t) && let (Ok(text), Some(f)) = (c.to_pem(), Facts::read(&c)) { return Ok((true, text, f.print)) }
    let k = PKey::private_key_from_der(&t).map_err(|_| format!("\"{}\" could not be read.", called(p)))?;
    key_text(&k).map(|(t, m)| (false, t, m))
}

#[cfg(test)]
pub(crate) mod made {
    //! Certificates made up for the tests, with no name or number of anybody.
    use super::*;
    use openssl::{bn::BigNum, ec::{EcGroup, EcKey}, x509::X509NameBuilder};
    pub struct Made { pub cert: X509, pub key: PKey<openssl::pkey::Private> }
    pub fn cert(name: &str, from: i64, until: i64) -> Made {
        let key = PKey::from_ec_key(EcKey::generate(&EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap()).unwrap()).unwrap();
        let mut n = X509NameBuilder::new().unwrap();
        n.append_entry_by_nid(Nid::COMMONNAME, name).unwrap();
        let n = n.build();
        let now = crate::desk::now();
        let mut b = X509::builder().unwrap();
        b.set_version(2).unwrap();
        b.set_serial_number(&BigNum::from_u32(7).unwrap().to_asn1_integer().unwrap()).unwrap();
        b.set_subject_name(&n).unwrap();
        b.set_issuer_name(&n).unwrap();
        b.set_pubkey(&key).unwrap();
        b.set_not_before(&Asn1Time::from_unix(now + from * DAY).unwrap()).unwrap();
        b.set_not_after(&Asn1Time::from_unix(now + until * DAY + 60).unwrap()).unwrap();
        b.sign(&key, MessageDigest::sha256()).unwrap();
        Made { cert: b.build(), key }
    }
    impl Made {
        pub fn cert_pem(&self) -> Vec<u8> { self.cert.to_pem().unwrap() }
        pub fn key_pem(&self) -> Vec<u8> { self.key.private_key_to_pem_pkcs8().unwrap() }
        /// `old`: the way older Windows computers lock it.
        pub fn p12(&self, password: &str, old: bool) -> Vec<u8> {
            let mut b = Pkcs12::builder();
            b.name("made up").pkey(&self.key).cert(&self.cert);
            if old { assert!(older(), "this computer has the old ways"); b.key_algorithm(Nid::PBE_WITHSHA1AND3_KEY_TRIPLEDES_CBC).cert_algorithm(Nid::PBE_WITHSHA1AND40BITRC2_CBC).mac_md(MessageDigest::sha1()); }
            b.build2(password).unwrap().to_der().unwrap()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_mix_up_is_told_by_what_it_is() {
        let d = tempfile::tempdir().unwrap();
        let put = |n: &str, t: &[u8]| { let p = d.path().join(n); std::fs::write(&p, t).unwrap(); p.display().to_string() };
        let (a, b) = (made::cert("Made Up Dealer", -10, 800), made::cert("Another Dealer", -10, 800));
        let (cert, key, other) = (put("cert.pem", &a.cert_pem()), put("key.pem", &a.key_pem()), put("other.pem", &b.key_pem()));
        let f = check(&cert, &key).unwrap();
        assert_eq!(f.name, "Made Up Dealer");
        assert!(f.good() && !f.soon() && f.says().starts_with("Good until ") && f.says().contains("2 years and 2 months"), "{}", f.says());
        let both = put("both.pem", &[a.key_pem(), a.cert_pem()].concat());
        assert_eq!(check(&both, &both).unwrap(), f, "one file for both boxes");
        let text = |c: &str, k: &str| check(c, k).unwrap_err().text;
        assert!(check(&key, &cert).unwrap_err().swapped);
        for (c, k, w) in [(&cert, &other, "do not belong together"), (&cert, &cert, "is a certificate, not a key"), (&key, &key, "is a key, not a certificate"), (&cert, &String::new(), "key file is still missing"),
            (&put("a.zip", b"PK\x03\x04rest"), &key, "Unpack it first"), (&put("notes.pem", b"hello"), &key, "has no certificate in it"), (&put("a.p12", &a.p12("made up", false)), &key, "locked with a password"),
            (&cert, &put("shut.pem", &a.key.private_key_to_pem_pkcs8_passphrase(openssl::symm::Cipher::aes_256_cbc(), b"made up").unwrap()), "locked with a password"), (&put("bare.cer", &a.cert.to_der().unwrap()), &key, "Choose...")] { assert!(text(c, k).contains(w), "{w}: {}", text(c, k)) }
        std::fs::remove_file(&key).unwrap();
        assert!(text(&cert, &key).contains("The key file \"key.pem\" is not there any more"), "{}", text(&cert, &key));
    }
    #[test]
    fn the_end_is_told_before_it_comes() {
        let says = |from, until| Facts::read(&made::cert("x", from, until).cert).unwrap();
        let (old, soon, last, early) = (says(-400, -20), says(-400, 20), says(-400, 1), says(5, 400));
        assert!(old.ended() && !old.good() && old.says().contains("ended on"));
        assert!(soon.soon() && soon.good() && soon.says().contains("in 20 days"), "{}", soon.says());
        let two = Facts { until: crate::desk::now() + 46 * 3600, ..last.clone() };
        assert!(!two.says().contains("today") && two.says().contains("tomorrow") == (kit::when::secs(two.until).days() == Some(1)), "by the calendar: {}", two.says());
        assert!(last.says().contains("tomorrow") && !early.good() && early.says().contains("only begins on"));
        assert_eq!((span(30), span(100), span(365), span(400), span(1096)), ("30 days".into(), "3 months".into(), "1 year".into(), "1 year and 1 month".into(), "3 years".to_string()));
    }
    #[test]
    fn a_locked_file_opens_with_its_password_new_or_old() {
        let a = made::cert("Made Up Dealer", -10, 800);
        for old in [false, true] {
            let f = a.p12("made up", old);
            let o = open_locked(&f, "made up").unwrap();
            assert_eq!((o.facts.name.as_str(), o.cert, o.key), ("Made Up Dealer", a.cert_pem(), a.key_pem()));
            assert_eq!(open_locked(&f, "Made up").err().unwrap(), WRONG);
        }
        assert!(open_locked(b"hello", "x").err().unwrap().contains("not a certificate file"));
        let shut = a.key.private_key_to_pem_pkcs8_passphrase(openssl::symm::Cipher::aes_256_cbc(), b"made up").unwrap();
        assert_eq!((open_key(&shut, "made up").unwrap().0, open_key(&shut, "no").is_err()), (a.key_pem(), true));
    }
}
