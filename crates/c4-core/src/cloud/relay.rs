//! The relay tunnel: a control channel on which services are requested, and one new
//! connection per use of a service. A port of `_open`, `Tunnel` and `_pipe` of
//! `engine/c4remote.py`.

use super::account::{uuid4, Cloud, InviteAnswer};
use super::json::J;
use super::{ca_path, service_port, CloudError, CloudResult, DEVICE, SERVICES};
use crate::director::{ConnectOptions, Director, Identity};
use crate::error::{Error, Result};
use crate::net::{BoxStream, Dialer};
use crate::rest::ControllerRest;
use crate::session::Connector;
use openssl::nid::Nid;
use openssl::ssl::{Ssl, SslContext, SslContextBuilder, SslMethod, SslVerifyMode};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_openssl::SslStream;

/// How the relay is reached and checked.
#[derive(Debug, Clone)]
pub struct RelayConfig {
    /// Control4's own CA certificate (PEM). The far end of every relay connection is the
    /// controller itself; its certificate is signed by this CA, not by a public one.
    pub ca_path: PathBuf,
    /// Limit for the TCP connect and for the TLS handshake (each), and for one service
    /// request on the control channel. Default 20 s.
    pub timeout: Duration,
    /// OpenSSL security level for the relay TLS. `None` (default) uses the system's.
    pub security_level: Option<u32>,
}

impl RelayConfig {
    /// The CA file from the configuration folder ([`super::ca_path`]) and the defaults.
    pub fn from_config() -> RelayConfig {
        RelayConfig::with_ca(ca_path())
    }

    /// The defaults with another CA file.
    pub fn with_ca(ca_path: impl Into<PathBuf>) -> RelayConfig {
        RelayConfig {
            ca_path: ca_path.into(),
            timeout: Duration::from_secs(20),
            security_level: None,
        }
    }

    fn context(&self) -> CloudResult<SslContext> {
        // Only Control4's CA is trusted here: no system authorities are loaded.
        let mut b = SslContextBuilder::new(SslMethod::tls_client()).map_err(Error::from)?;
        if let Some(level) = self.security_level {
            b.set_security_level(level);
        }
        b.set_ca_file(&self.ca_path).map_err(|_| {
            CloudError::Config("Control4's CA certificate is missing or unreadable (control4-ca.pem in the configuration folder)".to_string())
        })?;
        b.set_verify(SslVerifyMode::PEER);
        Ok(b.build())
    }
}

/// The raw bytes of a link key given as hex digits (20 bytes for the keys the relay
/// issues).
pub fn key_bytes(key_hex: &str) -> CloudResult<Vec<u8>> {
    let h = key_hex.trim();
    let bad = || CloudError::BadReply("the relay sent a key that is not hex".to_string());
    if h.is_empty() || h.len() % 2 != 0 || h.len() > 510 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    (0..h.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&h[i..i + 2], 16).map_err(|_| bad()))
        .collect()
}

/// What is sent first on every relay connection: one byte with the key length (0x14 for
/// a 20-byte key), then the key bytes.
pub fn preamble(key_hex: &str) -> CloudResult<Vec<u8>> {
    let k = key_bytes(key_hex)?;
    let mut out = Vec::with_capacity(k.len() + 1);
    out.push(k.len() as u8);
    out.extend_from_slice(&k);
    Ok(out)
}

/// One `ServiceRequest` as it goes on the control channel (without the trailing NUL).
pub fn service_request(request_id: u64, service_name: &str, port: u16) -> String {
    J::O(vec![(
        "ServiceRequest",
        J::O(vec![
            ("requestId", J::N(request_id as i64)),
            ("deviceUUID", J::s(DEVICE)),
            ("remoteServiceName", J::s(service_name)),
            ("remoteServiceIP", J::s("127.0.0.1")),
            ("remoteServicePort", J::N(port as i64)),
            ("remoteServiceTransport", J::s("tcp")),
        ]),
    )])
    .dumps_compact()
}

