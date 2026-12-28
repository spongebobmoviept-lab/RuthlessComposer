//! The shared context: one Director session, caches, the event hub.

use crate::access::{Ai, AiAccess, AiClient};
use crate::account::Account;
use crate::changes::Changes;
use crate::error::{AreaError, AreaResult};
use crate::systems::{Route, System, Systems};
use crate::undo::History;
use c4_core::cloud::Remote;
use c4_core::guard::{self, Practice};
use c4_core::line::{self, Reader, Urgency};
use c4_core::xml::Element;
use c4_core::{decode, ControllerRest, Director, Event, Identity, Mark, Param, Response, Tree, DIRECTOR_PORT};
use serde::Serialize;
use serde_json::{json, Value};
use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, watch};

/// Which Director to talk to and with which client certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Host name or address.
    pub host: String,
    /// Port (5021 unless told otherwise).
    pub port: u16,
    /// Paths of the client certificate and key. The files are read by c4-core at connect
    /// time; their contents never pass through here.
    pub identity: Identity,
}

/// Settings for a [`Ctx`].
#[derive(Debug, Clone)]
pub struct CtxConfig {
    /// The Director to use until someone picks another one. `None`: wait for `connect`.
    pub target: Option<Target>,
    /// The client certificate to use for a `connect` that brings none of its own.
    pub default_identity: Option<Identity>,
    /// Open the session on the first call that needs it. Default true.
    pub auto_connect: bool,
    /// When the session drops, try again in the background. Default true.
    pub reconnect: bool,
    /// How long one `GetItems` reply is reused, when no event of the Director ends it before. Default 60 s.
    pub items_ttl: Duration,
    /// Folder an area may keep its own files in (each in a sub-folder named after its key).
    pub data_dir: PathBuf,
}

impl Default for CtxConfig {
    fn default() -> Self {
        CtxConfig {
            target: None,
            default_identity: None,
            auto_connect: true,
            reconnect: true,
            items_ttl: Duration::from_secs(60),
            data_dir: default_data_dir(),
        }
    }
}

fn default_data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("C4D_DATA_DIR") {
        return PathBuf::from(d);
    }
    c4_core::place::data().join("c4d")
}

impl CtxConfig {
    /// Read the settings from the environment: `C4_HOST`, `C4_PORT` (default 5021), `C4_CERT`,
    /// `C4_KEY`, `C4D_ITEMS_TTL_MS`, `C4D_DATA_DIR`.
    pub fn from_env() -> CtxConfig {
        let mut cfg = CtxConfig::default();
        let get = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        if let (Some(cert), Some(key)) = (get("C4_CERT"), get("C4_KEY")) {
            cfg.default_identity = Some(Identity::new(cert, key));
        }
        if let (Some(host), Some(identity)) = (get("C4_HOST"), cfg.default_identity.clone()) {
            let port = get("C4_PORT").and_then(|p| p.parse().ok()).unwrap_or(DIRECTOR_PORT);
            cfg.target = Some(Target { host, port, identity });
        }
        if let Some(ms) = get("C4D_ITEMS_TTL_MS").and_then(|v| v.parse().ok()) {
            cfg.items_ttl = Duration::from_millis(ms);
        }
        cfg
    }
}

/// Where the session stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnState {
    /// No session.
    Disconnected,
    /// A connect is in progress.
    Connecting,
    /// The session is up.
    Connected,
}

/// One message on the hub that feeds `GET /ws`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HubMessage {
    /// `"event"` (from the Director), `"status"` (the session changed) or `"area"` (sent by
    /// an area with [`Ctx::emit`]).
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// Event name (`OnVariableChanged`), `"status"`, or `<area>.<name>`.
    pub name: String,
    /// Event params, the status object, or whatever the area sent.
    pub data: Value,
    /// Milliseconds since 1970.
    pub ts: u64,
}

/// The project item tree, decoded once and shared by everyone until it expires.
#[derive(Debug)]
pub struct Items {
    /// The `GetItems` reply as received (Composer's filter). Use it when you need a field
    /// the decoders do not carry.
    pub response: Response,
    /// One row per project item, in project order.
    pub flat: Vec<decode::Item>,
    /// The same items as a tree with typed ids.
    pub tree: Vec<decode::ItemNode>,
    /// When it was read from the Director.
    pub fetched_at: SystemTime,
    /// The moment it was asked for, and the connection that knows what happened since.
    asked: Mutex<Mark>,
    of: Arc<Tree>,
}

impl Items {
    /// Items from a file, or from anything else that is not the project on the controller.
    pub fn of_file(response: Response, flat: Vec<decode::Item>, tree: Vec<decode::ItemNode>) -> Items {
        Items { response, flat, tree, fetched_at: SystemTime::now(), asked: Mutex::default(), of: Arc::default() }
    }

    fn from_response(response: Response, asked: Mark, of: Arc<Tree>) -> Items {
        // The drivers say which of their settings are passwords: those are never written down.
        c4_core::redact::learn(&response.root);
        Items {
            flat: decode::items_flat(&response.root),
            tree: decode::item_tree(&response.root),
            fetched_at: SystemTime::now(),
            asked: Mutex::new(asked),
            of,
            response,
        }
    }

    /// Is it still the tree of now, as far as we know: no change of ours since that can have touched it, and nothing the
    /// controller told that it does not have?
    fn is_now(&self) -> bool {
        let mut asked = self.asked.lock().unwrap();
        let now = self.of.mark();
        if !self.of.same_since(*asked, |id| self.by_id(id).map(|n| n.name.clone())) {
            return false;
        }
        // What was looked at is not looked at again. The changes are still counted from when it was asked for.
        *asked = asked.seen(now);
        true
    }

    /// Does it still say which items there are, where they stand and what they are called?
    fn is_named(&self) -> bool {
        self.of.same_names_since(*self.asked.lock().unwrap(), |id| self.by_id(id).map(|n| n.name.clone()))
    }

    /// The same as [`Items::is_now`], and nothing at all was changed by us since. Only where the controller tells what others change.
    fn is_sure(&self) -> bool {
        self.of.tells() && self.of.no_writes_since(*self.asked.lock().unwrap()) && self.is_now()
    }

    /// Every item, depth-first in project order.
    pub fn all(&self) -> Vec<&decode::ItemNode> {
        self.tree.iter().flat_map(|n| n.walk()).collect()
    }

