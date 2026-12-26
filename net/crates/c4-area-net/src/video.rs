//! Live video of a camera: its RTSP stream (H.264) is played here, and the newest picture is kept for whoever draws it.
//!
//! The op `camera_live` starts a video and says how it goes; its number (`stream`) opens a [`Viewer`], which hands out
//! the pictures themselves. All who look at one camera share one connection. It ends by itself when nobody asked for a
//! picture for three seconds. A broken one is tried again with growing pauses; a refused sign-in is never tried twice,
//! because some cameras lock after a few wrong tries.
use crate::http::Login;
use crate::rtp::{Unit, Units};
use crate::rtsp::{Piece, Session, Track};
use c4_ctx::{AreaError, AreaResult, Value, json};
use openh264::decoder::{DecodeOptions, Decoder, Flush};
use openh264::formats::YUVSource;
use serde::Serialize;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Nobody asked for a picture: how long it goes on.
const STAY: Duration = Duration::from_secs(3);
/// Nothing came: how long that is waited for.
const QUIET: Duration = Duration::from_secs(8);
/// Many cameras send a whole picture only every ten seconds or so. Before that nothing can be shown.
const FIRST: Duration = Duration::from_secs(25);
/// Why a video ended is still known after this time. Then the next question tries again.
const KNOWN: Duration = Duration::from_secs(30);
const LONGEST_PAUSE: Duration = Duration::from_secs(30);
/// Pictures that wait for the decoder.
const WAITING: usize = 30;
/// No wider than this for the screen.
const WIDE: usize = 1280;

/// One picture, ready to draw: four bytes (red, green, blue, 255) for each point.
pub struct Frame {
    /// Counts up with every picture.
    pub seq: u64,
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Connecting, or waiting for the first whole picture.
    #[default]
    Starting,
    Playing,
    /// It broke off and is tried again soon.
    Waiting,
    /// It cannot work as it is now.
    Stopped,
    /// Nobody looked any more.
    Ended,
}
/// How a video goes.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Now {
    pub state: State,
    /// Why there is no video, in plain words.
    pub why: String,
    pub code: String,
    pub codec: String,
    /// As the camera sends it.
    pub width: usize,
    pub height: usize,
    pub fps: f32,
    /// Packets that did not arrive.
    pub lost: u64,
}

/// One video, however many look at it.
struct Play {
    number: u64,
    home: PathBuf,
    url: String,
    login: Option<Login>,
    now: Mutex<(Now, Instant)>,
    /// When somebody last asked for a picture.
    asked: Mutex<Instant>,
    frame: Mutex<Option<Arc<Frame>>>,
    /// When the last pictures came.
    times: Mutex<VecDeque<Instant>>,
    wake: Mutex<Vec<(u64, Wake)>>,
}
type Wake = Arc<dyn Fn() + Send + Sync>;

static ALL: LazyLock<Mutex<Vec<Arc<Play>>>> = LazyLock::new(Default::default);
static COUNT: AtomicU64 = AtomicU64::new(1);

