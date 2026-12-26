//! A session that stays up: reconnect, keepalive, one event stream across reconnects, and
//! a cache for the heavy reads.
//!
//! A [`Director`] is one connection and ends when the connection ends. A [`Session`] owns
//! "the connection to that controller": it opens it, switches events on, watches that the
//! Director is still answering, and opens a new one when it drops. Callers ask the session
//! for the current [`Director`] before each piece of work and never keep one for long.
//!
//! ```no_run
//! use c4_core::session::{Connector, Scope, Session, SessionOptions};
//! use c4_core::{Identity, DIRECTOR_PORT};
//! use std::time::Duration;
//!
//! # async fn demo() -> c4_core::Result<()> {
//! let identity = Identity::from_env()?;
//! let session = Session::start(
//!     Connector::local("192.0.2.10", DIRECTOR_PORT, &identity, Default::default()),
//!     SessionOptions::default(),
//! );
//! let mut events = session.events();                 // survives reconnects
//! let items = session.items().await?;                // read once, reused, dropped on item events
//! let d = session.director().await?;                 // the live connection, for anything else
//! let vars = session
//!     .cached(Scope::Variables, "user", Duration::from_secs(10), |d| async move { d.get_variables(true).await?.check() })
//!     .await?;
//! # let _ = (items, d, vars, events.recv().await);
//! session.close().await;
//! # Ok(()) }
//! ```
//!
//! How it decides the link is dead: with events on, the Director sends `OnAlive` about
//! every 5 s. When nothing at all has arrived for `keepalive` (default 20 s) the session
//! sends one `Ping`; if that is not answered within `keepalive_timeout` the connection is
//! closed and a new one is opened. Retries wait 1, 2, 5, 10, 20, 30, then 60 s.

use crate::catalog::{event_kind, EventKind};
use crate::director::{ConnectOptions, Director, Identity};
use crate::error::{Error, Result};
use crate::response::{Event, Response};
use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, watch, Notify};

/// The future a [`Connector`] returns.
pub type ConnectFuture = Pin<Box<dyn Future<Output = Result<Director>> + Send>>;

/// Knows how to open a new connection to one controller: on the LAN, or through a tunnel.
#[derive(Clone)]
pub struct Connector {
    label: Arc<str>,
    connect: Arc<dyn Fn() -> ConnectFuture + Send + Sync>,
}

impl std::fmt::Debug for Connector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Connector({})", self.label)
    }
}

impl Connector {
    /// A connector from a closure that opens a new [`Director`] each time it is called.
    pub fn new<F, Fut>(label: &str, f: F) -> Connector
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Director>> + Send + 'static,
    {
        Connector {
            label: label.into(),
            connect: Arc::new(move || Box::pin(f())),
        }
    }

    /// TLS straight to `host:port` with the client certificate.
    pub fn local(host: &str, port: u16, identity: &Identity, opts: ConnectOptions) -> Connector {
        let (h, id) = (host.to_string(), identity.clone());
        Connector::new(&format!("{host}:{port}"), move || {
            let (h, id, o) = (h.clone(), id.clone(), opts.clone());
            async move { Director::connect_with(&h, port, &id, o).await }
        })
    }

    /// What this connector reaches, for display.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Open one connection.
    pub async fn connect(&self) -> Result<Director> {
        (self.connect)().await
    }
}

/// Knobs for a [`Session`].
#[derive(Debug, Clone)]
pub struct SessionOptions {
    /// Switch the event push on after every connect. Default true. Without it there is no
    /// `OnAlive`, so the keepalive pings on every quiet interval instead.
    pub events: bool,
    /// Silence after which the link is checked with a `Ping`. Default 20 s.
    pub keepalive: Duration,
    /// How long that `Ping` may take. Default 10 s.
    pub keepalive_timeout: Duration,
    /// Waits between connection attempts; the last one repeats. Default 1, 2, 5, 10, 20,
    /// 30, 60 s.
    pub backoff: Vec<Duration>,
    /// Longest wait of [`Session::director`] for a connection being opened. Default 40 s.
    pub wait: Duration,
    /// How many events a slow subscriber may fall behind. Default 2048.
    pub event_capacity: usize,
    /// How long one read of the item tree is reused by [`Session::items`]. Default 15 s.
    pub items_ttl: Duration,
}

impl Default for SessionOptions {
    fn default() -> Self {
        SessionOptions {
            events: true,
            keepalive: Duration::from_secs(20),
            keepalive_timeout: Duration::from_secs(10),
            backoff: [1, 2, 5, 10, 20, 30, 60].into_iter().map(Duration::from_secs).collect(),
            wait: Duration::from_secs(40),
            event_capacity: 2048,
            items_ttl: Duration::from_secs(15),
        }
    }
}