    /// One item by id.
    pub fn by_id(&self, id: i64) -> Option<&decode::ItemNode> {
        self.tree.iter().find_map(|n| n.find(id))
    }

    /// Every item of one type (`c4_core::item_type::ROOM`, ...).
    pub fn of_type(&self, item_type: i64) -> Vec<&decode::ItemNode> {
        self.all().into_iter().filter(|n| n.item_type == item_type).collect()
    }

    /// Every room.
    pub fn rooms(&self) -> Vec<&decode::ItemNode> {
        self.of_type(c4_core::item_type::ROOM)
    }

    /// The item and its ancestors, outermost first (`[project, site, building, floor, room]`).
    pub fn path(&self, id: i64) -> Vec<&decode::ItemNode> {
        let mut out = Vec::new();
        let mut cur = self.by_id(id);
        while let Some(n) = cur {
            out.push(n);
            if out.len() > 64 {
                break;
            }
            cur = if n.parent > 0 { self.by_id(n.parent) } else { None };
        }
        out.reverse();
        out
    }

    /// The raw `<item>` element of one project item, with everything the Director sent
    /// (`itemdata`, `state`, ...).
    pub fn element(&self, id: i64) -> Option<&Element> {
        let want = id.to_string();
        self.response
            .root
            .iter("item")
            .find(|e| e.child_text("id").map(str::trim) == Some(want.as_str()))
    }

    /// Number of project items.
    pub fn len(&self) -> usize {
        self.flat.len()
    }

    /// True when the project has no items.
    pub fn is_empty(&self) -> bool {
        self.flat.is_empty()
    }
}

type Held = Option<(Instant, Arc<dyn Any + Send + Sync>)>;
#[derive(Default)]
struct Place {
    held: tokio::sync::Mutex<Held>,
    /// Who reads it now. Somebody who needs it sooner makes that one hurry.
    who: Mutex<Option<Reader>>,
}
type Slot = Arc<Place>;

struct State {
    target: Option<Target>,
    /// The tunnel, when the target is a remote system.
    remote: Option<Remote>,
    /// Whose project the undo history belongs to.
    undo_of: Option<String>,
    default_identity: Option<Identity>,
    /// The user wants a session (false after an explicit disconnect).
    wanted: bool,
    conn: ConnState,
    error: Option<String>,
    since: Option<SystemTime>,
    info: Option<Value>,
    tls: Option<String>,
    /// Counts connect attempts; a pump only cleans up after its own session.
    generation: u64,
    /// Counts explicit connect/disconnect requests; a background reconnect stops when it moves.
    epoch: u64,
    last_failure: Option<(Instant, AreaError)>,
    /// The version of the open system, when it is newer than this program knows and nobody allowed changes there yet.
    untested: Option<String>,
}

struct Inner {
    cfg: CtxConfig,
    state: Mutex<State>,
    current: RwLock<Option<Director>>,
    connect_lock: tokio::sync::Mutex<()>,
    director_events: broadcast::Sender<Event>,
    hub: broadcast::Sender<Arc<HubMessage>>,
    cache: Mutex<HashMap<String, Slot>>,
    started: Instant,
    account: Account,
    systems: Systems,
    ai: Ai,
    changes: Changes,
    undo: History,
    /// Sessions with a generation up to this value must let go of their connection.
    retired: watch::Sender<u64>,
}

/// The shared context. Cheap to clone; every clone is the same context.
///
/// A clone made for a practice run ([`Ctx::practice`]) shares everything, but the sessions it hands
/// out stop at the first change.
#[derive(Clone)]
pub struct Ctx(Arc<Inner>, Option<Arc<Practice>>);

impl std::fmt::Debug for Ctx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.0.state.lock().unwrap();
        f.debug_struct("Ctx")
            .field("state", &s.conn)
            .field("wanted", &s.wanted)
            .finish()
    }
}

const ITEMS_KEY: &str = "ctx:items";

/// What areas keep of the project for seconds or minutes ([`Ctx::cached`]), by the first letters
/// of the key. What is not here does not come from the project (driver files, pictures, pages of
/// makers) and stays.
const KEPT: &[&str] = &[
    "programming:", "find:", "connections:", "agents:", "media:", "navigator:", "system:code", "system:variables",
    "system:menu:", "drivers:items", "tools:items", "mcp:",
];
/// Director events after which these lists are old.
const CHANGED: &[&str] = &[
    "OnItemAdded", "OnItemRemoved", "OnItemMoved", "OnItemNameChanged", "OnProject", "OnDriver", "OnEvent",
    "OnVariableAdded", "OnVariableRemoved", "OnVariableRenamed", "OnUserVariable", "OnBinding",
    "OnNetworkBindingAdded", "OnNetworkBindingRemoved", "OnNetworkBindingAddressChanged", "OnMediaDevice", "OnMediaInfo",
];
/// Lists that take long to read, each with the only events that make it old.
const LONG: &[(&str, &[&str])] = &[
    ("programming:code", &["OnItemRemoved", "OnProject"]),
    ("programming:decl", &["OnItemAdded", "OnItemRemoved", "OnEvent", "OnDriver", "OnProject"]),
    // What stays good of it when a device comes or goes.
    ("programming:told", &["OnEvent", "OnDriver", "OnProject"]),
    ("programming:setups", &["OnItemAdded", "OnItemRemoved", "OnBindingAdded", "OnBindingRemoved", "OnDriver", "OnProject"]),
    ("drivers:items", &["OnItemAdded", "OnItemRemoved", "OnDriver", "OnProject"]),
    ("tools:items", &["OnItemAdded", "OnItemRemoved", "OnEvent", "OnDriver", "OnProject"]),
];

/// Is the kept list `key` old after this Director event?
fn old_after(key: &str, event: &str) -> bool {
    let events = LONG.iter().find(|(k, _)| key.starts_with(k)).map_or(CHANGED, |(_, e)| *e);
    KEPT.iter().any(|k| key.starts_with(k)) && events.iter().any(|e| event.starts_with(e))
}
/// Is the kept list `key` old after a change made by the area `by`? An area keeps its own lists right.
fn old_by(key: &str, by: &str) -> bool {
    let own = !by.is_empty() && key.split(':').next() == Some(by);
    KEPT.iter().any(|k| key.starts_with(k)) && !own && !LONG.iter().any(|(k, _)| key.starts_with(k))
}
/// After a failed connect, calls in this window get the same error at once instead of each
/// waiting for its own timeout.
const FAILURE_COOLDOWN: Duration = Duration::from_secs(3);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Where the dealer certificate and its key are kept, the same folder the file picker uses:
/// `COMPOSER_CONFIG` when it is set, else the program's settings folder.
fn dealer_folder() -> std::path::PathBuf {
    std::env::var_os("COMPOSER_CONFIG")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(c4_core::cloud::config_dir)
}

