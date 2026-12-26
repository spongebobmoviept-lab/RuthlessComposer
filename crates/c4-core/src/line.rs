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

/// Who reads here.
pub fn reader() -> Option<Reader> {
    WHO.try_with(Reader::clone).ok()
}

/// Nobody waits forever: after this long the background counts as looked at.
const LONG: Duration = Duration::from_secs(10);

struct Waiting {
    who: Reader,
    since: Instant,
    go: oneshot::Sender<Turn>,
}

#[derive(Default)]
struct State {
    busy: bool,
    waiting: Vec<Waiting>,
}

/// The line in front of one connection.
#[derive(Default)]
pub(crate) struct Line(Mutex<State>);

/// The right to send now; whoever drops it lets the next one go.
pub(crate) struct Turn(Option<Arc<Line>>);

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(line) = self.0.take() {
            line.next();
        }
    }
}

impl Line {
    /// Waits for the turn. A caller that goes away while it waits is forgotten.
    pub(crate) async fn turn(self: &Arc<Line>, command: bool) -> Turn {
        let who = if command { None } else { reader() }
            .unwrap_or_else(|| Reader::new(if command { Urgency::First } else { Urgency::Looking }));
        let rx = {
            let mut s = self.0.lock().unwrap();
            if !s.busy {
                s.busy = true;
                return Turn(Some(self.clone()));
            }
            let (go, rx) = oneshot::channel();
            s.waiting.push(Waiting { who, since: Instant::now(), go });
            rx
        };
        // The sender only goes away with the turn in it.
        rx.await.unwrap_or(Turn(None))
    }

    fn next(self: &Arc<Line>) {
        loop {
            let w = {
                let mut s = self.0.lock().unwrap();
                s.waiting.retain(|w| !w.go.is_closed());
                let rank = |w: &Waiting| match w.who.urgency() {
                    Urgency::Background if w.since.elapsed() > LONG => Urgency::Looking,
                    u => u,
                };
                // `min_by_key` keeps the first of equals: the one that came first.
                let Some(i) = (0..s.waiting.len()).min_by_key(|i| rank(&s.waiting[*i])) else {
                    s.busy = false;
                    return;
                };
                s.waiting.remove(i)
            };
            match w.go.send(Turn(Some(self.clone()))) {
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