/// Where a session is.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SessionState {
    /// Opening a connection (`attempt` counts from 1 after the last good connection).
    Connecting {
        /// Which attempt this is.
        attempt: u32,
    },
    /// Connected and usable.
    Connected,
    /// The last attempt failed or the connection dropped; waiting to try again.
    Waiting {
        /// Which attempt comes next.
        attempt: u32,
        /// How long until it.
        retry_in_ms: u64,
        /// Why the last connection failed or ended, in plain words.
        error: String,
    },
    /// Closed for good by [`Session::close`].
    Closed,
}

/// What a cached value depends on. Events of the matching kind drop it; so does every
/// reconnect and every project-wide event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// The item tree.
    Items,
    /// Variables (dropped on every variable event, value changes included).
    Variables,
    /// Programming.
    Programming,
    /// Connections between devices.
    Bindings,
    /// Network addresses.
    Network,
    /// Nothing but time, a reconnect, or a project-wide event.
    Other,
}

impl Scope {
    const ALL: [Scope; 6] = [
        Scope::Items,
        Scope::Variables,
        Scope::Programming,
        Scope::Bindings,
        Scope::Network,
        Scope::Other,
    ];

    fn index(self) -> usize {
        Scope::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    fn dropped_by(self, kind: EventKind) -> bool {
        match (self, kind) {
            (_, EventKind::Project) => true,
            (Scope::Items, EventKind::Items) => true,
            (Scope::Variables, EventKind::Variables) => true,
            (Scope::Programming, EventKind::Programming) => true,
            // A connection can appear or vanish with the item that carries it.
            (Scope::Bindings, EventKind::Bindings | EventKind::Items) => true,
            (Scope::Network, EventKind::Network) => true,
            _ => false,
        }
    }
}

struct Entry {
    value: Arc<dyn Any + Send + Sync>,
    stored: Instant,
}

/// Counters of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub struct SessionStats {
    /// Connections opened so far.
    pub connects: u64,
    /// Connection attempts that failed.
    pub failures: u64,
    /// Events delivered.
    pub events: u64,
    /// Events lost because the session's own reader fell behind.
    pub lagged: u64,
    /// Keepalive pings sent.
    pub pings: u64,
    /// Cache hits.
    pub cache_hits: u64,
    /// Cache misses (a read was made).
    pub cache_misses: u64,
}

#[derive(Default)]
struct Counters {
    connects: AtomicU64,
    failures: AtomicU64,
    events: AtomicU64,
    lagged: AtomicU64,
    pings: AtomicU64,
    cache_hits: AtomicU64,
    cache_misses: AtomicU64,
}

struct Inner {
    connector: Connector,
    opts: SessionOptions,
    current: Mutex<Option<Director>>,
    state: watch::Sender<SessionState>,
    events: broadcast::Sender<Event>,
    cache: Mutex<HashMap<(Scope, String), Entry>>,
    flights: Mutex<HashMap<(Scope, String), Arc<tokio::sync::Mutex<()>>>>,
    /// Counts connections; a value read on an older connection is not stored.
    generation: AtomicU64,
    /// Counts invalidations per scope so a read that raced with an event is not stored.
    epochs: [AtomicU64; 6],
    shutdown: Notify,
    kick: Notify,
    counters: Counters,
}

/// A connection to one controller that is kept up. Cheap to clone; every clone is the same
/// session. See the [module docs](self).
#[derive(Clone)]
pub struct Session {
    inner: Arc<Inner>,
    _guard: Arc<Guard>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("to", &self.inner.connector.label())
            .field("state", &*self.inner.state.borrow())
            .finish()
    }
}

impl Session {
    /// Start a session: the first connection is opened right away, in the background.
    /// Must be called inside a tokio runtime.
    pub fn start(connector: Connector, opts: SessionOptions) -> Session {
        let (state, _) = watch::channel(SessionState::Connecting { attempt: 1 });
        let (events, _) = broadcast::channel(opts.event_capacity.max(1));
        let inner = Arc::new(Inner {
            connector,
            opts,
            current: Mutex::new(None),
            state,
            events,
            cache: Mutex::new(HashMap::new()),
            flights: Mutex::new(HashMap::new()),
            generation: AtomicU64::new(0),
            epochs: Default::default(),
            shutdown: Notify::new(),
            kick: Notify::new(),
            counters: Counters::default(),
        });
        tokio::spawn(supervise(inner.clone()));
        // Dropping the last Session clone ends the supervisor and closes the connection.
        Session {
            _guard: Arc::new(Guard(inner.clone())),
            inner,
        }
    }