/// Open one relay connection: TLS (checked against Control4's CA), check that the far end
/// is the controller that was asked for, send the key.
async fn open(host: &str, port: u16, key_hex: &str, common_name: &str, cfg: &RelayConfig) -> CloudResult<SslStream<TcpStream>> {
    let hello = preamble(key_hex)?;
    let ctx = cfg.context()?;
    let tcp = tokio::time::timeout(cfg.timeout, TcpStream::connect((host, port)))
        .await
        .map_err(|_| Error::Timeout {
            method: "connect to the relay".to_string(),
        })?
        .map_err(Error::Io)?;
    let _ = tcp.set_nodelay(true);
    // No server name and no host-name check: the address is a bare relay address. The
    // certificate chain is verified, and the controller id is checked below.
    let ssl = Ssl::new(&ctx).map_err(Error::from)?;
    let mut s = SslStream::new(ssl, tcp).map_err(Error::from)?;
    tokio::time::timeout(cfg.timeout, Pin::new(&mut s).connect())
        .await
        .map_err(|_| Error::Timeout {
            method: "TLS handshake with the relay".to_string(),
        })?
        .map_err(|e| Error::Tls(format!("relay handshake failed: {e}")))?;
    let cert = s.ssl().peer_certificate().ok_or(CloudError::WrongController)?;
    let wanted = common_name.to_lowercase();
    let matches = cert
        .subject_name()
        .entries_by_nid(Nid::COMMONNAME)
        .map(|e| String::from_utf8_lossy(e.data().as_slice()).to_lowercase())
        .any(|cn| cn == wanted);
    if !matches {
        let _ = s.shutdown().await;
        return Err(CloudError::WrongController);
    }
    s.write_all(&hello).await.map_err(Error::Io)?;
    s.flush().await.map_err(Error::Io)?;
    Ok(s)
}

/// The relay's answer to a service request: where and with which key to connect for one
/// port on the controller.
#[derive(Clone, PartialEq, Eq)]
pub struct ServiceAnswer {
    /// The label that was asked for (`director`, `https`, ...).
    pub label: String,
    /// Relay address for this service.
    pub service_ip: String,
    /// Relay port for this service.
    pub service_port: u16,
    /// The key that opens a connection to this service. Never log it.
    pub service_link_key: String,
    /// The service name the relay echoed.
    pub service_name: String,
}

impl std::fmt::Debug for ServiceAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceAnswer")
            .field("label", &self.label)
            .field("service_ip", &self.service_ip)
            .field("service_port", &self.service_port)
            .field("service_link_key", &"<hidden>")
            .finish()
    }
}

struct Control {
    stream: SslStream<TcpStream>,
    buf: Vec<u8>,
    next_id: u64,
}

/// A loopback port that reaches one port on the remote controller. Dropping it closes
/// the listener; connections already open run on until either side closes.
#[derive(Debug)]
pub struct Forward {
    /// The local port on 127.0.0.1.
    pub port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Forward {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// One remote controller. Keep it while its services are in use: the control channel
/// stays open for the life of this value.
pub struct Tunnel {
    common_name: String,
    cfg: RelayConfig,
    ctl: tokio::sync::Mutex<Control>,
}

impl std::fmt::Debug for Tunnel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tunnel").field("controller", &self.common_name).finish()
    }
}

impl Tunnel {
    /// The whole way in for one controller: authorise, check that remote access is
    /// granted, get the invitation, open the control channel.
    pub async fn open(cloud: &Cloud, common_name: &str, cfg: RelayConfig) -> CloudResult<Tunnel> {
        let auth = cloud.authorize(common_name, SERVICES).await?;
        auth.check_remote()?;
        let answer = cloud.invite(common_name, &auth.token).await?;
        Tunnel::from_invite(&answer, common_name, cfg).await
    }