impl Ctx {
    /// A context with these settings. Nothing is connected until the first call that needs it.
    pub fn new(cfg: CtxConfig) -> Ctx {
        Ctx::with_account(cfg, Account::default())
    }

    /// The same with an account of your own making (tests).
    pub fn with_account(cfg: CtxConfig, account: Account) -> Ctx {
        let (director_events, _) = broadcast::channel(2048);
        let (hub, _) = broadcast::channel(2048);
        let state = State {
            wanted: cfg.auto_connect && cfg.target.is_some(),
            default_identity: cfg
                .default_identity
                .clone()
                .or_else(|| cfg.target.as_ref().map(|t| t.identity.clone()))
                .or_else(|| {
                    c4_core::cloud::enroll::stored_pair(&dealer_folder()).map(|(c, k)| Identity::new(c, k))
                }),
            target: cfg.target.clone(),
            remote: None,
            undo_of: None,
            conn: ConnState::Disconnected,
            error: None,
            since: None,
            info: None,
            tls: None,
            generation: 0,
            epoch: 0,
            last_failure: None,
            untested: None,
        };
        Ctx(
            Arc::new(Inner {
                account,
                systems: Systems::new(cfg.data_dir.clone()),
                ai: Ai::new(cfg.data_dir.clone()),
                changes: Changes::default(),
                undo: History::default(),
                cfg,
                state: Mutex::new(state),
                current: RwLock::new(None),
                connect_lock: tokio::sync::Mutex::new(()),
                director_events,
                hub,
                cache: Mutex::new(HashMap::new()),
                started: Instant::now(),
                retired: watch::channel(0).0,
            }),
            None,
        )
    }

    /// A context configured from the environment (see [`CtxConfig::from_env`]).
    pub fn from_env() -> Ctx {
        Ctx::new(CtxConfig::from_env())
    }

    // ---------------------------------------------------------------- session

    /// The connection as it stands: never makes one.
    pub fn live(&self) -> Option<Director> {
        self.0
            .current
            .read()
            .unwrap()
            .as_ref()
            .filter(|d| d.is_connected())
            .cloned()
    }

    /// The shared session. Connects on first use and again after a drop. Every caller gets
    /// a clone of the same connection; calls are sent one at a time, what is needed soonest first
    /// ([`read_as`](crate::read_as)).
    ///
    /// Fails with `not_connected` when no Director is set or the user disconnected.
    pub async fn director(&self) -> AreaResult<Director> {
        let d = match self.live() {
            Some(d) => d,
            None => self.ensure_connected().await?,
        };
        Ok(match &self.1 {
            Some(run) => d.practice(run.clone()),
            None => d,
        })
    }

    /// A clone for a practice run: reads work, the first change stops and is written down in `run`.
    pub fn practice(&self, run: Arc<Practice>) -> Ctx {
        Ctx(self.0.clone(), Some(run))
    }

    /// True in a practice run.
    pub fn is_practice(&self) -> bool {
        self.1.is_some()
    }

    /// Call this before a change that does not go through [`Ctx::director`] or [`Ctx::rest`]
    /// (another connection of your own): it refuses on a look-only system and stops a practice run.
    pub fn before_change(&self, call: &str, what: &str) -> AreaResult<()> {
        if let Some(run) = &self.1 {
            run.stop(call, c4_core::redact::text(what));
            return Err(c4_core::Error::Practice { call: call.to_string() }.into());
        }
        if self.is_read_only() {
            return Err(self.look_only_why());
        }
        Ok(())
    }

    /// The controller's own HTTPS service (driver files), local or through the tunnel, with the
    /// certificate of this session.
    pub async fn rest(&self) -> AreaResult<ControllerRest> {
        let (target, remote) = {
            let s = self.0.state.lock().unwrap();
            (s.target.clone(), s.remote.clone())
        };
        if let Some(r) = remote {
            return Ok(r.rest().await?.practice(self.1.clone()));
        }
        let t =
            target.ok_or_else(|| AreaError::not_connected("No Director is set. Pick one on the connect screen."))?;
        Ok(ControllerRest::new(&t.host, &t.identity).practice(self.1.clone()))
    }

    /// Host, port and certificate of the session that is open or wanted. (`config().target` is
    /// only what the program was started with.)
    pub fn target(&self) -> Option<Target> {
        self.0.state.lock().unwrap().target.clone()
    }

    /// Call a Director method on the shared session and turn a fault into an error.
    ///
    /// A reply without a fault is still not proof that a write happened: read it back.
    pub async fn call(&self, method: &str, params: &[Param]) -> AreaResult<Response> {
        Ok(self.director().await?.call(method, params).await?.check()?)
    }