    /// The live connection. Waits while one is being opened (up to `wait`); fails at once
    /// with the reason when the last attempt failed and the session is waiting to retry.
    pub async fn director(&self) -> Result<Director> {
        let mut rx = self.inner.state.subscribe();
        let deadline = tokio::time::Instant::now() + self.inner.opts.wait;
        loop {
            let state = rx.borrow_and_update().clone();
            match state {
                SessionState::Connected => {
                    if let Some(d) = self.inner.current.lock().unwrap().clone().filter(Director::is_connected) {
                        return Ok(d);
                    }
                }
                SessionState::Waiting { error, .. } => return Err(Error::Closed(error)),
                SessionState::Closed => return Err(Error::Closed("the session is closed".to_string())),
                SessionState::Connecting { .. } => {}
            }
            match tokio::time::timeout_at(deadline, rx.changed()).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => return Err(Error::Closed("the session ended".to_string())),
                Err(_) => {
                    return Err(Error::Timeout {
                        method: "connect".to_string(),
                    })
                }
            }
        }
    }

    /// The live connection if there is one right now, without waiting.
    pub fn try_director(&self) -> Option<Director> {
        self.inner.current.lock().unwrap().clone().filter(Director::is_connected)
    }

    /// One call on the live connection, with a fault turned into an error.
    pub async fn call(&self, method: &str, params: &[crate::Param]) -> Result<Response> {
        self.director().await?.call(method, params).await?.check()
    }

    /// Director events. The stream continues across reconnects; a subscriber that falls
    /// more than `event_capacity` behind gets a `Lagged` error and should read again what
    /// it shows.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.inner.events.subscribe()
    }

    /// Where the session is, now and as it changes.
    pub fn state(&self) -> watch::Receiver<SessionState> {
        self.inner.state.subscribe()
    }

    /// Where the session is now.
    pub fn current_state(&self) -> SessionState {
        self.inner.state.borrow().clone()
    }

    /// True while connected.
    pub fn is_connected(&self) -> bool {
        matches!(*self.inner.state.borrow(), SessionState::Connected) && self.try_director().is_some()
    }

    /// What this session connects to, for display.
    pub fn label(&self) -> &str {
        self.inner.connector.label()
    }

    /// Counters.
    pub fn stats(&self) -> SessionStats {
        let c = &self.inner.counters;
        SessionStats {
            connects: c.connects.load(Ordering::Relaxed),
            failures: c.failures.load(Ordering::Relaxed),
            events: c.events.load(Ordering::Relaxed),
            lagged: c.lagged.load(Ordering::Relaxed),
            pings: c.pings.load(Ordering::Relaxed),
            cache_hits: c.cache_hits.load(Ordering::Relaxed),
            cache_misses: c.cache_misses.load(Ordering::Relaxed),
        }
    }

    /// Stop waiting and try to connect now (after the user pressed "Reconnect"), or drop
    /// the current connection and open a new one.
    pub fn reconnect_now(&self) {
        if let Some(d) = self.inner.current.lock().unwrap().take() {
            tokio::spawn(async move { d.close().await });
        }
        self.inner.kick.notify_one();
    }

    /// Close the session for good. The connection is closed and nothing reconnects.
    pub async fn close(&self) {
        self.inner.state.send_replace(SessionState::Closed);
        self.inner.shutdown.notify_one();
        let d = self.inner.current.lock().unwrap().take();
        if let Some(d) = d {
            d.close().await;
        }
        self.inner.cache.lock().unwrap().clear();
    }

    // ------------------------------------------------------------------ cache

    /// A value that is expensive to read, read at most once per `ttl`.
    ///
    /// `fetch` gets the live [`Director`] and is only run when nothing fresh is stored.
    /// Callers that arrive while a read is running wait for that one read. An error is
    /// returned and not stored. The stored value is dropped by events of its [`Scope`],
    /// by a reconnect, and by [`Session::invalidate`].
    pub async fn cached<T, F, Fut>(&self, scope: Scope, key: &str, ttl: Duration, fetch: F) -> Result<Arc<T>>
    where
        T: Send + Sync + 'static,
        F: FnOnce(Director) -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        let k = (scope, key.to_string());
        if let Some(v) = self.lookup::<T>(&k, ttl) {
            self.inner.counters.cache_hits.fetch_add(1, Ordering::Relaxed);
            return Ok(v);
        }
        let flight = self
            .inner
            .flights
            .lock()
            .unwrap()
            .entry(k.clone())
            .or_default()
            .clone();
        let _turn = flight.lock().await;
        if let Some(v) = self.lookup::<T>(&k, ttl) {
            self.inner.counters.cache_hits.fetch_add(1, Ordering::Relaxed);
            return Ok(v);
        }
        self.inner.counters.cache_misses.fetch_add(1, Ordering::Relaxed);
        let director = self.director().await?;
        let slot = &self.inner.epochs[scope.index()];
        let (generation, epoch) = (self.inner.generation.load(Ordering::SeqCst), slot.load(Ordering::SeqCst));
        let value = Arc::new(fetch(director).await?);
        // Do not keep a value that an event or a reconnect made stale while it was read.
        if generation == self.inner.generation.load(Ordering::SeqCst) && epoch == slot.load(Ordering::SeqCst) {
            self.inner.cache.lock().unwrap().insert(
                k,
                Entry {
                    value: value.clone(),
                    stored: Instant::now(),
                },
            );
        }
        Ok(value)
    }

    fn lookup<T: Send + Sync + 'static>(&self, k: &(Scope, String), ttl: Duration) -> Option<Arc<T>> {
        let cache = self.inner.cache.lock().unwrap();
        let e = cache.get(k)?;
        if e.stored.elapsed() > ttl {
            return None;
        }
        e.value.clone().downcast::<T>().ok()
    }

    /// Drop every stored value of a scope (after your own write, before the read-back).
    pub fn invalidate(&self, scope: Scope) {
        self.inner.epochs[scope.index()].fetch_add(1, Ordering::SeqCst);
        self.inner.cache.lock().unwrap().retain(|(s, _), _| *s != scope);
    }

    /// Drop one stored value.
    pub fn invalidate_key(&self, scope: Scope, key: &str) {
        self.inner.epochs[scope.index()].fetch_add(1, Ordering::SeqCst);
        self.inner.cache.lock().unwrap().remove(&(scope, key.to_string()));
    }

    /// Drop everything stored.
    pub fn invalidate_all(&self) {
        self.inner.bump_all();
        self.inner.cache.lock().unwrap().clear();
    }

    /// The project item tree as Composer loads it (`GetItems` with Composer's filter,
    /// megabytes on a real project): read at most once per `items_ttl`, and again after
    /// any item event.
    pub async fn items(&self) -> Result<Arc<Response>> {
        self.cached(Scope::Items, "composer", self.inner.opts.items_ttl, |d| async move {
            d.get_items_composer().await?.check()
        })
        .await
    }

    /// The item tree read now (for the read-back after a write); the result is stored.
    pub async fn items_fresh(&self) -> Result<Arc<Response>> {
        self.invalidate_key(Scope::Items, "composer");
        self.items().await
    }

    /// The full item tree with `<state>` blobs (unfiltered `GetItems`): what the agent
    /// and program decoders need. Larger than [`Session::items`]; cached the same way.
    pub async fn items_full(&self) -> Result<Arc<Response>> {
        self.cached(Scope::Items, "full", self.inner.opts.items_ttl, |d| async move {
            d.get_items(None).await?.check()
        })
        .await
    }

    /// All variables (`GetVariables`), reused for `ttl` and dropped on any variable event.
    pub async fn variables(&self, ttl: Duration) -> Result<Arc<Response>> {
        self.cached(Scope::Variables, "all", ttl, |d| async move { d.get_variables(false).await?.check() })
            .await
    }

    /// All programming (`GetAllCodeItems`), reused for `ttl` and dropped on any
    /// programming event.
    pub async fn code_items(&self, ttl: Duration) -> Result<Arc<Response>> {
        self.cached(Scope::Programming, "all", ttl, |d| async move { d.get_code_items().await?.check() })
            .await
    }

    /// All connections in one reply (`GetBindings`), reused for `ttl` and dropped on any
    /// binding or item event.
    pub async fn bindings(&self, ttl: Duration) -> Result<Arc<Response>> {
        self.cached(Scope::Bindings, "all", ttl, |d| async move { d.get_bindings().await?.check() })
            .await
    }
}