    /// Open the control channel from an invitation you already have.
    pub async fn from_invite(answer: &InviteAnswer, common_name: &str, cfg: RelayConfig) -> CloudResult<Tunnel> {
        let stream = open(&answer.host, answer.port, &answer.link_key, common_name, &cfg).await?;
        Ok(Tunnel {
            common_name: common_name.to_string(),
            cfg,
            ctl: tokio::sync::Mutex::new(Control {
                stream,
                buf: Vec::new(),
                next_id: 0,
            }),
        })
    }

    /// The controller this tunnel reaches.
    pub fn common_name(&self) -> &str {
        &self.common_name
    }

    /// Ask the relay for one port on the controller. `label` is free text that names the
    /// service (`director`, `sysman`, `https`, `http`, `ssh`); see [`service_port`].
    pub async fn service(&self, label: &str, port: u16) -> CloudResult<ServiceAnswer> {
        let mut ctl = self.ctl.lock().await;
        ctl.next_id += 1;
        let id = ctl.next_id;
        let mut frame = service_request(id, &format!("{label}-{}", uuid4()), port).into_bytes();
        frame.push(0);
        let exchange = async {
            ctl.stream.write_all(&frame).await.map_err(Error::Io)?;
            ctl.stream.flush().await.map_err(Error::Io)?;
            loop {
                while let Some(i) = ctl.buf.iter().position(|b| *b == 0) {
                    let doc: Vec<u8> = ctl.buf.drain(..=i).collect();
                    let doc = &doc[..doc.len() - 1];
                    if doc.iter().all(|b| b.is_ascii_whitespace()) {
                        continue;
                    }
                    let Ok(v) = serde_json::from_slice::<serde_json::Value>(doc) else { continue };
                    let Some(r) = v.get("ServiceResponse") else { continue };
                    if r.get("requestId").and_then(serde_json::Value::as_u64) != Some(id) {
                        continue;
                    }
                    let Some(key) = r.get("serviceLinkKey").and_then(serde_json::Value::as_str) else {
                        return Err(CloudError::ServiceRefused(label.to_string()));
                    };
                    key_bytes(key)?;
                    let service_port = match r.get("servicePort") {
                        Some(serde_json::Value::Number(n)) => n.as_u64(),
                        Some(serde_json::Value::String(s)) => s.trim().parse().ok(),
                        _ => None,
                    }
                    .and_then(|p| u16::try_from(p).ok())
                    .ok_or_else(|| CloudError::BadReply("the relay's service answer has no port".to_string()))?;
                    return Ok(ServiceAnswer {
                        label: label.to_string(),
                        service_ip: r
                            .get("serviceIP")
                            .and_then(serde_json::Value::as_str)
                            .ok_or_else(|| CloudError::BadReply("the relay's service answer has no address".to_string()))?
                            .to_string(),
                        service_port,
                        service_link_key: key.to_string(),
                        service_name: r.get("serviceName").and_then(serde_json::Value::as_str).unwrap_or("").to_string(),
                    });
                }
                let mut chunk = [0u8; 16384];
                let n = ctl.stream.read(&mut chunk).await.map_err(Error::Io)?;
                if n == 0 {
                    return Err(CloudError::Core(Error::Closed("the relay closed the control channel".to_string())));
                }
                ctl.buf.extend_from_slice(&chunk[..n]);
            }
        };
        tokio::time::timeout(self.cfg.timeout, exchange)
            .await
            .map_err(|_| Error::Timeout {
                method: format!("service request ({label})"),
            })?
    }

    /// A dialer for a service: every dial is a new relay connection that starts with the
    /// service's key, after which the stream carries the raw bytes of the service.
    pub fn dialer(&self, service: &ServiceAnswer) -> Dialer {
        let (svc, cn, cfg) = (service.clone(), self.common_name.clone(), self.cfg.clone());
        Dialer::new(&format!("relay:{}", service.label), move || {
            let (svc, cn, cfg) = (svc.clone(), cn.clone(), cfg.clone());
            async move {
                match open(&svc.service_ip, svc.service_port, &svc.service_link_key, &cn, &cfg).await {
                    Ok(s) => Ok(Box::new(s) as BoxStream),
                    Err(CloudError::Core(e)) => Err(e),
                    Err(other) => Err(Error::Closed(other.to_string())),
                }
            }
        })
    }