impl Play {
    fn new(home: &Path, url: &str, login: Option<Login>) -> Arc<Play> {
        Arc::new(Play { number: COUNT.fetch_add(1, Relaxed), home: home.into(), url: url.into(), login, now: Mutex::new((Now::default(), Instant::now())), asked: Mutex::new(Instant::now()), frame: Mutex::default(), times: Mutex::default(), wake: Mutex::default() })
    }
    fn touch(&self) {
        *self.asked.lock().unwrap() = Instant::now()
    }
    fn state(&self) -> State {
        self.now.lock().unwrap().0.state
    }
    fn now(&self) -> Now {
        let mut n = self.now.lock().unwrap().0.clone();
        let mut t = self.times.lock().unwrap();
        while t.front().is_some_and(|t| t.elapsed() > Duration::from_secs(3)) {
            t.pop_front();
        }
        if let (Some(a), Some(b)) = (t.front(), t.back())
            && t.len() > 1
        {
            n.fps = (t.len() - 1) as f32 / (*b - *a).as_secs_f32().max(0.001);
        }
        n
    }
    fn change(&self, f: impl FnOnce(&mut Now)) {
        {
            let mut n = self.now.lock().unwrap();
            f(&mut n.0);
            n.1 = Instant::now();
        }
        self.tell()
    }
    fn set(&self, state: State, code: &str, why: &str) {
        self.change(|n| (n.state, n.code, n.why) = (state, code.into(), why.into()))
    }
    /// Whoever looks may draw now.
    fn tell(&self) {
        let all: Vec<Wake> = self.wake.lock().unwrap().iter().map(|w| w.1.clone()).collect();
        all.iter().for_each(|w| w())
    }
    fn refused(&self) -> bool {
        let n = self.now.lock().unwrap();
        n.0.state == State::Stopped && n.0.code.starts_with("sign_in")
    }
    /// It stopped and nothing is worth remembering about it. A refused sign-in is remembered.
    fn over(&self) -> bool {
        let n = self.now.lock().unwrap();
        n.0.state == State::Ended || n.0.state == State::Stopped && !n.0.code.starts_with("sign_in") && n.1.elapsed() > KNOWN
    }
    /// Comes back when nobody looks any more. From then on nobody can join either.
    async fn deserted(&self) {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let _nobody_joins = ALL.lock().unwrap();
            if self.asked.lock().unwrap().elapsed() > STAY {
                let mut n = self.now.lock().unwrap();
                *n = (Now { state: State::Ended, ..Default::default() }, Instant::now());
                return;
            }
        }
    }
    fn show(&self, size: (usize, usize), frame: Frame) {
        {
            let mut n = self.now.lock().unwrap();
            // The last picture of one that ended meanwhile.
            if !matches!(n.0.state, State::Starting | State::Playing | State::Waiting) {
                return;
            }
            (n.0.state, n.0.width, n.0.height) = (State::Playing, size.0, size.1);
            (n.0.why, n.0.code) = Default::default();
            let mut t = self.times.lock().unwrap();
            t.push_back(Instant::now());
            if t.len() > 200 {
                t.pop_front();
            }
        }
        *self.frame.lock().unwrap() = Some(Arc::new(frame));
        self.tell()
    }
}

/// Start the video, or join the one that runs. `again`: a person asked for another try, also after a refused sign-in.
fn start(home: &Path, url: &str, login: Option<Login>, again: bool) -> Arc<Play> {
    let place = crate::rtsp::parse(url).ok();
    let mut all = ALL.lock().unwrap();
    let same = |p: &Play| p.home == home && p.login == login && crate::rtsp::parse(&p.url).ok() == place;
    all.retain(|p| !p.over() && !(again && same(p) && p.state() == State::Stopped));
    // The camera refused this very sign-in, maybe for another of its videos.
    let no = all.iter().find(|p| same(p) && p.refused());
    if let Some(p) = no.or_else(|| all.iter().find(|p| same(p) && p.url == url)) {
        p.touch();
        return p.clone();
    }
    let p = Play::new(home, url, login);
    all.push(p.clone());
    tokio::spawn(run(p.clone()));
    p
}

/// The same answer as [`live`] gives, for a camera that has no video to start.
pub fn none(e: &AreaError) -> Value {
    json!(Now { state: State::Stopped, why: e.message.clone(), code: e.code.clone(), ..Default::default() })
}
/// Start a video, or join it, look on for that long, and say how it goes.
pub async fn live(home: &Path, url: &str, login: Option<Login>, again: bool, watch: Duration) -> AreaResult {
    let p = start(home, url, login, again);
    let end = Instant::now() + watch;
    while Instant::now() < end && !matches!(p.state(), State::Stopped | State::Ended) {
        tokio::time::sleep(Duration::from_millis(100)).await;
        p.touch();
    }
    let mut v = json!(p.now());
    v["stream"] = p.number.into();
    Ok(v)
}

/// One who looks at a video. Ask it for the next picture in every pass that draws: that keeps the video running.
pub struct Viewer {
    play: Arc<Play>,
    id: u64,
    seen: u64,
}
impl Viewer {
    /// `stream`: the number from `camera_live`. `wake` is called when there is something new to draw.
    pub fn new(stream: u64, wake: impl Fn() + Send + Sync + 'static) -> Option<Viewer> {
        let play = ALL.lock().unwrap().iter().find(|p| p.number == stream)?.clone();
        let id = COUNT.fetch_add(1, Relaxed);
        play.touch();
        play.wake.lock().unwrap().push((id, Arc::new(wake)));
        Some(Viewer { play, id, seen: 0 })
    }
    /// The newest picture, once.
    pub fn newest(&mut self) -> Option<Arc<Frame>> {
        self.play.touch();
        let f = self.play.frame.lock().unwrap().clone().filter(|f| f.seq != self.seen)?;
        self.seen = f.seq;
        Some(f)
    }
    pub fn now(&self) -> Now {
        self.play.now()
    }
}
impl Drop for Viewer {
    fn drop(&mut self) {
        self.play.wake.lock().unwrap().retain(|w| w.0 != self.id)
    }
}

