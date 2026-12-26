//! Whom to trust on the internet: the one way every part of this program opens a secure connection to a website.
//!
//! OpenSSL finds the certificate authorities by itself only on Linux. The one that is built in on a Mac and on Windows
//! knows none, and then every website looks false ("certificate verify failed"). So each connection starts here, with
//! the authorities of this computer and, for what is missing there, the public list of Mozilla that is built in.
//! Windows fetches some authorities only when its own programs first need them, so its list alone is not enough.
//!
//! `tests/one_way_out.rs` fails when another file makes a connector of its own.
//! Devices in a house sign their own certificates and are not checked here: they have their own places.

use openssl::error::ErrorStack;
use openssl::ssl::{SslConnector, SslConnectorBuilder, SslMethod};
use openssl::x509::{X509VerifyResult, X509};
use std::sync::OnceLock;
use tokio::net::TcpStream;
use tokio_openssl::SslStream;

/// OpenSSL takes its random numbers from here on Windows and does not say so to the linker.
#[cfg(windows)]
#[link(name = "bcrypt")]
extern "system" {}

/// Every authority we know, once: reading the list of the computer takes a moment.
fn authorities() -> &'static [X509] {
    static ALL: OnceLock<Vec<X509>> = OnceLock::new();
    ALL.get_or_init(|| {
        #[allow(unused_mut)]
        let mut der: Vec<Vec<u8>> = webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().map(|c| c.to_vec()).collect();
        #[cfg(not(target_os = "linux"))]
        der.extend(rustls_native_certs::load_native_certs().certs.iter().map(|c| c.to_vec()));
        der.sort();
        der.dedup();
        der.iter().filter_map(|c| X509::from_der(c).ok()).collect()
    })
}

/// How many authorities are known besides the ones OpenSSL finds itself.
pub fn known() -> usize {
    authorities().len()
}

/// Adds every authority to a connector that has settings of its own.
pub fn teach(b: &mut SslConnectorBuilder) {
    for c in authorities() {
        // One that is there already is no trouble.
        let _ = b.cert_store_mut().add_cert(c.clone());
    }
}

/// The connector for websites: checks the certificate and, with `into_ssl(host)`, the name.
pub fn connector() -> Result<SslConnector, ErrorStack> {
    static C: OnceLock<SslConnector> = OnceLock::new();
    if let Some(c) = C.get() {
        return Ok(c.clone());
    }
    let mut b = SslConnector::builder(SslMethod::tls_client())?;
    teach(&mut b);
    Ok(C.get_or_init(|| b.build()).clone())
}

/// Makes an open connection to a website a secure one. The error says in plain words what is in the way: a firewall that
/// lets the connection open and stops it here is the usual reason why "it can be reached" and still does not work.
///
/// ```no_run
/// # async fn demo(tcp: tokio::net::TcpStream) -> Result<(), String> {
/// let s = c4_core::trust::secure("update.control4.com", tcp).await?;
/// # Ok(()) }
/// ```
pub async fn secure(host: &str, tcp: TcpStream) -> Result<SslStream<TcpStream>, String> {
    let odd = |e: ErrorStack| format!("No secure connection can be made on this computer: {e}");
    let ssl = connector().and_then(|c| c.configure()).and_then(|c| c.into_ssl(host)).map_err(odd)?;
    let mut s = SslStream::new(ssl, tcp).map_err(odd)?;
    match std::pin::Pin::new(&mut s).connect().await {
        Ok(()) => Ok(s),
        Err(_) if s.ssl().verify_result() != X509VerifyResult::OK => Err(format!(
            "It answers, but not with a certificate this computer trusts ({}). A firewall or a virus scanner that looks into secure connections does that, or a clock that is wrong.",
            s.ssl().verify_result().error_string()
        )),
        Err(_) => Err("It answers, but the secure connection was cut off. A firewall does that.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorities_are_known_on_every_system() {
        assert!(known() > 80, "only {} authorities", known());
        connector().unwrap();
    }
}
