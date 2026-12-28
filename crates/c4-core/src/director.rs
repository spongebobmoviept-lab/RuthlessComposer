//! The live connection: TLS, the reader/writer tasks, request/reply matching, events.

use crate::error::{Error, Result};
use crate::guard::{self, Practice};
use crate::line::Line;
use crate::response::{Event, Response};
use crate::tree::{Mark, Tree};
use crate::wire::{build_request_with, decode_document, FrameBuffer, Param, RequestOptions};
use crate::xml::Element;
use openssl::pkey::PKey;
use openssl::ssl::{SslConnector, SslFiletype, SslMethod, SslVerifyMode, SslVersion};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{broadcast, mpsc, oneshot, watch};

/// The client identity for mutual TLS: paths to the dealer client certificate and its
/// private key, both PEM. The files are read at connect time and never logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// PEM certificate (may include the chain).
    pub cert_path: PathBuf,
    /// PEM private key.
    pub key_path: PathBuf,
}

impl Identity {
    /// Identity from two paths.
    pub fn new(cert_path: impl Into<PathBuf>, key_path: impl Into<PathBuf>) -> Identity {
        Identity {
            cert_path: cert_path.into(),
            key_path: key_path.into(),
        }
    }

    /// Identity from the environment variables `C4_CERT` and `C4_KEY`.
    pub fn from_env() -> Result<Identity> {
        let get =
            |k: &str| std::env::var(k).map_err(|_| Error::Invalid(format!("environment variable {k} is not set")));
        Ok(Identity::new(get("C4_CERT")?, get("C4_KEY")?))
    }
}

/// The certificate (with its chain) and the key out of one locked file (`.p12`, `.pfx`), both as PEM. `password` is
/// what the person typed for that file; nothing is kept of it, and none is known here.
pub fn open_locked(file: &[u8], password: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    let bad = |m: &str| Error::Invalid(m.to_string());
    let p12 = openssl::pkcs12::Pkcs12::from_der(file).map_err(|_| bad("that is not a certificate file ending in .p12 or .pfx"))?;
    let all = p12.parse2(password).map_err(|_| bad("the password does not open this file, or it is locked in a way this program does not know"))?;
    let (Some(cert), Some(key)) = (all.cert, all.pkey) else { return Err(bad("the file does not hold both a certificate and its key")) };
    let own = |_| bad("the certificate could not be read");
    let mut pem = cert.to_pem().map_err(own)?;
    for c in all.ca.iter().flatten() {
        pem.extend(c.to_pem().map_err(own)?);
    }
    Ok((pem, key.private_key_to_pem_pkcs8().map_err(own)?))
}

/// Knobs for [`Director::connect_with`]. `Default` matches the Python client.
#[derive(Debug, Clone)]
pub struct ConnectOptions {
    /// Limit for the TCP connect and for the TLS handshake (each). Default 15 s.
    pub connect_timeout: Duration,
    /// How long a call waits for its reply. Default 15 s.
    pub call_timeout: Duration,
    /// Verify the Director's certificate against this CA file. `None` (default) does not
    /// verify, which is what Composer itself does.
    pub ca_path: Option<PathBuf>,
    /// Passphrase for an encrypted private key.
    pub key_password: Option<String>,
    /// OpenSSL security level. `None` (default) tries the system default first and, if the
    /// certificate will not load or the handshake fails, retries once at level 0 with old
    /// TLS versions allowed (for controllers with weak keys or signatures).
    pub security_level: Option<u32>,
    /// How many events a slow subscriber may fall behind before it starts losing the oldest.
    pub event_capacity: usize,
}

impl Default for ConnectOptions {
    fn default() -> Self {
        ConnectOptions {
            connect_timeout: Duration::from_secs(15),
            call_timeout: Duration::from_secs(15),
            ca_path: None,
            key_password: None,
            security_level: None,
            event_capacity: 1024,
        }
    }
}

/// Counters for one connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub struct Stats {
    /// Requests written.
    pub requests: u64,
    /// Replies received.
    pub replies: u64,
    /// Events received.
    pub events: u64,
    /// Bytes written.
    pub bytes_out: u64,
    /// Bytes read.
    pub bytes_in: u64,
    /// Documents that were not valid XML.
    pub bad_documents: u64,
    /// Replies that arrived for a call nobody was waiting on any more.
    pub orphan_replies: u64,
}

#[derive(Default)]
struct Counters {
    requests: AtomicU64,
    replies: AtomicU64,
    events: AtomicU64,
    bytes_out: AtomicU64,
    bytes_in: AtomicU64,
    bad_documents: AtomicU64,
    orphan_replies: AtomicU64,
}

struct Pending {
    method: String,
    /// The item it asks about.
    about: Option<i64>,
    tx: oneshot::Sender<Result<Response>>,
    /// When the caller stops waiting.
    deadline: Instant,
    /// It changes something: the controller may still work on it when nobody waits any more.
    changes: bool,
}

/// How long after its deadline an unanswered, abandoned call is still expected to be answered.
const STALE_GRACE: Duration = Duration::from_secs(60);