impl Inner {
    fn bump_all(&self) {
        for e in &self.epochs {
            e.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn on_event(&self, ev: Event) {
        let kind = event_kind(&ev.name);
        let hit: Vec<Scope> = Scope::ALL.iter().copied().filter(|s| s.dropped_by(kind)).collect();
        if !hit.is_empty() {
            for s in &hit {
                self.epochs[s.index()].fetch_add(1, Ordering::SeqCst);
            }
            self.cache.lock().unwrap().retain(|(scope, _), _| !hit.contains(scope));
        }
        self.counters.events.fetch_add(1, Ordering::Relaxed);
        let _ = self.events.send(ev);
    }

    fn set_state(&self, s: SessionState) -> bool {
        // Never leave Closed.
        let mut changed = false;
        self.state.send_if_modified(|cur| {
            if *cur == SessionState::Closed || *cur == s {
                false
            } else {
                *cur = s.clone();
                changed = true;
                true
            }
        });
        changed
    }

    fn closed(&self) -> bool {
        *self.state.borrow() == SessionState::Closed
    }
}

enum Ended {
    Dropped(String),
    Shutdown,
}

/// Ends the session when the last [`Session`] clone is dropped.
struct Guard(Arc<Inner>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.state.send_replace(SessionState::Closed);
        self.0.shutdown.notify_one();
    }
}

async fn supervise(inner: Arc<Inner>) {
    let mut attempt: u32 = 1;
    loop {
        if inner.closed() {
            break;
        }
        inner.set_state(SessionState::Connecting { attempt });
        let opened: Result<(Director, broadcast::Receiver<Event>)> = async {
            let d = inner.connector.connect().await?;
            let rx = d.events(); // subscribe before the push is switched on
            if inner.opts.events {
                d.enable_events().await?.check()?;
            }
            Ok((d, rx))
        }
        .await;
        let error = match opened {
            Ok((director, rx)) => {
                if inner.closed() {
                    director.close().await;
                    break;
                }
                inner.generation.fetch_add(1, Ordering::SeqCst);
                inner.cache.lock().unwrap().clear();
                *inner.current.lock().unwrap() = Some(director.clone());
                inner.counters.connects.fetch_add(1, Ordering::Relaxed);
                inner.set_state(SessionState::Connected);
                attempt = 1;
                let ended = pump(&inner, &director, rx).await;
                *inner.current.lock().unwrap() = None;
                inner.cache.lock().unwrap().clear();
                match ended {
                    Ended::Shutdown => {
                        director.close().await;
                        break;
                    }
                    Ended::Dropped(reason) => {
                        // Make sure the old socket is really gone before a new one opens.
                        director.close().await;
                        reason
                    }
                }
            }
            Err(e) => {
                inner.counters.failures.fetch_add(1, Ordering::Relaxed);
                e.to_string()
            }
        };
        if inner.closed() {
            break;
        }
        let backoff = &inner.opts.backoff;
        let delay = backoff
            .get((attempt as usize).saturating_sub(1).min(backoff.len().saturating_sub(1)))
            .copied()
            .unwrap_or(Duration::from_secs(5));
        inner.set_state(SessionState::Waiting {
            attempt: attempt + 1,
            retry_in_ms: delay.as_millis() as u64,
            error,
        });
        attempt = attempt.saturating_add(1);
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            _ = inner.kick.notified() => {}
            _ = inner.shutdown.notified() => break,
        }
    }
    let last = inner.current.lock().unwrap().take();
    if let Some(d) = last {
        d.close().await;
    }
}