    /// A Director session through the tunnel: the `director` service, then the Director's
    /// own TLS with the dealer certificate, then c4soap.
    pub async fn director(&self, identity: &Identity, opts: ConnectOptions) -> CloudResult<Director> {
        let svc = self.service("director", service_port::DIRECTOR).await?;
        Ok(Director::connect_over(&self.dialer(&svc), "127.0.0.1", identity, opts).await?)
    }

    /// A loopback port that reaches `port` on the controller, for anything that wants an
    /// ordinary address (Python: `forward`).
    pub async fn forward(&self, label: &str, port: u16) -> CloudResult<Forward> {
        let svc = self.service(label, port).await?;
        let dialer = self.dialer(&svc);
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(Error::Io)?;
        let local = listener.local_addr().map_err(Error::Io)?.port();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut plain, _)) = listener.accept().await else { return };
                let dialer = dialer.clone();
                tokio::spawn(async move {
                    let Ok(mut far) = dialer.dial().await else { return };
                    let _ = tokio::io::copy_bidirectional(&mut plain, &mut far).await;
                    let _ = far.shutdown().await;
                });
            }
        });
        Ok(Forward { port: local, task })
    }

    /// The controller's HTTPS service through the tunnel. The tunnel's TLS already ends at
    /// the controller, so the requests travel as plain HTTP inside it (Python:
    /// `ControllerRest(.., plain=True)` on a forward of port 443). Keep the returned
    /// [`Forward`] for as long as the client is used.
    pub async fn rest(&self) -> CloudResult<(ControllerRest, Forward)> {
        let fwd = self.forward("https", service_port::HTTPS).await?;
        Ok((ControllerRest::plain("127.0.0.1", fwd.port), fwd))
    }

    /// Close the control channel. Services opened from it stop working.
    pub async fn close(&self) {
        let mut ctl = self.ctl.lock().await;
        let _ = ctl.stream.shutdown().await;
    }

    /// A [`Connector`] for a reconnecting [`Session`](crate::session::Session) to one
    /// remote controller. See [`Remote`], which also gives its HTTPS service.
    pub fn connector(cloud: Cloud, common_name: &str, cfg: RelayConfig, identity: &Identity, opts: ConnectOptions) -> Connector {
        let (remote, id) = (Remote::new(cloud, common_name, cfg), identity.clone());
        Connector::new(&format!("remote:{common_name}"), move || {
            let (remote, id, opts) = (remote.clone(), id.clone(), opts.clone());
            async move { remote.director(&id, opts).await }
        })
    }
}

/// One remote controller that is reached again and again: the tunnel is opened on first use and
/// kept. When it no longer works (the control channel is gone, the keys ran out) the next call
/// builds a new one from the account: authorise, invite, control channel, service.
/// Cheap to clone; every clone shares the tunnel.
#[derive(Clone, Debug)]
pub struct Remote(Arc<RemoteInner>);

#[derive(Debug)]
struct RemoteInner {
    cloud: Cloud,
    common_name: String,
    cfg: RelayConfig,
    held: tokio::sync::Mutex<Option<(Arc<Tunnel>, ServiceAnswer)>>,
}

impl Remote {
    /// Nothing is opened yet.
    pub fn new(cloud: Cloud, common_name: &str, cfg: RelayConfig) -> Remote {
        Remote(Arc::new(RemoteInner {
            cloud,
            common_name: common_name.to_string(),
            cfg,
            held: tokio::sync::Mutex::new(None),
        }))
    }