/// The call whose answer says that nothing older is answered any more.
const FENCE: &str = "Ping";
/// How long a device that did not answer is left alone. It ends sooner when the late answer comes.
const QUIET: Duration = Duration::from_secs(30);
/// How long a read waits while nothing at all has come from the Director since a call was given up: it stands still, and
/// everything on the screen would wait its full time one after the other.
const STILL: Duration = Duration::from_secs(3);

/// The item a call is about, from its parameters.
fn about(params: &[Param]) -> Option<i64> {
    let is = |p: &&Param| ["iddevice", "iditem", "idroom"].iter().any(|n| p.name.eq_ignore_ascii_case(n));
    params.iter().find(is).and_then(|p| p.value.trim().parse().ok())
}

struct Shared {
    /// Calls that were passed over: should an answer come all the same, it belongs to nobody.
    passed: Mutex<Vec<String>>,
    /// The items that did not answer, and since when.
    quiet: Mutex<HashMap<i64, Instant>>,
    /// Milliseconds after `started` at which the last call was given up, plus one. 0: none was.
    gave_up_ms: AtomicU64,
    /// When this connection started; `last_rx_ms` counts from here.
    started: Instant,
    /// Milliseconds after `started` at which the last bytes arrived.
    last_rx_ms: AtomicU64,
    /// Calls whose request is on the wire, oldest first. The Director answers in order.
    pending: Mutex<VecDeque<Pending>>,
    events: broadcast::Sender<Event>,
    closed: watch::Sender<Option<String>>,
    counters: Counters,
    /// What can have changed the item tree.
    tree: Arc<Tree>,
    /// Told when the whole project is replaced or cleared. See [`Director::on_replaced`].
    replaced: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl Shared {
    fn close(&self, reason: &str) {
        self.closed.send_if_modified(|c| {
            if c.is_none() {
                *c = Some(reason.to_string());
                true
            } else {
                false
            }
        });
        let drained: Vec<Pending> = self.pending.lock().unwrap().drain(..).collect();
        for p in drained {
            let _ = p.tx.send(Err(Error::Closed(reason.to_string())));
        }
    }

    fn closed_reason(&self) -> Option<String> {
        self.closed.borrow().clone()
    }

    fn deliver(&self, doc: String) {
        // Events are marked async="1" on the root element; everything else is a reply.
        let parsed: Result<Response> = match Element::parse(&doc) {
            Ok(root) if root.attr("async") == Some("1") => {
                self.counters.events.fetch_add(1, Ordering::Relaxed);
                let ev = Event::from_root(root, doc);
                // Before the next answer is handed out: who gets that one has to know of this.
                self.tree.heard(&ev);
                let _ = self.events.send(ev);
                return;
            }
            Ok(root) => Ok(Response::from_root(root, doc)),
            Err(e) => {
                self.counters.bad_documents.fetch_add(1, Ordering::Relaxed);
                let head = &doc[..doc.find('>').map(|i| i + 1).unwrap_or(doc.len())];
                if head.contains("async=\"1\"") {
                    self.tree.unread();
                    return; // a broken event: nobody is waiting on it
                }
                Err(Error::Xml {
                    message: e.to_string(),
                    raw: doc,
                })
            }
        };
        let name: Option<String> = match &parsed {
            Ok(r) => Some(r.name.clone()),
            Err(Error::Xml { raw, .. }) => sniff_name(raw),
            Err(_) => None,
        };
        self.counters.replies.fetch_add(1, Ordering::Relaxed);
        let (target, skipped) = {
            let mut q = self.pending.lock().unwrap();
            // Forget calls that were given up on long ago and never answered, so one lost
            // reply cannot shift every later reply of the same method by one.
            let now = Instant::now();
            while q
                .front()
                .is_some_and(|p| p.tx.is_closed() && now > p.deadline + STALE_GRACE)
            {
                q.pop_front();
            }
            // Replies come back in request order and echo the method name. If the oldest
            // waiting call has a different name but a later one matches, the earlier
            // requests never got an answer: fail them instead of handing them the wrong reply.
            let found = name.as_ref().map(|n| q.iter().position(|p| &p.method == n));
            if let (Some(None), Some(n)) = (found, &name) {
                let mut passed = self.passed.lock().unwrap();
                if let Some(i) = passed.iter().position(|m| m == n) {
                    passed.remove(i);
                    self.counters.orphan_replies.fetch_add(1, Ordering::Relaxed);
                    return;
                }
            }
            let idx = found.flatten().unwrap_or(0);
            let idx = idx.min(q.len());
            let skipped: Vec<Pending> = q.drain(..idx).collect();
            (q.pop_front(), skipped)
        };
        for p in skipped {
            let method = p.method.clone();
            {
                let mut passed = self.passed.lock().unwrap();
                passed.push(method.clone());
                let over = passed.len().saturating_sub(32);
                passed.drain(..over);
            }
            let _ = p.tx.send(Err(Error::Timeout { method }));
        }
        match target {
            Some(p) => {
                if p.tx.send(parsed).is_err() {
                    // The caller gave up (timeout or cancelled); the reply is dropped here so
                    // it cannot be mistaken for the answer to a later call.
                    self.counters.orphan_replies.fetch_add(1, Ordering::Relaxed);
                    // Late, but it answers again.
                    if let Some(id) = p.about {
                        self.quiet.lock().unwrap().remove(&id);
                    }
                }
            }
            None => {
                self.counters.orphan_replies.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// Counts the end of a change, however it ended.
struct Ended<'a>(Option<(&'a Arc<Tree>, &'a str)>);
impl Drop for Ended<'_> {
    fn drop(&mut self) {
        if let Some((tree, method)) = self.0 { tree.wrote(method) }
    }
}

/// Does the controller tell what changes after this call? `None`: this call has nothing to do with it.
fn tells_after(method: &str, params: &[Param], done: &Result<Response>) -> Option<bool> {
    if method.eq_ignore_ascii_case("UnregisterEventListener") { return Some(false) }
    let on = || params.iter().any(|p| p.name == "enable" && ["1", "true"].iter().any(|v| p.value.eq_ignore_ascii_case(v)));
    method.eq_ignore_ascii_case("EnableEvents").then(|| on() && done.as_ref().is_ok_and(Response::ok))
}

fn sniff_name(raw: &str) -> Option<String> {
    let head_end = raw.find('>').unwrap_or(raw.len());
    let head = &raw[..head_end];
    let i = head.find("name=\"")? + 6;
    let j = head[i..].find('"')? + i;
    Some(head[i..j].to_string())
}

enum Outgoing {
    Frame { bytes: Vec<u8>, pending: Option<Pending> },
    Shutdown,
}

struct Inner {
    shared: Arc<Shared>,
    out: mpsc::UnboundedSender<Outgoing>,
    /// One request in flight at a time, like Composer does on each of its connections: a reply has no number, only the
    /// name of the call, so two of the same kind under way could be mixed up. Who goes next: [`crate::line`].
    line: Arc<Line>,
    call_timeout: Duration,
    host: String,
    port: u16,
    tls: String,
    read_only: AtomicBool,
    reader: tokio::task::JoinHandle<()>,
    writer: tokio::task::JoinHandle<()>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.reader.abort();
        self.writer.abort();
        self.shared.close("connection dropped");
    }
}

/// A live session with one controller's Director.
///
/// Cloning is cheap and every clone shares the same connection; it is `Send + Sync`, so put
/// one in your server state and use it from any task. Calls are sent one at a time: commands to
/// devices first, then what is looked at, then the background, each in the order they were made
/// ([`line`](crate::line)). The connection closes when the last clone is dropped or
/// [`Director::close`] is called.
#[derive(Clone)]
pub struct Director {
    inner: Arc<Inner>,
    /// This handle belongs to a practice run: changes are written down here, not sent.
    practice: Option<Arc<Practice>>,
}

impl std::fmt::Debug for Director {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Director")
            .field("host", &self.inner.host)
            .field("port", &self.inner.port)
            .field("tls", &self.inner.tls)
            .field("connected", &self.is_connected())
            .finish()
    }
}

fn build_connector(identity: &Identity, opts: &ConnectOptions, level: Option<u32>) -> Result<SslConnector> {
    let mut b = SslConnector::builder(SslMethod::tls_client())?;
    if let Some(level) = level {
        b.set_security_level(level);
        if level == 0 {
            b.set_min_proto_version(Some(SslVersion::TLS1))?;
            b.set_cipher_list("ALL:@SECLEVEL=0")?;
        }
    }
    match &opts.ca_path {
        Some(ca) => {
            b.set_ca_file(ca)
                .map_err(|e| Error::Tls(format!("cannot load CA file: {e}")))?;
            b.set_verify(SslVerifyMode::PEER);
        }
        // Composer itself does not verify the Director's certificate.
        None => b.set_verify(SslVerifyMode::NONE),
    }
    b.set_certificate_chain_file(&identity.cert_path)
        .map_err(|e| Error::Tls(format!("cannot load client certificate: {e}")))?;
    match &opts.key_password {
        Some(pw) => {
            let pem =
                std::fs::read(&identity.key_path).map_err(|e| Error::Tls(format!("cannot read client key: {e}")))?;
            let key = PKey::private_key_from_pem_passphrase(&pem, pw.as_bytes())
                .map_err(|e| Error::Tls(format!("cannot unlock client key: {e}")))?;
            b.set_private_key(&key)
                .map_err(|e| Error::Tls(format!("cannot use client key: {e}")))?;
        }
        None => b
            .set_private_key_file(&identity.key_path, SslFiletype::PEM)
            .map_err(|e| Error::Tls(format!("cannot load client key: {e}")))?,
    }
    b.check_private_key()
        .map_err(|e| Error::Tls(format!("client key does not match the certificate: {e}")))?;
    Ok(b.build())
}

async fn tls_handshake<S>(
    transport: S,
    host: &str,
    identity: &Identity,
    opts: &ConnectOptions,
    level: Option<u32>,
) -> Result<tokio_openssl::SslStream<S>>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let connector = build_connector(identity, opts, level)?;
    let mut cfg = connector.configure()?;
    if opts.ca_path.is_none() {
        cfg.set_verify_hostname(false);
    }
    let ssl = cfg.into_ssl(host)?;
    let mut stream = tokio_openssl::SslStream::new(ssl, transport)?;
    tokio::time::timeout(opts.connect_timeout, Pin::new(&mut stream).connect())
        .await
        .map_err(|_| Error::Timeout {
            method: "TLS handshake".to_string(),
        })?
        .map_err(|e| Error::Tls(format!("handshake failed: {e}")))?;
    Ok(stream)
}

async fn tls_connect(
    host: &str,
    port: u16,
    identity: &Identity,
    opts: &ConnectOptions,
    level: Option<u32>,
) -> Result<tokio_openssl::SslStream<crate::net::Prompt>> {
    // Fail on a bad certificate or key before anything goes on the network.
    build_connector(identity, opts, level)?;
    let tcp = tokio::time::timeout(opts.connect_timeout, TcpStream::connect((host, port)))
        .await
        .map_err(|_| Error::Timeout {
            method: "connect".to_string(),
        })??;
    let _ = tcp.set_nodelay(true);
    tls_handshake(crate::net::Prompt(tcp), host, identity, opts, level).await
}

/// The Director's own TLS (client certificate, same policy and retry as [`tls_dial`]) on
/// top of any transport a [`Dialer`](crate::net::Dialer) opens: a relay tunnel service, a
/// loopback forward. `host` is only used as the TLS server name (an address sends none).
pub(crate) async fn tls_over(
    dialer: &crate::net::Dialer,
    host: &str,
    identity: &Identity,
    opts: &ConnectOptions,
) -> Result<tokio_openssl::SslStream<crate::net::BoxStream>> {
    check_identity_files(identity)?;
    let attempt = |level: Option<u32>| async move {
        build_connector(identity, opts, level)?;
        let transport = tokio::time::timeout(opts.connect_timeout, dialer.dial())
            .await
            .map_err(|_| Error::Timeout {
                method: "connect".to_string(),
            })??;
        tls_handshake(transport, host, identity, opts, level).await
    };
    match opts.security_level {
        Some(level) => attempt(Some(level)).await,
        None => match attempt(None).await {
            Ok(s) => Ok(s),
            Err(Error::Tls(first)) => match attempt(Some(0)).await {
                Ok(s) => Ok(s),
                Err(Error::Tls(second)) => Err(Error::Tls(format!("{first}; retry at security level 0: {second}"))),
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        },
    }
}

/// TLS to a controller port with the client certificate: the system default policy first,
/// then (unless a level is pinned) one retry at security level 0 with old TLS allowed, for
/// controllers with old TLS or weak keys.
pub(crate) async fn tls_dial(
    host: &str,
    port: u16,
    identity: &Identity,
    opts: &ConnectOptions,
) -> Result<tokio_openssl::SslStream<crate::net::Prompt>> {
    check_identity_files(identity)?;
    match opts.security_level {
        Some(level) => tls_connect(host, port, identity, opts, Some(level)).await,
        None => match tls_connect(host, port, identity, opts, None).await {
            Ok(s) => Ok(s),
            // Old controllers can need weak keys/signatures the system default refuses.
            Err(Error::Tls(first)) => match tls_connect(host, port, identity, opts, Some(0)).await {
                Ok(s) => Ok(s),
                Err(Error::Tls(second)) => Err(Error::Tls(format!("{first}; retry at security level 0: {second}"))),
                Err(e) => Err(e),
            },
            Err(e) => Err(e),
        },
    }
}

fn check_identity_files(identity: &Identity) -> Result<()> {
    for (label, p) in [("certificate", &identity.cert_path), ("key", &identity.key_path)] {
        if !Path::new(p).is_file() {
            return Err(Error::Invalid(format!("client {label} file not found")));
        }
    }
    Ok(())
}

impl Director {
    /// Connect to a Director over TLS with the client certificate, using the default
    /// options (no server-certificate verification, 15 s timeouts).
    pub async fn connect(host: &str, port: u16, identity: &Identity) -> Result<Director> {
        Director::connect_with(host, port, identity, ConnectOptions::default()).await
    }

    /// Connect with explicit [`ConnectOptions`].
    pub async fn connect_with(host: &str, port: u16, identity: &Identity, opts: ConnectOptions) -> Result<Director> {
        let stream = tls_dial(host, port, identity, &opts).await?;
        let tls = {
            let ssl = stream.ssl();
            let cipher = ssl.current_cipher().map(|c| c.name()).unwrap_or("?");
            format!("{} {}", ssl.version_str(), cipher)
        };
        Ok(Director::start(stream, host, port, tls, &opts))
    }

    /// Connect through any transport: the Director's own TLS (with the client certificate)
    /// is run on top of the stream the dialer opens. This is how a session goes through a
    /// relay tunnel. `host` is the TLS server name and what [`Director::host`] shows.
    pub async fn connect_over(
        dialer: &crate::net::Dialer,
        host: &str,
        identity: &Identity,
        opts: ConnectOptions,
    ) -> Result<Director> {
        let stream = tls_over(dialer, host, identity, &opts).await?;
        let tls = {
            let ssl = stream.ssl();
            let cipher = ssl.current_cipher().map(|c| c.name()).unwrap_or("?");
            format!("{} {} via {}", ssl.version_str(), cipher, dialer.label())
        };
        Ok(Director::start(stream, host, 0, tls, &opts))
    }

    /// Run the protocol over a stream you already have (a tunnel for remote access, or an
    /// in-memory pipe in tests). The stream must already be past any TLS handshake.
    pub fn from_stream<S>(stream: S, opts: ConnectOptions) -> Director
    where
        S: AsyncRead + AsyncWrite + Send + 'static,
    {
        Director::start(stream, "", 0, "custom stream".to_string(), &opts)
    }

    fn start<S>(stream: S, host: &str, port: u16, tls: String, opts: &ConnectOptions) -> Director
    where
        S: AsyncRead + AsyncWrite + Send + 'static,
    {
        let (mut rd, mut wr) = tokio::io::split(stream);
        let (events, _) = broadcast::channel(opts.event_capacity.max(1));
        let (closed, _) = watch::channel(None);
        let shared = Arc::new(Shared {
            replaced: Mutex::default(),
            passed: Mutex::default(),
            quiet: Mutex::default(),
            gave_up_ms: AtomicU64::new(0),
            started: Instant::now(),
            last_rx_ms: AtomicU64::new(0),
            pending: Mutex::new(VecDeque::new()),
            events,
            closed,
            counters: Counters::default(),
            tree: Arc::default(),
        });
        let (out, mut out_rx) = mpsc::unbounded_channel::<Outgoing>();

        // Writer: owns the write half so a request is always written whole, even if the
        // task that made the call is cancelled halfway.
        let w_shared = shared.clone();
        let writer = tokio::spawn(async move {
            while let Some(msg) = out_rx.recv().await {
                match msg {
                    Outgoing::Frame { bytes, pending } => {
                        if let Some(reason) = w_shared.closed_reason() {
                            if let Some(p) = pending {
                                let _ = p.tx.send(Err(Error::Closed(reason)));
                            }
                            continue;
                        }
                        // Queue the waiter before the bytes go out so the reply cannot win the race.
                        if let Some(p) = pending {
                            w_shared.pending.lock().unwrap().push_back(p);
                        }
                        let res = async {
                            wr.write_all(&bytes).await?;
                            wr.flush().await
                        }
                        .await;
                        match res {
                            Ok(()) => {
                                w_shared.counters.requests.fetch_add(1, Ordering::Relaxed);
                                w_shared
                                    .counters
                                    .bytes_out
                                    .fetch_add(bytes.len() as u64, Ordering::Relaxed);
                            }
                            Err(e) => {
                                w_shared.close(&format!("write failed: {e}"));
                            }
                        }
                    }
                    Outgoing::Shutdown => {
                        let _ = wr.shutdown().await;
                        w_shared.close("closed by us");
                        break;
                    }
                }
            }
        });

        // Reader: splits the byte stream on NUL and hands each document to its owner.
        let r_shared = shared.clone();
        let reader = tokio::spawn(async move {
            let mut frames = FrameBuffer::new();
            let mut chunk = vec![0u8; 64 * 1024];
            let reason = loop {
                match rd.read(&mut chunk).await {
                    Ok(0) => break "the Director closed the connection".to_string(),
                    Ok(n) => {
                        r_shared.counters.bytes_in.fetch_add(n as u64, Ordering::Relaxed);
                        r_shared
                            .last_rx_ms
                            .store(r_shared.started.elapsed().as_millis() as u64, Ordering::Relaxed);
                        frames.push(&chunk[..n]);
                        while let Some(doc) = frames.next_frame() {
                            r_shared.deliver(decode_document(doc));
                        }
                    }
                    Err(e) => break format!("read failed: {e}"),
                }
            };
            r_shared.close(&reason);
        });

        Director {
            inner: Arc::new(Inner {
                shared,
                out,
                line: Arc::default(),
                call_timeout: opts.call_timeout,
                host: host.to_string(),
                port,
                tls,
                read_only: AtomicBool::new(false),
                reader,
                writer,
            }),
            practice: None,
        }
    }

    /// Look only: from now on every clone of this connection refuses calls that can change
    /// something, with [`Error::ReadOnly`]. See [`guard`](crate::guard).
    pub fn set_read_only(&self, on: bool) {
        self.inner.read_only.store(on, Ordering::Relaxed);
    }

    /// True when this connection is look only.
    pub fn is_read_only(&self) -> bool {
        self.inner.read_only.load(Ordering::Relaxed)
    }

    /// A handle to the same connection for a practice run: reads go through, the first change
    /// stops with [`Error::Practice`] and is written down in `run`.
    pub fn practice(&self, run: Arc<Practice>) -> Director {
        Director {
            inner: self.inner.clone(),
            practice: Some(run),
        }
    }

    /// `f` runs whenever a call goes out over this connection that puts another project on the controller (`Download`)
    /// or clears it (`New`), whoever sends it: once as it goes out, and again when it ended, answered or not. From
    /// then on nothing known of the old project may be trusted.
    pub fn on_replaced(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.inner.shared.replaced.lock().unwrap() = Some(Arc::new(f));
    }

    /// What can have changed the item tree, as this connection saw it. See [`Tree`].
    pub fn tree(&self) -> Arc<Tree> {
        self.inner.shared.tree.clone()
    }

    fn may_send(&self, method: &str, params: &[Param]) -> Result<()> {
        if let Some(why) = guard::harm(method, params) { return Err(Error::Invalid(why.into())) }
        if self.practice.is_none() && !self.is_read_only() || !guard::changes_something(method, params) {
            return Ok(());
        }
        let call = method.to_string();
        if let Some(run) = &self.practice {
            run.stop(method, guard::call_text(params));
            return Err(Error::Practice { call });
        }
        // Which call it was: a read that is refused by mistake is found this way (secrets are left out of the text).
        tracing::warn!(target: "c4::wire", method, what = %guard::call_text(params), "refused: this system is marked look only");
        Err(Error::ReadOnly { call })
    }

    /// Call a Director method and wait for its reply.
    ///
    /// The reply is returned whatever it says: check [`Response::ok`] / [`Response::fault`]
    /// (or use [`Response::check`]). `Err` means the transport failed, the reply was not XML,
    /// or nothing came back in time.
    pub async fn call(&self, method: &str, params: &[Param]) -> Result<Response> {
        self.call_with(method, params, &RequestOptions::default()).await
    }

    /// [`Director::call`] with a custom envelope or timeout.
    pub async fn call_with(&self, method: &str, params: &[Param], opts: &RequestOptions) -> Result<Response> {
        self.call_marked(method, params, opts).await.map(|(r, _)| r)
    }

    /// [`Director::call_with`], and the moment right before it went out: the answer has everything from before it.
    pub async fn call_marked(&self, method: &str, params: &[Param], opts: &RequestOptions) -> Result<(Response, Mark)> {
        self.may_send(method, params)?;
        let said = tracing::enabled!(target: "c4::wire", tracing::Level::DEBUG).then(|| guard::call_text(params));
        let bytes = build_request_with(method, params, opts, true);
        let sent = bytes.len() as u64;
        let mut timeout = opts.timeout.unwrap_or(self.inner.call_timeout);
        let (shared, about) = (&self.inner.shared, about(params));
        let changes = guard::changes_something(method, params);
        if changes { guard::sends() }
        // A call that brings its own time was thought about: it is always sent, and gets that time.
        let plain_read = !changes && opts.timeout.is_none();
        let _turn = self.inner.line.turn(changes && method.to_ascii_lowercase().starts_with("sendto")).await;
        if let Some(reason) = shared.closed_reason() {
            return Err(Error::Closed(reason));
        }
        if plain_read {
            // Looked at when it is its turn: the one before may have been the same device.
            if let Some(id) = about {
                let mut quiet = shared.quiet.lock().unwrap();
                match quiet.get(&id).map(|t| QUIET.saturating_sub(t.elapsed())) {
                    Some(left) if !left.is_zero() => return Err(Error::Quiet { id, seconds: left.as_secs() + 1 }),
                    Some(_) => drop(quiet.remove(&id)),
                    None => {}
                }
            }
            let gave_up = shared.gave_up_ms.load(Ordering::Relaxed);
            if gave_up > 0 && shared.last_rx_ms.load(Ordering::Relaxed) < gave_up {
                timeout = timeout.min(STILL);
            }
        }
        // One of this kind was given up and may never be answered. The next answer of that name would then be taken for its
        // late one, and so on for every call after it. The answer to a call with another name ends that: whatever is older
        // gets none any more.
        let older = shared.pending.lock().unwrap().iter().any(|p| p.method == method && p.tx.is_closed());
        if older && method != FENCE {
            let ping = build_request_with(FENCE, &[], &RequestOptions::default(), true);
            if let Err(e) = self.exchange(FENCE, ping, timeout, None, false).await {
                if plain_read {
                    return Err(match e { Error::Timeout { .. } => Error::Timeout { method: method.to_string() }, e => e });
                }
            }
        }
        let started = Instant::now();
        let another = ["Download", "New"].iter().any(|m| method.eq_ignore_ascii_case(m));
        let tell = || if let Some(f) = shared.replaced.lock().unwrap().clone().filter(|_| another) { f() };
        tell();
        let mark = shared.tree.mark();
        if changes { shared.tree.wrote(method) }
        // Counted when it ended too, also when nobody waits for it any more.
        let ended = Ended(changes.then_some((&shared.tree, method)));
        let done = self.exchange(method, bytes, timeout, about, changes).await;
        drop(ended);
        tell();
        if let Some(on) = tells_after(method, params, &done) { shared.tree.tell(on) }
        match (&done, about) {
            (Err(Error::Timeout { .. }), id) => {
                shared.gave_up_ms.store(shared.started.elapsed().as_millis() as u64 + 1, Ordering::Relaxed);
                if let Some(id) = id.filter(|_| !changes) {
                    shared.quiet.lock().unwrap().insert(id, Instant::now());
                }
            }
            (Ok(_), Some(id)) => drop(shared.quiet.lock().unwrap().remove(&id)),
            _ => {}
        }
        // One line per call for the log: name, parameters without secrets, sizes, time.
        let ms = started.elapsed().as_millis() as u64;
        let said = said.unwrap_or_default();
        match &done {
            Ok(r) => match r.fault() {
                None => tracing::debug!(target: "c4::wire", method, sent, bytes = r.raw.len() as u64, ms, "{said}"),
                Some(why) => {
                    let why = crate::redact::text(&why.to_string());
                    tracing::debug!(target: "c4::wire", method, sent, ms, "refused by the controller: {why} {said}")
                }
            },
            Err(e @ Error::Xml { .. }) => tracing::warn!(target: "c4::wire", method, sent, ms, "the reply could not be read: {}", crate::redact::text(&e.to_string())),
            Err(e) => tracing::warn!(target: "c4::wire", method, sent, ms, "{e} {said}"),
        }
        done.map(|r| (r, mark))
    }

    /// Send one request and wait for its answer. Only for who has the turn.
    async fn exchange(&self, method: &str, bytes: Vec<u8>, timeout: Duration, about: Option<i64>, changes: bool) -> Result<Response> {
        let (tx, rx) = oneshot::channel();
        let pending = Pending {
            method: method.to_string(),
            about,
            tx,
            deadline: Instant::now() + timeout,
            changes,
        };
        self.inner
            .out
            .send(Outgoing::Frame {
                bytes,
                pending: Some(pending),
            })
            .map_err(|_| Error::Closed("connection task ended".to_string()))?;
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(Error::Closed(
                self.inner
                    .shared
                    .closed_reason()
                    .unwrap_or_else(|| "connection task ended".to_string()),
            )),
            // The waiter stays queued, so a late reply is swallowed instead of being taken
            // for the answer to the next call.
            Err(_) => Err(Error::Timeout {
                method: method.to_string(),
            }),
        }
    }

    /// Send a request marked `async="True"`. The Director sends **no reply** to these
    /// (confirmed live); whatever the method produces arrives later as an event. This is how
    /// Composer sends `SendToDeviceAsync`. Returns once the request is queued for writing.
    pub fn send_no_reply(&self, method: &str, params: &[Param]) -> Result<()> {
        self.send_no_reply_with(method, params, &RequestOptions::default())
    }

    /// [`Director::send_no_reply`] with a custom envelope.
    pub fn send_no_reply_with(&self, method: &str, params: &[Param], opts: &RequestOptions) -> Result<()> {
        self.may_send(method, params)?;
        if let Some(reason) = self.inner.shared.closed_reason() {
            return Err(Error::Closed(reason));
        }
        if guard::changes_something(method, params) {
            guard::sends();
            self.inner.shared.tree.wrote(method);
        }
        let bytes = build_request_with(method, params, opts, false);
        tracing::debug!(target: "c4::wire", method, sent = bytes.len() as u64, "no reply expected; {}", guard::call_text(params));
        self.inner
            .out
            .send(Outgoing::Frame { bytes, pending: None })
            .map_err(|_| Error::Closed("connection task ended".to_string()))
    }

    /// Subscribe to events. Each subscriber gets every event from the moment it subscribes;
    /// one that falls more than `event_capacity` behind gets a `Lagged` error and continues
    /// with the oldest event still held. Nothing arrives until [`Director::enable_events`]
    /// has been called on this connection.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.inner.shared.events.subscribe()
    }