async fn run(p: Arc<Play>) {
    let mut pause = Duration::from_secs(1);
    loop {
        let began = Instant::now();
        let e = match once(&p).await {
            Ok(()) => return p.tell(),
            Err(e) => e,
        };
        // Another try would end the same way.
        if e.code.starts_with("sign_in") || matches!(e.code.as_str(), "codec" | "not_found" | "bad_request" | "unsupported") {
            return p.set(State::Stopped, &e.code, &e.message);
        }
        if began.elapsed() > LONGEST_PAUSE {
            pause = Duration::from_secs(1);
        }
        p.set(State::Waiting, &e.code, &e.message);
        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            () = p.deserted() => return p.tell(),
        }
        pause = (pause * 2).min(LONGEST_PAUSE);
    }
}

/// Play it until it breaks off, or nobody looks (that is no error).
async fn once(p: &Arc<Play>) -> AreaResult<()> {
    let (mut s, track, channel) = tokio::select! {
        r = open(p) => r?,
        () = p.deserted() => return Ok(()),
    };
    let r = tokio::select! {
        r = watch(p, &mut s, &track, channel) => r,
        () = p.deserted() => Ok(()),
    };
    s.end().await;
    r
}
async fn open(p: &Play) -> AreaResult<(Session, Track, u8)> {
    let (mut s, _) = Session::open(&p.url, p.login.clone()).await?;
    let all = s.describe().await?;
    let codec = |t: &Track| t.codec.clone();
    p.change(|n| n.codec = all.iter().find(|t| t.media == "video").map(codec).unwrap_or_default());
    let t = pick(all)?;
    p.change(|n| n.codec = codec(&t));
    let channel = s.take(&t, 0).await?;
    s.play().await?;
    Ok((s, t, channel))
}
/// The video that can be played here, or what the camera sends instead.
fn pick(all: Vec<Track>) -> AreaResult<Track> {
    let no = |why: String| Err(AreaError::new(502, "codec", why));
    let video: Vec<Track> = all.into_iter().filter(|t| t.media == "video").collect();
    let Some(t) = video.iter().find(|t| t.codec == "H264").or(video.first()).cloned() else { return no("The camera describes no video at this address.".into()) };
    match t.codec.as_str() {
        "H264" if t.format.replace(' ', "").contains("packetization-mode=2") => no("The camera packs its H.264 video in a rare way (interleaved) that cannot be played here.".into()),
        "H264" => Ok(t),
        "H265" | "HEVC" => no("The camera sends this video as H.265. Only H.264 plays here: choose that in the camera, or another stream.".into()),
        "" => no("The camera does not say how its video is packed. Only H.264 can be played here.".into()),
        c => no(format!("The camera sends this video as {c}. Only H.264 can be played here.")),
    }
}

async fn watch(p: &Arc<Play>, s: &mut Session, t: &Track, channel: u8) -> AreaResult<()> {
    let (tx, rx) = sync_channel(WAITING);
    let drawn = Arc::new(AtomicU64::new(0));
    let (q, d) = (p.clone(), drawn.clone());
    std::thread::Builder::new().name("camera video".into()).spawn(move || decode(&q, &rx, &d))?;
    let (mut units, mut out, mut keys, mut late) = (Units::new(t.payload, &t.format), vec![], 0, false);
    let start = Instant::now();
    let mut heard = start;
    let every = (s.lives / 2).clamp(Duration::from_secs(5), Duration::from_secs(30));
    let mut alive = start;
    loop {
        match tokio::time::timeout(Duration::from_millis(500), s.next()).await {
            Ok(Ok(Piece::Data(c, d))) if c == channel => {
                heard = Instant::now();
                units.push(&d, &mut out);
            }
            Ok(Ok(Piece::Data(..))) | Err(_) => {}
            Ok(Ok(Piece::Answer(a))) => s.heard(&a),
            Ok(Err(e)) => return Err(e),
        }
        for u in out.drain(..) {
            keys += (u.key && !u.bad) as usize;
            late = !hand(&tx, u, late);
        }
        if units.lost > 0 {
            p.now.lock().unwrap().0.lost = units.lost;
        }
        let quiet = heard.elapsed() > QUIET;
        if drawn.load(Relaxed) == 0 {
            if quiet {
                return Err(AreaError::new(502, "no_picture", "The camera started the video but sends no picture."));
            }
            // Whole pictures came, and the decoder could read none of them.
            if keys > 2 && start.elapsed() > QUIET {
                return Err(AreaError::new(502, "codec", "The camera sends a kind of H.264 that cannot be read here (interlaced, or with more colors than usual)."));
            }
            if start.elapsed() > FIRST {
                return Err(AreaError::new(502, "no_picture", "The camera sends video, but no whole picture to begin with."));
            }
        } else if quiet {
            return Err(AreaError::new(502, "no_picture", "The camera stopped sending its video."));
        }
        if alive.elapsed() > every {
            alive = Instant::now();
            s.alive().await?;
        }
    }
}
/// To the decoder. False: it is behind, so this picture is left out and the next one knows.
fn hand(tx: &SyncSender<Unit>, mut u: Unit, late: bool) -> bool {
    u.gap |= late;
    !matches!(tx.try_send(u), Err(TrySendError::Full(_)))
}