    /// How a command is sent to this item: `SendToDevice`, or `SendToDeviceAsync` for a room. OS 3 runs a command to a
    /// room twice when it is sent the first way (mute goes on and off again), OS 4 once either way; both proven. A
    /// question (`GET_...`) needs its answer and is always sent the first way.
    pub async fn way_to_send(&self, id: i64, command: &str) -> &'static str {
        let is_room = |i: Arc<Items>| i.by_id(id).map(|n| n.item_type == c4_core::item_type::ROOM);
        let room = if command.starts_with("GET_") {
            false
        } else {
            // What an item is does not change: a button does not wait for the project to be read again.
            match self.items_known().and_then(is_room) {
                Some(room) => room,
                None => self.items().await.ok().and_then(is_room).unwrap_or(false),
            }
        };
        if room { "SendToDeviceAsync" } else { "SendToDevice" }
    }
    /// A driver command to a device, a room or an agent. `params_xml`: zero or more `cmd_param` strings.
    pub async fn command(&self, id: i64, command: &str, params_xml: &str) -> AreaResult<Response> {
        let d = self.director().await?;
        Ok(match self.way_to_send(id, command).await {
            "SendToDevice" => d.send_to_device(id, command, params_xml).await?,
            _ => d.send_to_device_async(id, command, params_xml).await?,
        })
    }

    async fn ensure_connected(&self) -> AreaResult<Director> {
        let _turn = self.0.connect_lock.lock().await;
        if let Some(d) = self.live() {
            return Ok(d);
        }
        let (target, remote, generation) = {
            let mut s = self.0.state.lock().unwrap();
            if !s.wanted {
                return Err(AreaError::not_connected("Not connected to a Director."));
            }
            let Some(target) = s.target.clone() else {
                return Err(AreaError::not_connected(
                    "No Director is set. Pick one on the connect screen.",
                ));
            };
            if let Some((at, err)) = &s.last_failure {
                if at.elapsed() < FAILURE_COOLDOWN {
                    return Err(err.clone());
                }
            }
            s.conn = ConnState::Connecting;
            s.generation += 1;
            (target, s.remote.clone(), s.generation)
        };
        self.emit_status();
        tracing::info!(host = %target.host, port = target.port, "connecting to the Director");
        match open(&target, remote.as_ref()).await {
            Ok((director, rx, info)) => {
                let uuid = info["uuid"].as_str().unwrap_or("").to_string();
                let system = System {
                    uuid: uuid.clone(),
                    host: target.host.clone(),
                    port: target.port,
                    route: if remote.is_some() { Route::Remote } else { Route::Local },
                    name: info["name"].as_str().unwrap_or("").to_string(),
                    version: info["version"].as_str().map(str::to_string),
                    last_seen_ms: 0,
                    read_only: false,
                    allowed: None,
                };
                if let Err(e) = self.0.systems.seen(system) {
                    tracing::warn!("the list of known systems could not be written: {}", e.message);
                }
                // Before anyone gets this session.
                let untested = info["version"].as_str().filter(|v| crate::tested::is_new(v) && !self.0.systems.is_allowed(&uuid, &target.host, v)).map(str::to_string);
                let read_only = untested.is_some() || self.0.systems.is_read_only(&uuid, &target.host);
                director.set_read_only(read_only);
                guard::set_host_read_only(&target.host, read_only);
                self.0.changes.reset();
                // Every way another project gets on the controller ends in one call of this connection.
                let (undo, weak) = (self.0.undo.clone(), Arc::downgrade(&self.0));
                director.on_replaced(move || {
                    undo.clear();
                    if let Some(me) = weak.upgrade() {
                        me.cache.lock().unwrap().clear();
                    }
                });
                *self.0.current.write().unwrap() = Some(director.clone());
                {
                    let mut s = self.0.state.lock().unwrap();
                    s.conn = ConnState::Connected;
                    s.error = None;
                    s.since = Some(SystemTime::now());
                    s.info = Some(info);
                    s.untested = untested;
                    s.tls = Some(director.tls_info().to_string());
                    s.last_failure = None;
                    // Undo steps name ids of the project they were made in.
                    let project = if uuid.is_empty() { target.host.clone() } else { uuid };
                    if s.undo_of.as_ref().is_some_and(|old| *old != project) {
                        self.0.undo.clear();
                    }
                    s.undo_of = Some(project);
                }
                // No cache clearing here: it is emptied whenever a session ends, and the read
                // that triggered this connect is already waiting on its own cache slot.
                tracing::info!(tls = director.tls_info(), "connected");
                self.emit_status();
                self.spawn_pump(director.clone(), rx, generation);
                Ok(director)
            }
            Err(e) => {
                let err: AreaError = e.into();
                tracing::warn!(error = %err.message, "connect failed");
                {
                    let mut s = self.0.state.lock().unwrap();
                    s.conn = ConnState::Disconnected;
                    s.error = Some(err.message.clone());
                    s.since = None;
                    s.last_failure = Some((Instant::now(), err.clone()));
                }
                self.emit_status();
                Err(err)
            }
        }
    }

    fn spawn_pump(&self, director: Director, mut rx: broadcast::Receiver<Event>, generation: u64) {
        let ctx = self.clone();
        let mut retired = self.0.retired.subscribe();
        tokio::spawn(async move {
            let reason = {
                let ended = director.watch(QUIET, LOST);
                tokio::pin!(ended);
                loop {
                    tokio::select! {
                        ev = rx.recv() => match ev {
                            Ok(ev) => ctx.on_event(ev),
                            Err(broadcast::error::RecvError::Lagged(n)) => {
                                tracing::warn!(missed = n, "event pump fell behind");
                                ctx.clear_cache();
                            }
                            Err(broadcast::error::RecvError::Closed) => break "event stream ended".to_string(),
                        },
                        reason = &mut ended => break reason,
                        gone = retired.wait_for(|g| *g >= generation) => {
                            let _ = gone;
                            break "closed by us".to_string();
                        }
                    }
                }
            };
            // Letting go of the last clone closes the socket.
            drop(rx);
            drop(director);
            ctx.on_closed(generation, reason);
        });
    }

    fn on_event(&self, ev: Event) {
        let name = ev.name.as_str();
        tracing::debug!(
            event = name,
            id = ev.param_i64("iditem").or(ev.device_id()),
            "director event"
        );
        self.0.changes.event(&ev);
        // The item tree is not in here: the connection itself knows which of these make it old (`Items::is_now`).
        self.0.cache.lock().unwrap().retain(|k, _| !old_after(k, name));
        let mut body = ev.to_json();
        let data = body.get_mut("params").map(Value::take).unwrap_or(Value::Null);
        let _ = self.0.hub.send(Arc::new(HubMessage {
            kind: "event",
            name: ev.name.clone(),
            data,
            ts: now_ms(),
        }));
        let _ = self.0.director_events.send(ev);
    }

    fn on_closed(&self, generation: u64, reason: String) {
        let (retry, epoch) = {
            let mut s = self.0.state.lock().unwrap();
            if s.generation != generation {
                return; // a newer session (or an explicit disconnect) took over
            }
            s.conn = ConnState::Disconnected;
            s.since = None;
            s.tls = None;
            if s.wanted {
                s.error = Some(format!("Connection lost: {reason}"));
            }
            (s.wanted && self.0.cfg.reconnect, s.epoch)
        };
        tracing::warn!(%reason, "Director session ended");
        {
            let mut cur = self.0.current.write().unwrap();
            if cur.as_ref().is_some_and(|d| !d.is_connected()) {
                *cur = None;
            }
        }
        self.clear_cache();
        self.emit_status();
        if retry {
            let ctx = self.clone();
            tokio::spawn(async move {
                const DELAYS: [u64; 7] = [1, 2, 5, 10, 20, 30, 60];
                for attempt in 0.. {
                    tokio::time::sleep(Duration::from_secs(DELAYS[attempt.min(DELAYS.len() - 1)])).await;
                    {
                        let s = ctx.0.state.lock().unwrap();
                        if !s.wanted || s.epoch != epoch {
                            return;
                        }
                    }
                    if ctx.live().is_some() || ctx.ensure_connected().await.is_ok() {
                        return;
                    }
                }
            });
        }
    }

    /// Open a session to this Director (closing the current one first). `identity: None`
    /// uses the configured client certificate. Returns [`Ctx::status`].
    pub async fn connect(&self, host: &str, port: Option<u16>, identity: Option<Identity>) -> AreaResult<Value> {
        let host = host.trim();
        if host.is_empty() {
            return Err(AreaError::bad_request("A host name or address is needed."));
        }
        if identity.is_none() {
            self.ensure_identity().await?;
        }
        let identity = self.identity_or(identity)?;
        self.open_target(host, port.unwrap_or(DIRECTOR_PORT), identity, None)
            .await
    }

    /// Open a session to a remote system of the signed-in account, by its controller id.
    pub async fn connect_remote(&self, common_name: &str, identity: Option<Identity>) -> AreaResult<Value> {
        let common_name = common_name.trim();
        if identity.is_none() {
            self.ensure_identity().await?;
        }
        let identity = self.identity_or(identity)?;
        let remote = self.0.account.remote(common_name).await?;
        self.open_target(common_name, DIRECTOR_PORT, identity, Some(remote))
            .await
    }

    fn identity_or(&self, identity: Option<Identity>) -> AreaResult<Identity> {
        identity
            .or_else(|| self.0.state.lock().unwrap().default_identity.clone())
            .ok_or_else(|| {
                AreaError::bad_request("No client certificate is set. Choose the certificate and key files first.")
            })
    }

    /// The client certificate for connections that bring none of their own. The files must exist;
    /// they are read when connecting.
    pub fn set_identity(&self, identity: Identity) -> AreaResult<()> {
        for (what, p) in [("certificate", &identity.cert_path), ("key", &identity.key_path)] {
            if !p.is_file() {
                return Err(AreaError::bad_request(format!(
                    "There is no {what} file at that place."
                )));
            }
        }
        self.0.state.lock().unwrap().default_identity = Some(identity);
        Ok(())
    }

    /// Make sure there is a client certificate to connect with. The one in hand is kept while it is
    /// still good; otherwise a good pair kept in the settings folder is taken (no files to choose),
    /// and failing that one is fetched from Control4 with the sign-in kept on this computer, reusing
    /// this computer's identity so no extra Composer Pro license is taken. Only when none of these
    /// works is an error returned, saying what the person has to do.
    pub async fn ensure_identity(&self) -> AreaResult<()> {
        if let Some(id) = self.0.state.lock().unwrap().default_identity.clone() {
            if c4_core::cloud::enroll::usable(&id.cert_path, &id.key_path) {
                return Ok(());
            }
        }
        let folder = dealer_folder();
        if let Some((cert, key)) = c4_core::cloud::enroll::stored_pair(&folder) {
            return self.set_identity(Identity::new(cert, key));
        }
        let (cert, key) = self.0.account.dealer_cert(&folder).await?;
        self.set_identity(Identity::new(cert, key))
    }

    async fn open_target(
        &self,
        host: &str,
        port: u16,
        identity: Identity,
        remote: Option<Remote>,
    ) -> AreaResult<Value> {
        self.0.systems.opens(host);
        self.teardown(true).await;
        let old = {
            let mut s = self.0.state.lock().unwrap();
            s.target = Some(Target {
                host: host.to_string(),
                port,
                identity,
            });
            s.wanted = true;
            s.last_failure = None;
            std::mem::replace(&mut s.remote, remote)
        };
        if let Some(r) = old {
            r.close().await;
        }
        self.ensure_connected().await?;
        Ok(self.status())
    }

    /// Connect to the configured Director again (after a disconnect or a failure).
    pub async fn reconnect(&self) -> AreaResult<Value> {
        {
            let mut s = self.0.state.lock().unwrap();
            if s.target.is_none() {
                return Err(AreaError::not_connected(
                    "No Director is set. Pick one on the connect screen.",
                ));
            }
            s.wanted = true;
            s.epoch += 1;
            s.last_failure = None;
        }
        self.ensure_connected().await?;
        Ok(self.status())
    }

    /// Close the session and stay disconnected until `connect` or `reconnect`.
    pub async fn disconnect(&self) -> Value {
        self.teardown(false).await;
        self.emit_status();
        self.status()
    }

    async fn teardown(&self, keep_wanted: bool) {
        let _turn = self.0.connect_lock.lock().await;
        let retire = {
            let mut s = self.0.state.lock().unwrap();
            s.wanted = keep_wanted && s.wanted;
            s.epoch += 1;
            let retire = s.generation;
            s.generation += 1;
            s.conn = ConnState::Disconnected;
            s.error = None;
            s.info = None;
            s.tls = None;
            s.since = None;
            s.last_failure = None;
            retire
        };
        // The session ends by closing the socket, the way the verified Python client and a
        // stopped program end it. `Director::close` is not used here: it first sends a TLS
        // shutdown, and that way of ending a session with events switched on is the one
        // thing this crate did right before the lab Director stopped answering once
        // (2026-12-23; cause not established). Closing the socket is the proven path.
        let old = self.0.current.write().unwrap().take();
        self.0.retired.send_replace(retire);
        drop(old);
        self.clear_cache();
    }

    /// True when the session is up right now.
    pub fn is_connected(&self) -> bool {
        self.live().is_some()
    }

    /// The session as JSON, for the status bar and the connect screen:
    /// `{ state, configured, wanted, host, port, tls, since_ms, director: { name, uuid,
    /// version }, silent_ms, error, stats, uptime_ms }`. Never contains certificate paths or contents.
    pub fn status(&self) -> Value {
        let live = self.live();
        let s = self.0.state.lock().unwrap();
        let state = match (&live, s.conn) {
            (Some(_), _) => ConnState::Connected,
            (None, ConnState::Connected) => ConnState::Disconnected,
            (None, other) => other,
        };
        json!({
            "state": state,
            "configured": s.target.is_some(),
            "has_identity": s.default_identity.is_some(),
            "wanted": s.wanted,
            "host": s.target.as_ref().map(|t| t.host.clone()),
            "port": s.target.as_ref().map(|t| t.port),
            "route": if s.remote.is_some() { Route::Remote } else { Route::Local },
            "read_only": live.as_ref().is_some_and(|d| d.is_read_only()),
            // Asked for by an AI, for this connection: it is over with the next one, and nobody marked the system.
            "look_only_now": live.is_some() && self.0.systems.is_only_now(),
            // Look only because this version of the controller was never tried: until a person allows changes.
            "untested": if live.is_some() { s.untested.as_deref().map(crate::tested::short) } else { None },
            "tls": if live.is_some() { s.tls.clone() } else { None },
            "since_ms": s.since.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64),
            "director": if live.is_some() { s.info.clone() } else { None },
            // For so long nothing has come from it at all. A controller gives a sign of life about every five seconds.
            "silent_ms": live.as_ref().map(|d| d.idle().as_millis() as u64),
            "error": s.error.clone(),
            "stats": live.as_ref().map(|d| d.stats()),
            "uptime_ms": self.0.started.elapsed().as_millis() as u64,
        })
    }

    fn emit_status(&self) {
        let _ = self.0.hub.send(Arc::new(HubMessage {
            kind: "status",
            name: "status".to_string(),
            data: self.status(),
            ts: now_ms(),
        }));
    }

    // ---------------------------------------------------------------- what the whole program shares

    /// True when the open system is marked look only.
    pub fn is_read_only(&self) -> bool {
        self.live().is_some_and(|d| d.is_read_only())
    }

    /// Why nothing can be changed now: a version nobody tested, or the mark of a person.
    pub fn look_only_why(&self) -> AreaError {
        match &self.0.state.lock().unwrap().untested { Some(v) => AreaError::untested(&crate::tested::short(v)), None => AreaError::read_only() }
    }

    /// Mark the open system look only, or lift that. Remembered for this system.
    pub fn set_read_only(&self, on: bool) -> AreaResult<()> {
        let d = self
            .live()
            .ok_or_else(|| AreaError::not_connected("Connect to the system first."))?;
        let (uuid, host) = {
            let s = self.0.state.lock().unwrap();
            let uuid = s
                .info
                .as_ref()
                .and_then(|i| i["uuid"].as_str())
                .unwrap_or("")
                .to_string();
            (uuid, s.target.as_ref().map(|t| t.host.clone()).unwrap_or_default())
        };
        if on {
            // Protect first, then remember.
            d.set_read_only(true);
            guard::set_host_read_only(&host, true);
            self.0.systems.mark(&uuid, &host, true)?;
        } else {
            let untested = self.0.state.lock().unwrap().untested.clone();
            if let Some(v) = &untested { self.0.systems.allow(&uuid, &host, v)? }
            self.0.systems.mark(&uuid, &host, false)?;
            self.0.state.lock().unwrap().untested = None;
            self.0.systems.only_now(None);
            d.set_read_only(false);
            guard::set_host_read_only(&host, false);
        }
        self.emit_status();
        Ok(())
    }

    /// Look only for as long as this connection is open, as an AI asks for it: nothing is remembered for the system.
    pub fn look_only_now(&self) -> AreaResult<()> {
        let d = self.live().ok_or_else(|| AreaError::not_connected("Connect to the system first."))?;
        if d.is_read_only() {
            return Ok(());
        }
        let host = self.target().map(|t| t.host).unwrap_or_default();
        d.set_read_only(true);
        guard::set_host_read_only(&host, true);
        self.0.systems.only_now(Some(&host));
        self.emit_status();
        Ok(())
    }

    /// The systems this computer knows.
    pub fn systems(&self) -> &Systems {
        &self.0.systems
    }

    /// The dealer account.
    pub fn account(&self) -> &Account {
        &self.0.account
    }

    /// What changed, from a marker on.
    pub fn changes(&self) -> &Changes {
        &self.0.changes
    }

    /// The one undo history.
    pub fn undo(&self) -> &History {
        &self.0.undo
    }

    /// What an AI may do.
    pub fn ai_access(&self) -> AiAccess {
        self.0.ai.access()
    }

    /// Change what an AI may do. Only for a person's own click: nothing an AI can call leads here.
    pub fn set_ai_access(&self, access: AiAccess) -> AreaResult<()> {
        self.0.ai.set(access, false)?;
        self.emit("session", "ai", json!({ "access": access }));
        Ok(())
    }

    /// The same, chosen by a person. "Look" then also binds a server that was started with `--allow-changes`.
    pub fn choose_ai_access(&self, access: AiAccess) -> AreaResult<()> {
        self.0.ai.set(access, true)?;
        self.emit("session", "ai", json!({ "access": access }));
        Ok(())
    }

    /// A person chose what an AI may do; it is not only the default.
    pub fn ai_access_chosen(&self) -> bool {
        self.0.ai.chosen()
    }

    /// Fix what an AI may do for this run, whatever was saved (a start option).
    pub fn force_ai_access(&self, access: AiAccess) {
        self.0.ai.force(access)
    }

    /// The AIs that are or were connected in this run, newest first.
    pub fn ai_clients(&self) -> Vec<AiClient> {
        self.0.ai.clients()
    }

    /// An AI connected. Returns its number for the calls below.
    pub fn ai_joined(&self, name: &str) -> u64 {
        let id = self.0.ai.joined(name);
        self.emit("session", "ai", json!({ "joined": id }));
        id
    }
    /// It said its name.
    pub fn ai_named(&self, id: u64, name: &str) {
        self.0.ai.named(id, name);
        self.emit("session", "ai", json!({ "named": id }));
    }
    /// It did something.
    pub fn ai_did(&self, id: u64, what: &str) {
        self.0.ai.did(id, what);
        self.emit("session", "ai", json!({ "did": id }));
    }
    /// It is gone.
    pub fn ai_left(&self, id: u64) {
        self.0.ai.left(id);
        self.emit("session", "ai", json!({ "left": id }));
    }

    // ---------------------------------------------------------------- events

    /// Director events as c4-core delivers them. The stream survives reconnects.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.0.director_events.subscribe()
    }

    /// Everything `/ws` sends: Director events, session changes, area messages.
    pub fn hub(&self) -> broadcast::Receiver<Arc<HubMessage>> {
        self.0.hub.subscribe()
    }

    /// Push a message of your own to every open UI (`type: "area"`, `name: "<area>.<name>"`).
    /// Use it for progress of a long job or to tell the UI that something it shows changed.
    pub fn emit(&self, area: &str, name: &str, data: Value) {
        let _ = self.0.hub.send(Arc::new(HubMessage {
            kind: "area",
            name: format!("{area}.{name}"),
            data,
            ts: now_ms(),
        }));
    }

    // ---------------------------------------------------------------- caches

    /// The project that is open, as a key for what is kept of it in memory: the controller, and how often its project was
    /// replaced since. The numbers of the one before mean something else.
    pub fn project_key(&self) -> String {
        let s = self.status();
        format!("{}#{}", s["director"]["uuid"].as_str().unwrap_or(""), self.undo().project())
    }

    /// The project item tree (Composer's `GetItems` filter). Read from the Director at most
    /// once per `items_ttl`, and again after a change of ours that can have touched it or an event of the
    /// controller that says something it does not have. Callers that arrive while a read is in flight wait for
    /// that one read.
    pub async fn items(&self) -> AreaResult<Arc<Items>> {
        self.items_if(Items::is_now).await
    }

    async fn items_if(&self, good: impl Fn(&Items) -> bool) -> AreaResult<Arc<Items>> {
        let ctx = self.clone();
        self.cached_if(ITEMS_KEY, self.0.cfg.items_ttl, good, || async move {
            let d = ctx.director().await?;
            let filter = [Param::number("filter", Director::ITEMS_FILTER_COMPOSER)];
            let (reply, asked) = d.call_marked("GetItems", &filter, &Default::default()).await?;
            Ok(Items::from_response(reply.check()?, asked, d.tree()))
        })
        .await
    }

    /// The tree for a page that only wants to know which items there are, where they stand and what they are called. The
    /// notice that the data of some item changed does not make it old: in a house that is lived in they come all the time.
    /// Never for a change: what else it holds of an item can be old.
    pub async fn items_named(&self) -> AreaResult<Arc<Items>> {
        self.items_if(Items::is_named).await
    }

    /// The tree for the middle of a change that is under way: the kept one while nothing can have touched it since, and
    /// the controller tells what others change. Else it is read now.
    pub async fn items_current(&self) -> AreaResult<Arc<Items>> {
        self.items_if(|i| i.of.tells() && i.is_now()).await
    }

    /// The tree for what is written down after a change: the kept one only when nothing at all was changed over this
    /// connection since it was asked for, and the controller told nothing new either. Else it is read now.
    pub async fn items_sure(&self) -> AreaResult<Arc<Items>> {
        self.items_if(Items::is_sure).await
    }

    /// The item tree, read from the Director now, whatever is known. For the check before an undo and the one after it.
    pub async fn items_fresh(&self) -> AreaResult<Arc<Items>> {
        self.invalidate_items();
        self.items().await
    }

    /// The item tree as it was last read, without asking and without waiting for anybody who is asking now. For what is on
    /// this computer and only looks nicer with a name from the project.
    pub fn items_known(&self) -> Option<Arc<Items>> {
        let slot = self.0.cache.lock().unwrap().get(ITEMS_KEY).cloned()?;
        let held = slot.held.try_lock().ok()?;
        held.as_ref().and_then(|(_, v)| v.clone().downcast::<Items>().ok())
    }

    /// Forget the cached item tree. Call it after any write that adds, removes, renames or
    /// moves an item (the Director's own item events do it too).
    pub fn invalidate_items(&self) {
        self.invalidate(ITEMS_KEY);
    }

    /// A cache for anything: returns the stored value for `key` while it is younger than
    /// `ttl`, otherwise runs `fetch` once (callers that arrive meanwhile wait for it) and
    /// stores the result. Errors are not stored. Prefix your keys with your area key
    /// (`"agents:scenes"`). Everything is dropped when the session changes.
    pub async fn cached<T, F, Fut>(&self, key: &str, ttl: Duration, fetch: F) -> AreaResult<Arc<T>>
    where
        T: Send + Sync + 'static,
        F: FnOnce() -> Fut,
        Fut: Future<Output = AreaResult<T>>,
    {
        self.cached_if(key, ttl, |_| true, fetch).await
    }

    /// The same for something that can say itself if it is still good.
    async fn cached_if<T, F, Fut>(&self, key: &str, ttl: Duration, good: impl Fn(&T) -> bool, fetch: F) -> AreaResult<Arc<T>>
    where
        T: Send + Sync + 'static,
        F: FnOnce() -> Fut,
        Fut: Future<Output = AreaResult<T>>,
    {
        let slot: Slot = self.0.cache.lock().unwrap().entry(key.to_string()).or_default().clone();
        let me = line::reader();
        let mut held = match slot.held.try_lock() {
            Ok(h) => h,
            Err(_) => {
                if let Some(who) = slot.who.lock().unwrap().as_ref() {
                    who.hurry(me.as_ref().map_or(Urgency::Looking, Reader::urgency));
                }
                slot.held.lock().await
            }
        };
        *slot.who.lock().unwrap() = me;
        if let Some((at, value)) = held.as_ref() {
            if at.elapsed() < ttl {
                if let Some(v) = value.clone().downcast::<T>().ok().filter(|v| good(v)) {
                    return Ok(v);
                }
            }
        }
        let value = Arc::new(fetch().await?);
        *held = Some((Instant::now(), value.clone()));
        Ok(value)
    }

    /// What [`Ctx::cached`] has for this key, when it has it and it is not older than `ttl`. Asks nobody and waits for nobody.
    pub fn kept<T: Send + Sync + 'static>(&self, key: &str, ttl: Duration) -> Option<Arc<T>> {
        let slot = self.0.cache.lock().unwrap().get(key).cloned()?;
        let held = slot.held.try_lock().ok()?;
        held.as_ref().filter(|(at, _)| at.elapsed() < ttl).and_then(|(_, v)| v.clone().downcast::<T>().ok())
    }

    /// Drop every cached value whose key starts with `prefix`.
    pub fn invalidate(&self, prefix: &str) {
        self.0.cache.lock().unwrap().retain(|k, _| !k.starts_with(prefix));
    }

    /// The same, but what starts with `keep` stays.
    pub fn invalidate_but(&self, prefix: &str, keep: &str) {
        self.0.cache.lock().unwrap().retain(|k, _| !k.starts_with(prefix) || k.starts_with(keep));
    }

    /// A change by an op of the area `by` is done (`""`: by something else). The other areas read
    /// again what they kept of the project: seen live, a new timer was not offered in scripts for
    /// half a minute, because the Director sends no event for it.
    pub fn wrote(&self, by: &str) {
        self.0.cache.lock().unwrap().retain(|k, _| !old_by(k, by));
    }

    fn clear_cache(&self) {
        self.0.cache.lock().unwrap().clear();
    }

    // ---------------------------------------------------------------- misc

    /// A folder for an area's own files: `<data dir>/<area>`, created if missing.
    pub fn data_dir(&self, area: &str) -> AreaResult<PathBuf> {
        let dir = self.0.cfg.data_dir.join(area);
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// The settings this context was made with.
    pub fn config(&self) -> &CtxConfig {
        &self.0.cfg
    }
}