    /// Ask the Director to start pushing every event on this connection.
    ///
    /// Sends `EnableEvents` with `enable = 1`, the shape Composer uses. The param matters:
    /// without it the Director still answers `<success/>` but sends no events (checked live).
    pub async fn enable_events(&self) -> Result<Response> {
        self.set_events_enabled(true).await
    }

    /// True until the connection drops or is closed.
    pub fn is_connected(&self) -> bool {
        self.inner.shared.closed.borrow().is_none()
    }

    /// Wait until the connection is gone and return why. Use it to drive a reconnect.
    pub async fn closed(&self) -> String {
        let mut rx = self.inner.shared.closed.subscribe();
        loop {
            if let Some(r) = rx.borrow_and_update().clone() {
                return r;
            }
            if rx.changed().await.is_err() {
                return "connection dropped".to_string();
            }
        }
    }

    /// Close the connection. Calls still waiting fail with [`Error::Closed`].
    pub async fn close(&self) {
        if self.inner.out.send(Outgoing::Shutdown).is_ok() {
            let _ = tokio::time::timeout(Duration::from_secs(2), self.closed()).await;
        }
        self.inner.shared.close("closed by us");
    }

    /// Host this session was opened to (empty for [`Director::from_stream`]).
    pub fn host(&self) -> &str {
        &self.inner.host
    }

