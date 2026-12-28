//! Whose turn it is. A Director answers one call after the other and says only the name of the call it answers, so one call
//! is under way at a time on a connection. What waits does not wait in the order it came: a command to a device goes first,
//! then what a person looks at, then reading in the background.
//!
//! Who reads says so with [`read_as`]:
//!
//! ```no_run
//! # async fn demo(d: c4_core::Director) {
//! use c4_core::line::{read_as, Reader, Urgency};
//! let page = Reader::new(Urgency::Looking);
//! let work = read_as(&page, async { d.get_items_composer().await });
//! // The page is left while it reads: `page.set(Urgency::Background)`, or drop `work`. What still waits for its turn is
//! // then never sent.
//! # let _ = work.await; }
//! ```

use std::future::Future;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

/// How soon it is needed. The first one goes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    /// Somebody pressed a button. A command to a device counts as this by itself.
    First,
    /// It is on the screen. What nobody said anything about counts as this.
    Looking,
    /// Nobody waits for it.
    Background,
}

/// Somebody who reads. Clones are the same one, so how much it hurries can be changed while it reads.
#[derive(Debug, Clone)]
pub struct Reader(Arc<AtomicU8>);

impl Reader {
    /// A reader that hurries this much.
    pub fn new(u: Urgency) -> Reader {
        Reader(Arc::new(AtomicU8::new(u as u8)))
    }
    /// From now on, also for what already waits.
    pub fn set(&self, u: Urgency) {
        self.0.store(u as u8, Ordering::Relaxed);
    }
    /// At least this much from now on.
    pub fn hurry(&self, u: Urgency) {
        self.0.fetch_min(u as u8, Ordering::Relaxed);
    }
    /// How much it hurries now.
    pub fn urgency(&self) -> Urgency {
        match self.0.load(Ordering::Relaxed) {
            0 => Urgency::First,
            1 => Urgency::Looking,
            _ => Urgency::Background,
        }
    }
}

tokio::task_local! { static WHO: Reader; }

/// Everything `work` asks a Director for counts as asked by `who`. A task it starts of its own does not.
pub async fn read_as<F: Future>(who: &Reader, work: F) -> F::Output {
    WHO.scope(who.clone(), work).await
}

/// `work` for a task of its own, still asked by who reads here. Without this the task is somebody new whom nobody knows, and
/// the background slips in between each two of its calls: a delete in a big house took 22 seconds, half of them for others.
pub fn carry<F: Future>(work: F) -> impl Future<Output = F::Output> {
    use tracing::Instrument;
    let who = reader();
    async move { match who { Some(w) => read_as(&w, work).await, None => work.await } }.instrument(tracing::Span::current())
}

/// Who reads here.
pub fn reader() -> Option<Reader> {
    WHO.try_with(Reader::clone).ok()
}

/// Nobody waits forever: after this long the background counts as looked at.
const LONG: Duration = Duration::from_secs(10);

/// So long the line stays free for somebody who just got an answer and asks the next thing at once. What a person does is
/// mostly a few calls one after the other, and without this one of the background slipped in between each two of them: undo
/// of one line of a script took 5 seconds instead of 0.3 (seen on a big house over a remote connection).
const NEXT_ONE: Duration = Duration::from_millis(15);

struct Waiting {
    who: Reader,
    since: Instant,
    go: oneshot::Sender<Turn>,
}

#[derive(Default)]
struct State {
    busy: bool,
    /// Kept free for who hurries at least this much, and which time that was.
    kept: Option<(Urgency, u64)>,
    times: u64,
    waiting: Vec<Waiting>,
}

/// The line in front of one connection.
#[derive(Default)]
pub(crate) struct Line(Mutex<State>);

/// The right to send now; whoever drops it lets the next one go.
pub(crate) struct Turn(Option<(Arc<Line>, Reader)>);

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some((line, who)) = self.0.take() {
            line.ended(who);
        }
    }
}

fn rank(w: &Waiting) -> Urgency {
    match w.who.urgency() {
        Urgency::Background if w.since.elapsed() > LONG => Urgency::Looking,
        u => u,
    }
}

impl Line {
    /// Waits for the turn. A caller that goes away while it waits is forgotten.
    pub(crate) async fn turn(self: &Arc<Line>, command: bool) -> Turn {
        let who = if command { None } else { reader() }
            .unwrap_or_else(|| Reader::new(if command { Urgency::First } else { Urgency::Looking }));
        let rx = {
            let mut s = self.0.lock().unwrap();
            if !s.busy || s.kept.is_some_and(|(u, _)| who.urgency() <= u) {
                (s.busy, s.kept) = (true, None);
                return Turn(Some((self.clone(), who)));
            }
            let (go, rx) = oneshot::channel();
            s.waiting.push(Waiting { who, since: Instant::now(), go });
            rx
        };
        // The sender only goes away with the turn in it.
        rx.await.unwrap_or(Turn(None))
    }

    /// An answer came. Who got it may ask on: only what hurries less waits a moment for that.
    fn ended(self: &Arc<Line>, who: Reader) {
        // Nobody else knows a reader that was made for this one call.
        if let (true, Ok(on)) = (Arc::strong_count(&who.0) > 1, tokio::runtime::Handle::try_current()) {
            let mut s = self.0.lock().unwrap();
            s.waiting.retain(|w| !w.go.is_closed());
            let u = who.urgency();
            if s.waiting.iter().map(rank).min().is_some_and(|best| best > u) {
                s.times += 1;
                let (line, this) = (self.clone(), s.times);
                s.kept = Some((u, this));
                drop(s);
                on.spawn(async move {
                    tokio::time::sleep(NEXT_ONE).await;
                    let mine = { let mut s = line.0.lock().unwrap(); s.kept.take_if(|(_, t)| *t == this).is_some() };
                    if mine { line.next() }
                });
                return;
            }
        }
        self.next()
    }

    fn next(self: &Arc<Line>) {
        loop {
            let w = {
                let mut s = self.0.lock().unwrap();
                s.waiting.retain(|w| !w.go.is_closed());
                // `min_by_key` keeps the first of equals: the one that came first.
                let Some(i) = (0..s.waiting.len()).min_by_key(|i| rank(&s.waiting[*i])) else {
                    s.busy = false;
                    return;
                };
                s.waiting.remove(i)
            };
            match w.go.send(Turn(Some((self.clone(), w.who)))) {
                Ok(()) => return,
                // It left just now. Its turn must not call `next` from here.
                Err(mut t) => drop(t.0.take()),
            }
        }
    }

    /// How many wait.
    pub(crate) fn len(&self) -> usize {
        self.0.lock().unwrap().waiting.len()
    }
}