/// A controller tells every 5 s that it is there. After so long without anything it is asked.
const QUIET: Duration = Duration::from_secs(8);
/// So long nothing came, and no answer either: the line is dead, and a new one is opened. A controller that is busy with
/// itself stands still for some seconds (5 seen after a delete in a big house), so this is much longer.
const LOST: Duration = Duration::from_secs(35);

async fn open(
    target: &Target,
    remote: Option<&Remote>,
) -> c4_core::Result<(Director, broadcast::Receiver<Event>, Value)> {
    let director = match remote {
        Some(r) => r.director(&target.identity, Default::default()).await?,
        None => Director::connect(&target.host, target.port, &target.identity).await?,
    };
    // Subscribe before switching the push on so the first event is not missed.
    let rx = director.events();
    match director.enable_events().await {
        Ok(r) if r.ok() => {}
        Ok(r) => tracing::warn!(fault = ?r.fault(), "EnableEvents was refused; no live updates"),
        Err(e) => return Err(e),
    }
    let info = decode::director_info(&director.director_info().await?.check()?.root);
    let versions = director
        .version_info()
        .await
        .map(|r| decode::versions(&r.root))
        .unwrap_or_default();
    let version = versions
        .iter()
        .find(|v| v.name.eq_ignore_ascii_case("director"))
        .or_else(|| versions.first())
        .map(|v| v.version.clone());
    Ok((
        director,
        rx,
        json!({ "name": info.name, "uuid": info.uuid, "version": version }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_kept_is_old_after_a_change() {
        // A new device brings its own actions and events; a renamed one does not.
        assert!(old_after("programming:decl", "OnItemAdded"));
        assert!(!old_after("programming:decl", "OnItemNameChanged"));
        // What the others declare stays as it was.
        assert!(!old_after("programming:told", "OnItemAdded") && old_after("programming:told", "OnDriver") && old_after("programming:told", "OnProject"));
        assert!(old_after("programming:vars", "OnUserVariableAdded"));
        assert!(old_after("programming:setups", "OnBindingRemoved"));
        // Values change all the time, and our own script edits keep the scripts right.
        assert!(!old_after("programming:vars", "OnVariableChanged"));
        assert!(!old_after("programming:code", "OnCodeItemAdded"));
        // What does not come from the project stays.
        assert!(!old_after("docs:index", "OnItemAdded"));
        assert!(!old_after("drivers:library", "OnItemAdded"));
    }

    #[tokio::test]
    async fn a_change_in_one_area_is_seen_by_the_others() {
        let ctx = Ctx::new(CtxConfig { data_dir: std::env::temp_dir().join("c4-ctx-kept"), ..CtxConfig::default() });
        let n = std::sync::atomic::AtomicUsize::new(0);
        let read = |key: &'static str| {
            let (ctx, n) = (ctx.clone(), &n);
            async move { *ctx.cached(key, Duration::from_secs(60), || async { Ok(n.fetch_add(1, std::sync::atomic::Ordering::SeqCst)) }).await.unwrap() }
        };
        let first = (read("programming:agents").await, read("programming:decl").await, read("agents:item:1").await);
        assert_eq!((read("programming:agents").await, read("programming:decl").await, read("agents:item:1").await), first);
        ctx.wrote("agents");
        assert_ne!(read("programming:agents").await, first.0, "a new timer has to be offered at once");
        assert_eq!(read("programming:decl").await, first.1, "what takes long goes by the events");
        assert_eq!(read("agents:item:1").await, first.2, "an area keeps its own lists right");
        ctx.wrote("");
        assert_ne!(read("agents:item:1").await, first.2);
    }

    #[tokio::test]
    async fn who_needs_it_sooner_makes_the_one_who_reads_it_hurry() {
        let ctx = Ctx::new(CtxConfig { data_dir: std::env::temp_dir().join("c4-ctx-hurry"), ..CtxConfig::default() });
        let back = Reader::new(Urgency::Background);
        let (go, wait) = tokio::sync::oneshot::channel::<()>();
        let slow = {
            let (ctx, back) = (ctx.clone(), back.clone());
            tokio::spawn(async move { line::read_as(&back, ctx.cached("find:x", Duration::from_secs(60), || async { let _ = wait.await; Ok(7) })).await.map(|v| *v) })
        };
        while ctx.0.cache.lock().unwrap().is_empty() { tokio::task::yield_now().await }
        // The page that shows it is opened now, and does not read it a second time.
        let page = { let ctx = ctx.clone(); tokio::spawn(async move { ctx.cached("find:x", Duration::from_secs(60), || async { Ok(8) }).await.map(|v| *v) }) };
        for _ in 0..1000 { if back.urgency() == Urgency::Looking { break } tokio::task::yield_now().await }
        assert_eq!(back.urgency(), Urgency::Looking);
        go.send(()).unwrap();
        assert_eq!((slow.await.unwrap().unwrap(), page.await.unwrap().unwrap()), (7, 7));
    }
}
