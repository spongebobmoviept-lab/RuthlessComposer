//! The reconnecting session against the scripted Director: reconnect, keepalive, one event
//! stream across connections, the cache and what drops it.

mod common;

use c4_core::session::{Connector, Scope, Session, SessionOptions, SessionState};
use c4_core::{ConnectOptions, Director, Error, FrameBuffer};
use common::{method_of, Reply};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// One scripted connection: a Director on a pipe, plus handles to push events and to cut it.
struct Link {
    push: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
    cut: Arc<tokio::sync::Notify>,
    sent: Arc<Mutex<Vec<String>>>,
}

#[derive(Clone, Default)]
struct World {
    links: Arc<Mutex<Vec<Arc<Link>>>>,
    attempts: Arc<AtomicUsize>,
    refuse: Arc<AtomicBool>,
    /// When set, nothing is answered (a dead link that still looks open).
    mute: Arc<AtomicBool>,
    items_reads: Arc<AtomicUsize>,
}

impl World {
    fn connector(&self) -> Connector {
        let w = self.clone();
        Connector::new("scripted", move || {
            let w = w.clone();
            async move {
                w.attempts.fetch_add(1, Ordering::SeqCst);
                if w.refuse.load(Ordering::SeqCst) {
                    return Err(Error::Closed("connection refused".to_string()));
                }
                let (client, server) = tokio::io::duplex(1 << 20);
                let (push, mut push_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
                let cut = Arc::new(tokio::sync::Notify::new());
                let sent = Arc::new(Mutex::new(Vec::new()));
                let link = Arc::new(Link { push, cut: cut.clone(), sent: sent.clone() });
                w.links.lock().unwrap().push(link);
                let (mute, reads) = (w.mute.clone(), w.items_reads.clone());
                tokio::spawn(async move {
                    let (mut rd, mut wr) = tokio::io::split(server);
                    let mut frames = FrameBuffer::new();
                    let mut buf = vec![0u8; 65536];
                    loop {
                        tokio::select! {
                            _ = cut.notified() => { let _ = wr.shutdown().await; return; }
                            n = rd.read(&mut buf) => {
                                let n = match n { Ok(0) | Err(_) => return, Ok(n) => n };
                                frames.push(&buf[..n]);
                                while let Some(doc) = frames.next_frame() {
                                    let text = String::from_utf8(doc).unwrap();
                                    let m = method_of(&text);
                                    sent.lock().unwrap().push(m.clone());
                                    if mute.load(Ordering::SeqCst) { continue; }
                                    if m == "GetItems" { reads.fetch_add(1, Ordering::SeqCst); }
                                    let reply = match common::echo(&text) { Reply::Send(s) => s, _ => continue };
                                    let mut b = reply.into_bytes(); b.push(0);
                                    if wr.write_all(&b).await.is_err() { return; }
                                }
                            }
                            Some(bytes) = push_rx.recv() => { if wr.write_all(&bytes).await.is_err() { return; } }
                        }
                    }
                });
                Ok(Director::from_stream(
                    client,
                    ConnectOptions { call_timeout: Duration::from_millis(400), ..ConnectOptions::default() },
                ))
            }
        })
    }

    fn link(&self, i: usize) -> Arc<Link> {
        self.links.lock().unwrap()[i].clone()
    }

    fn event(&self, i: usize, name: &str) {
        let doc = format!("<c4soap name=\"{name}\" async=\"1\"><param name=\"iditem\" type=\"ulong\">31</param></c4soap>\0");
        self.link(i).push.send(doc.into_bytes()).unwrap();
    }
}

fn fast() -> SessionOptions {
    SessionOptions {
        keepalive: Duration::from_millis(200),
        keepalive_timeout: Duration::from_millis(150),
        backoff: vec![Duration::from_millis(30), Duration::from_millis(60)],
        wait: Duration::from_secs(3),
        ..SessionOptions::default()
    }
}

async fn until<F: Fn() -> bool>(what: &str, f: F) {
    for _ in 0..400 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for: {what}");
}

#[tokio::test]
async fn connects_enables_events_and_reconnects_with_one_event_stream() {
    let w = World::default();
    let s = Session::start(w.connector(), fast());
    let mut events = s.events();
    let d = s.director().await.unwrap();
    assert!(s.is_connected());
    assert_eq!(w.link(0).sent.lock().unwrap().first().map(String::as_str), Some("EnableEvents"));
    w.event(0, "OnItemAdded");
    assert_eq!(events.recv().await.unwrap().name, "OnItemAdded");

    // The Director goes away: the old handle fails, the session opens a new connection,
    // events are switched on again and the same receiver keeps working.
    w.link(0).cut.notify_one();
    until("second connection", || w.links.lock().unwrap().len() == 2 && s.is_connected()).await;
    assert!(!d.is_connected());
    let d2 = s.director().await.unwrap();
    d2.ping().await.unwrap();
    assert_eq!(w.link(1).sent.lock().unwrap().first().map(String::as_str), Some("EnableEvents"));
    w.event(1, "OnVariableChanged");
    assert_eq!(events.recv().await.unwrap().name, "OnVariableChanged");
    assert_eq!(s.stats().connects, 2);
    s.close().await;
    assert_eq!(s.current_state(), SessionState::Closed);
    assert!(s.director().await.is_err());
}

#[tokio::test]
async fn a_failed_attempt_reports_why_and_retries_with_backoff() {
    let w = World::default();
    w.refuse.store(true, Ordering::SeqCst);
    let s = Session::start(w.connector(), fast());
    until("first failure", || matches!(s.current_state(), SessionState::Waiting { .. })).await;
    match s.director().await {
        Err(Error::Closed(m)) => assert!(m.contains("connection refused"), "{m}"),
        other => panic!("expected the reason, got {other:?}"),
    }
    until("several attempts", || w.attempts.load(Ordering::SeqCst) >= 3).await;
    w.refuse.store(false, Ordering::SeqCst);
    until("connected", || s.is_connected()).await;
    assert!(s.stats().failures >= 3);
    s.director().await.unwrap().ping().await.unwrap();
}

#[tokio::test]
async fn a_silent_link_is_pinged_then_replaced() {
    let w = World::default();
    let s = Session::start(w.connector(), fast());
    s.director().await.unwrap();
    // Quiet but alive: the ping is answered and the connection stays.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(w.links.lock().unwrap().len(), 1);
    assert!(s.stats().pings >= 1);
    assert!(w.link(0).sent.lock().unwrap().iter().any(|m| m == "Ping"));
    // Dead but open: the ping gets no answer, so the session opens a new connection.
    w.mute.store(true, Ordering::SeqCst);
    until("replacement attempt", || w.links.lock().unwrap().len() >= 2).await;
    w.mute.store(false, Ordering::SeqCst);
    until("connected again", || s.is_connected()).await;
    s.director().await.unwrap().ping().await.unwrap();
}

#[tokio::test]
async fn heavy_reads_are_cached_shared_and_dropped_by_the_right_events() {
    let w = World::default();
    let s = Session::start(w.connector(), fast());
    s.director().await.unwrap();
    // Ten callers at once: one read.
    let reads = futures(&s, 10).await;
    assert!(reads.iter().all(|r| Arc::ptr_eq(r, &reads[0])));
    assert_eq!(w.items_reads.load(Ordering::SeqCst), 1);
    // An unrelated event keeps it; an item event drops it.
    w.event(0, "OnVariableChanged");
    w.event(0, "OnDataToUI");
    until("events seen", || s.stats().events >= 2).await;
    s.items().await.unwrap();
    assert_eq!(w.items_reads.load(Ordering::SeqCst), 1);
    w.event(0, "OnItemNameChanged");
    until("item event seen", || s.stats().events >= 3).await;
    s.items().await.unwrap();
    assert_eq!(w.items_reads.load(Ordering::SeqCst), 2);
    // A read-back is always a new read, and a reconnect empties the cache.
    s.items_fresh().await.unwrap();
    assert_eq!(w.items_reads.load(Ordering::SeqCst), 3);
    w.link(0).cut.notify_one();
    until("reconnected", || w.links.lock().unwrap().len() == 2 && s.is_connected()).await;
    s.items().await.unwrap();
    assert_eq!(w.items_reads.load(Ordering::SeqCst), 4);
    // An error is not stored, and a typed value comes back as its own type.
    let e = s.cached(Scope::Other, "x", Duration::from_secs(60), |_| async { Err::<u8, _>(Error::Invalid("no".into())) }).await;
    assert!(e.is_err());
    let v = s.cached(Scope::Other, "x", Duration::from_secs(60), |_| async { Ok(7u8) }).await.unwrap();
    assert_eq!(*v, 7);
    let again = s.cached(Scope::Other, "x", Duration::from_secs(60), |_| async { Ok(9u8) }).await.unwrap();
    assert_eq!(*again, 7);
    assert!(s.stats().cache_hits >= 10);
}

async fn futures(s: &Session, n: usize) -> Vec<Arc<c4_core::Response>> {
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..n {
        let s = s.clone();
        set.spawn(async move { s.items().await.unwrap() });
    }
    let mut out = Vec::new();
    while let Some(r) = set.join_next().await {
        out.push(r.unwrap());
    }
    out
}

#[tokio::test]
async fn dropping_the_last_handle_closes_the_connection() {
    let w = World::default();
    let s = Session::start(w.connector(), fast());
    let d = s.director().await.unwrap();
    let clone = s.clone();
    drop(s);
    assert!(d.is_connected(), "a clone keeps the session up");
    drop(clone);
    until("connection closed", || !d.is_connected()).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(w.attempts.load(Ordering::SeqCst), 1, "nothing reconnects after the last handle is gone");
}