/// Forward events and watch the link until the connection ends.
async fn pump(inner: &Arc<Inner>, director: &Director, mut rx: broadcast::Receiver<Event>) -> Ended {
    let opts = &inner.opts;
    let step = (opts.keepalive / 4).clamp(Duration::from_millis(50), Duration::from_secs(5));
    let mut tick = tokio::time::interval(step);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_ping = Instant::now();
    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(ev) => inner.on_event(ev),
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    // Events were lost: nothing cached can be trusted.
                    inner.counters.lagged.fetch_add(n, Ordering::Relaxed);
                    inner.bump_all();
                    inner.cache.lock().unwrap().clear();
                }
                Err(broadcast::error::RecvError::Closed) => {
                    return Ended::Dropped(director.closed().await);
                }
            },
            reason = director.closed() => return Ended::Dropped(reason),
            _ = inner.shutdown.notified() => return Ended::Shutdown,
            _ = inner.kick.notified() => return Ended::Dropped("reconnect requested".to_string()),
            _ = tick.tick() => {
                // Quiet for too long: ask once. The ping queues behind a call in flight (a
                // slow, large read is not silence: its bytes reset the idle time).
                if director.idle() >= opts.keepalive && last_ping.elapsed() >= opts.keepalive {
                    last_ping = Instant::now();
                    inner.counters.pings.fetch_add(1, Ordering::Relaxed);
                    match director.check_alive(opts.keepalive_timeout).await {
                        Ok(true) => {}
                        Ok(false) => return Ended::Dropped("the Director stopped answering".to_string()),
                        Err(e) => return Ended::Dropped(e.to_string()),
                    }
                }
            }
        }
    }
}
