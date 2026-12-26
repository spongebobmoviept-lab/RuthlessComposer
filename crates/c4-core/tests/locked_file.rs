//! The certificate and its key out of one locked file, made up here.
use openssl::{asn1::Asn1Time, hash::MessageDigest, pkcs12::Pkcs12, pkey::PKey, rsa::Rsa, x509::{X509Name, X509}};

#[test]
fn a_locked_file_opens_with_its_password_only() {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut name = X509Name::builder().unwrap();
    name.append_entry_by_text("CN", "Made Up Dealer").unwrap();
    let name = name.build();
    let mut c = X509::builder().unwrap();
    c.set_subject_name(&name).unwrap();
    c.set_issuer_name(&name).unwrap();
    c.set_pubkey(&key).unwrap();
    c.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
    c.set_not_after(&Asn1Time::days_from_now(2).unwrap()).unwrap();
    c.sign(&key, MessageDigest::sha256()).unwrap();
    let cert = c.build();
    let file = Pkcs12::builder().name("x").pkey(&key).cert(&cert).build2("made up").unwrap().to_der().unwrap();
    let (c, k) = c4_core::open_locked(&file, "made up").unwrap();
    assert!(X509::from_pem(&c).unwrap().public_key().unwrap().public_eq(&PKey::private_key_from_pem(&k).unwrap()));
    let why = |f: &[u8], p: &str| c4_core::open_locked(f, p).unwrap_err().to_string();
    assert!(why(&file, "wrong").contains("password"));
    assert!(why(b"not a file", "x").contains("not a certificate file"));
}