/// Turn what came into pictures, until nothing comes any more. After a hole it waits for the next whole picture, so that
/// nobody sees a torn one; but not forever, for some cameras hardly ever send one.
fn decode(p: &Play, rx: &Receiver<Unit>, drawn: &AtomicU64) {
    let Ok(mut d) = Decoder::new() else { return };
    let mut hole = Some(Instant::now());
    // It holds one picture back, or a few when they come out of order. Pressed for each at once, it loses its thread.
    let how = || DecodeOptions::new().flush_after_decode(Flush::NoFlush);
    while let Ok(u) = rx.recv() {
        if (u.gap || u.bad) && hole.is_none() {
            hole = Some(Instant::now());
        }
        let patient = drawn.load(Relaxed) == 0 || hole.is_some_and(|h| h.elapsed() < QUIET);
        if u.bad || hole.is_some() && !u.key && patient {
            continue;
        }
        hole = None;
        match d.decode_with_options(&u.data, how()) {
            Ok(Some(yuv)) => {
                let (w, h) = yuv.dimensions();
                let mut rgba = vec![0; w * h * 4];
                yuv.write_rgba8(&mut rgba);
                let (width, height, rgba) = smaller(w, h, rgba);
                p.show((w, h), Frame { seq: COUNT.fetch_add(1, Relaxed), width, height, rgba });
                drawn.fetch_add(1, Relaxed);
            }
            Ok(None) => {}
            Err(_) => hole = Some(Instant::now()),
        }
    }
}
/// At most [`WIDE`] wide: every point is the middle of those that it stands for.
fn smaller(w: usize, h: usize, rgba: Vec<u8>) -> (usize, usize, Vec<u8>) {
    if w <= WIDE {
        return (w, h, rgba);
    }
    let (tw, th) = (WIDE, (h * WIDE / w).max(1));
    let mut out = Vec::with_capacity(tw * th * 4);
    let mut row = vec![[0u32; 3]; tw];
    for y in 0..th {
        let (top, end) = (y * h / th, (y + 1) * h / th);
        row.fill([0; 3]);
        for line in rgba[top * w * 4..end * w * 4].chunks_exact(w * 4) {
            for (x, sum) in row.iter_mut().enumerate() {
                for p in line[x * w / tw * 4..(x + 1) * w / tw * 4].as_chunks::<4>().0 {
                    (0..3).for_each(|i| sum[i] += p[i] as u32);
                }
            }
        }
        for (x, sum) in row.iter().enumerate() {
            let n = (((x + 1) * w / tw - x * w / tw) * (end - top)) as u32;
            out.extend([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, 255]);
        }
    }
    (tw, th, out)
}

/// For the tests of the screens: a video that nobody sends. Every call shows one more picture of one color.
#[cfg(feature = "testing")]
pub mod made_up {
    use super::*;
    /// Its number, as `camera_live` would answer it.
    pub fn start() -> u64 {
        let p = Play::new(Path::new("made up"), "", None);
        ALL.lock().unwrap().push(p.clone());
        p.number
    }
    fn of(stream: u64) -> Arc<Play> {
        ALL.lock().unwrap().iter().find(|p| p.number == stream).expect("a made-up video").clone()
    }
    pub fn picture(stream: u64, width: usize, height: usize) {
        let rgba = [40, 90, 160, 255].repeat(width * height);
        of(stream).show((width, height), Frame { seq: COUNT.fetch_add(1, Relaxed), width, height, rgba });
    }
    pub fn stop(stream: u64, code: &str, why: &str) {
        of(stream).set(State::Stopped, code, why)
    }
    pub fn end(stream: u64) {
        of(stream).set(State::Ended, "", "")
    }
    /// How long ago somebody asked for a picture of it.
    pub fn asked(stream: u64) -> Duration {
        of(stream).asked.lock().unwrap().elapsed()
    }
}

#[cfg(test)]
#[path = "video_tests.rs"]
mod tests;
