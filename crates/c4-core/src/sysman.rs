//! The sysman line interface: plain text commands over the same TLS identity.

use crate::director::{ConnectOptions, Identity};
use crate::error::{Error, Result};
use openssl::ssl::{SslConnector, SslFiletype, SslMethod, SslVerifyMode};
use std::pin::Pin;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Where the System Manager of a controller listens (TLS, with the same certificate as the Director).
pub const SYSMAN_PORT: u16 = 5810;

/// Run one sysman line command (`status`, `version`, `locales`, `date`, `time`, `timezone`)
/// and return the raw reply bytes. Port of the Python `sysman_query`: send the command and a
/// newline, read until the reply ends with `OK` (or contains `QUIT`, or the peer closes, or
/// the timeout passes), then send `QUIT`. Nothing at all is an error, never an empty reply; a
/// reply without its end comes as far as it came.
///
/// The System Manager listens on [`SYSMAN_PORT`]. 5021, the port the Python takes, is the
/// Director's: it takes the line in and says nothing until the time is up.
pub async fn sysman_query(
    host: &str,
    port: u16,
    identity: &Identity,
    command: &str,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let opts = ConnectOptions::default();
    let mut b = SslConnector::builder(SslMethod::tls_client())?;
    b.set_verify(SslVerifyMode::NONE);
    b.set_certificate_chain_file(&identity.cert_path)
        .map_err(|e| Error::Tls(format!("cannot load client certificate: {e}")))?;
    b.set_private_key_file(&identity.key_path, SslFiletype::PEM)
        .map_err(|e| Error::Tls(format!("cannot load client key: {e}")))?;
    let connector = b.build();
    let tcp = tokio::time::timeout(timeout.min(opts.connect_timeout), TcpStream::connect((host, port)))
        .await
        .map_err(|_| Error::Timeout {
            method: "connect".to_string(),
        })??;
    let mut cfg = connector.configure()?;
    cfg.set_verify_hostname(false);
    let mut stream = tokio_openssl::SslStream::new(cfg.into_ssl(host)?, tcp)?;
    tokio::time::timeout(timeout, Pin::new(&mut stream).connect())
        .await
        .map_err(|_| Error::Timeout {
            method: "TLS handshake".to_string(),
        })?
        .map_err(|e| Error::Tls(format!("handshake failed: {e}")))?;

    let mut line = command.as_bytes().to_vec();
    line.push(b'\n');
    stream.write_all(&line).await?;
    stream.flush().await?;

    let mut data = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        match tokio::time::timeout(timeout, stream.read(&mut chunk)).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
            Ok(Ok(n)) => {
                data.extend_from_slice(&chunk[..n]);
                if reply_finished(&data) {
                    break;
                }
            }
        }
    }
    let _ = stream.write_all(b"QUIT\n").await;
    let _ = stream.flush().await;
    if data.iter().all(u8::is_ascii_whitespace) {
        return Err(Error::Timeout { method: format!("the System Manager line \"{command}\" on port {port}") });
    }
    Ok(data)
}

fn reply_finished(data: &[u8]) -> bool {
    let end = data
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())
        .map(|i| i + 1)
        .unwrap_or(0);
    data[..end].ends_with(b"OK") || data.windows(4).any(|w| w == b"QUIT")
}

#[cfg(test)]
mod tests {
    use super::reply_finished;

    #[test]
    fn detects_end_of_reply() {
        assert!(reply_finished(b"12/22/2030\nOK\n"));
        assert!(reply_finished(b"something QUIT"));
        assert!(!reply_finished(b"partial line"));
        assert!(!reply_finished(b""));
    }
}