    /// The controller's id.
    pub fn common_name(&self) -> &str {
        &self.0.common_name
    }

    async fn fresh(&self) -> CloudResult<(Arc<Tunnel>, ServiceAnswer)> {
        let i = &self.0;
        let tunnel = Arc::new(Tunnel::open(&i.cloud, &i.common_name, i.cfg.clone()).await?);
        let svc = tunnel.service("director", service_port::DIRECTOR).await?;
        Ok((tunnel, svc))
    }

    /// Open a Director session through the tunnel.
    pub async fn director(&self, identity: &Identity, opts: ConnectOptions) -> Result<Director> {
        let mut held = self.0.held.lock().await;
        if let Some((tunnel, svc)) = held.as_ref() {
            match Director::connect_over(&tunnel.dialer(svc), "127.0.0.1", identity, opts.clone()).await {
                Ok(d) => return Ok(d),
                Err(_) => {
                    tunnel.close().await;
                    *held = None;
                }
            }
        }
        let (tunnel, svc) = self.fresh().await.map_err(to_core)?;
        let d = Director::connect_over(&tunnel.dialer(&svc), "127.0.0.1", identity, opts).await?;
        *held = Some((tunnel, svc));
        Ok(d)
    }

    /// The controller's HTTPS service (driver files) through the same tunnel. The tunnel's TLS
    /// ends at the controller, so plain HTTP travels inside it.
    pub async fn rest(&self) -> Result<ControllerRest> {
        let mut held = self.0.held.lock().await;
        for again in [true, false] {
            if held.is_none() {
                *held = Some(self.fresh().await.map_err(to_core)?);
            }
            let tunnel = held.as_ref().expect("just filled").0.clone();
            match tunnel.service("https", service_port::HTTPS).await {
                Ok(svc) => return Ok(ControllerRest::over(tunnel.dialer(&svc), "127.0.0.1").system(&self.0.common_name)),
                // The control channel is gone: once more with a new tunnel.
                Err(CloudError::Core(_)) if again => {
                    tunnel.close().await;
                    *held = None;
                }
                Err(e) => return Err(to_core(e)),
            }
        }
        unreachable!("the second round returns")
    }

    /// Close the tunnel. Sessions through it end.
    pub async fn close(&self) {
        if let Some((tunnel, _)) = self.0.held.lock().await.take() {
            tunnel.close().await;
        }
    }
}

fn to_core(e: CloudError) -> Error {
    match e {
        CloudError::Core(e) => e,
        other => Error::Closed(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preamble_is_length_then_key() {
        let p = preamble("00112233445566778899aabbccddeeff00112233").unwrap();
        assert_eq!(p.len(), 21);
        assert_eq!(p[0], 0x14);
        assert_eq!(&p[1..4], &[0x00, 0x11, 0x22]);
        assert!(preamble("xyz").is_err());
        assert!(preamble("abc").is_err());
        assert!(preamble("").is_err());
    }

    #[test]
    fn service_request_bytes_match_python() {
        // json.dumps({"ServiceRequest": {...}}, separators=(",", ":"))
        assert_eq!(
            service_request(3, "director-00000000-0000-4000-8000-000000000000", 5021),
            concat!(
                r#"{"ServiceRequest":{"requestId":3,"deviceUUID":"RAS_Application_UUID","#,
                r#""remoteServiceName":"director-00000000-0000-4000-8000-000000000000","remoteServiceIP":"127.0.0.1","#,
                r#""remoteServicePort":5021,"remoteServiceTransport":"tcp"}}"#
            )
        );
    }

    #[test]
    fn keys_never_show_in_debug_output() {
        let s = ServiceAnswer {
            label: "director".into(),
            service_ip: "192.0.2.1".into(),
            service_port: 1,
            service_link_key: "00112233445566778899aabbccddeeff00112233".into(),
            service_name: "x".into(),
        };
        assert!(!format!("{s:?}").contains("0011223344"));
    }
}