    /// Port this session was opened to.
    pub fn port(&self) -> u16 {
        self.inner.port
    }

    /// Negotiated TLS version and cipher, for display (for example `TLSv1.3 TLS_AES_256_GCM_SHA384`).
    pub fn tls_info(&self) -> &str {
        &self.inner.tls
    }

    /// The default reply timeout of this connection.
    pub fn call_timeout(&self) -> Duration {
        self.inner.call_timeout
    }

    /// How long nothing at all has arrived on this connection (counted from the connect
    /// when nothing has arrived yet). With events on, the Director sends `OnAlive` about
    /// every 5 s, so a long silence means the link is dead even if the socket looks open.
    pub fn idle(&self) -> Duration {
        let s = &self.inner.shared;
        let last = Duration::from_millis(s.last_rx_ms.load(Ordering::Relaxed));
        s.started.elapsed().saturating_sub(last)
    }

    /// How long this connection has been open.
    pub fn age(&self) -> Duration {
        self.inner.shared.started.elapsed()
    }

    /// Check that the Director still answers: one `Ping` with its own short time limit.
    /// `Ok(true)` when the reply came, `Ok(false)` when it did not come in time (the
    /// connection is then closed, so everything waiting on it fails fast and a session
    /// can reconnect), `Err` when the connection was already gone.
    pub async fn check_alive(&self, timeout: Duration) -> Result<bool> {
        let opts = RequestOptions {
            timeout: Some(timeout),
            ..RequestOptions::default()
        };
        match self.call_with("Ping", &[], &opts).await {
            Ok(_) => Ok(true),
            Err(Error::Timeout { .. }) => {
                self.inner.shared.close("the Director stopped answering");
                let _ = self.inner.out.send(Outgoing::Shutdown);
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    /// Looks after the connection for as long as it is open, and returns why it ended. When nothing has arrived for `quiet`
    /// it asks with a `Ping`, so a controller that sends nothing by itself is not taken for a dead one. When nothing at all
    /// has come for `lost`, also no answer, the line is dead although nobody closed it: it is closed here. A call that takes
    /// long is left alone, as the question waits for its turn like every other. A change that was given up on may still be
    /// what the controller works on, so then it is waited for longer: twice `lost`, a minute at the most.
    pub async fn watch(&self, quiet: Duration, lost: Duration) -> String {
        let work = async {
            loop {
                let left = quiet.saturating_sub(self.idle());
                if !left.is_zero() {
                    tokio::time::sleep(left.max(Duration::from_millis(5))).await;
                    continue;
                }
                let opts = RequestOptions { timeout: Some((lost.saturating_sub(quiet) / 3).max(Duration::from_millis(20))), ..RequestOptions::default() };
                match self.call_with(FENCE, &[], &opts).await {
                    Err(Error::Timeout { .. }) if self.idle() >= lost && !self.still_at_work((lost * 2).min(STALE_GRACE)) => {
                        self.inner.shared.close(&format!("the controller has not answered for {} seconds", self.idle().as_secs()));
                        let _ = self.inner.out.send(Outgoing::Shutdown);
                        return;
                    }
                    Ok(_) | Err(Error::Timeout { .. }) => {}
                    // It is gone, or the answer was none: not more often than this.
                    Err(_) => tokio::time::sleep(quiet).await,
                }
            }
        };
        tokio::select! { _ = work => self.closed().await, why = self.closed() => why }
    }

    /// A change that nobody waits for any more has no answer yet, and its time was over less than `late` ago.
    fn still_at_work(&self, late: Duration) -> bool {
        self.inner.shared.pending.lock().unwrap().iter().any(|p| p.changes && p.tx.is_closed() && Instant::now() < p.deadline + late)
    }

    /// When a call was last given up, in milliseconds of this connection. Two answers that differ: one was given up in between.
    pub fn gave_up(&self) -> u64 {
        self.inner.shared.gave_up_ms.load(Ordering::Relaxed)
    }

    /// How many calls wait for their turn.
    pub fn waiting(&self) -> usize {
        self.inner.line.len()
    }

    /// Traffic counters.
    pub fn stats(&self) -> Stats {
        let c = &self.inner.shared.counters;
        Stats {
            requests: c.requests.load(Ordering::Relaxed),
            replies: c.replies.load(Ordering::Relaxed),
            events: c.events.load(Ordering::Relaxed),
            bytes_out: c.bytes_out.load(Ordering::Relaxed),
            bytes_in: c.bytes_in.load(Ordering::Relaxed),
            bad_documents: c.bad_documents.load(Ordering::Relaxed),
            orphan_replies: c.orphan_replies.load(Ordering::Relaxed),
        }
    }
}
