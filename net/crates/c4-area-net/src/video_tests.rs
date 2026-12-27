//! Live video against a made-up camera in this test: a small RTSP server with a real H.264 stream.
use super::*;
use base64::Engine as _;
use openh264::encoder::{BitRate, Encoder, EncoderConfig, FrameRate, IntraFramePeriod};
use openh264::formats::{RgbSliceU8, YUVBuffer};
use std::sync::atomic::AtomicUsize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const WIDTH: usize = 320;
const HEIGHT: usize = 192;
/// A whole picture comes this often.
const WHOLE: usize = 10;

/// Forty pictures: a green one with a white bar that goes to the right, and a pattern so that they are not too small.
fn film() -> Vec<Vec<Vec<u8>>> {
    let set = EncoderConfig::new().intra_frame_period(IntraFramePeriod::from_num_frames(WHOLE as u32)).max_frame_rate(FrameRate::from_hz(25.0)).bitrate(BitRate::from_bps(800_000)).skip_frames(false).scene_change_detect(false);
    let mut e = Encoder::with_api_config(openh264::OpenH264API::from_source(), set).unwrap();
    (0..40)
        .map(|n| {
            let rgb: Vec<u8> = (0..WIDTH * HEIGHT)
                .flat_map(|i| {
                    let (x, y) = (i % WIDTH, i / WIDTH);
                    match () {
                        () if y < 64 => [20, 160, 40],
                        () if x / 8 == n => [250, 250, 250],
                        () => [((x * 7) ^ (y * 13)) as u8, 60, 60],
                    }
                })
                .collect();
            let bits = e.encode(&YUVBuffer::from_rgb_source(RgbSliceU8::new(&rgb, (WIDTH, HEIGHT)))).unwrap();
            let all = (0..bits.num_layers()).map(|l| bits.layer(l).unwrap());
            all.flat_map(|l| (0..l.nal_count()).map(|n| l.nal_unit(n).unwrap().to_vec()).collect::<Vec<_>>())
                .map(|n| n[if n[2] == 1 { 3 } else { 4 }..].to_vec())
                .collect()
        })
        .collect()
}

#[derive(Clone)]
struct Camera {
    codec: &'static str,
    /// User name and password as the camera wants them.
    wants: Option<&'static str>,
    /// Every packet with such a number is lost on the way.
    loses: fn(usize) -> bool,
    /// It hangs up after so many pictures.
    ends: usize,
    port: u16,
    met: Arc<Met>,
}
/// What the camera saw.
#[derive(Default)]
struct Met {
    calls: AtomicUsize,
    signed: AtomicUsize,
    played: AtomicUsize,
    /// Conversations that are over, and those that said goodbye.
    gone: AtomicUsize,
    goodbye: AtomicUsize,
    alive: AtomicUsize,
}
impl Camera {
    async fn new(f: impl FnOnce(&mut Camera)) -> Camera {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut c = Camera { codec: "H264", wants: None, loses: |_| false, ends: usize::MAX, port: l.local_addr().unwrap().port(), met: Default::default() };
        f(&mut c);
        let me = c.clone();
        tokio::spawn(async move {
            let film = Arc::new(film());
            while let Ok((s, _)) = l.accept().await {
                me.met.calls.fetch_add(1, Relaxed);
                let (me, film) = (me.clone(), film.clone());
                tokio::spawn(async move {
                    me.talk(s, &film).await;
                    me.met.gone.fetch_add(1, Relaxed);
                });
            }
        });
        c
    }
    fn url(&self) -> String {
        format!("rtsp://127.0.0.1:{}/small", self.port)
    }
    fn start(&self, password: Option<&str>) -> Arc<Play> {
        start(Path::new("test"), &self.url(), password.map(|p| Login { user: "viewer".into(), password: p.into() }), false)
    }
    fn met(&self, f: fn(&Met) -> &AtomicUsize) -> usize {
        f(&self.met).load(Relaxed)
    }

    async fn talk(&self, s: tokio::net::TcpStream, film: &[Vec<Vec<u8>>]) {
        let (mut r, mut w) = s.into_split();
        let mut buf = vec![];
        // First the questions, one after the other.
        loop {
            let Some(q) = question(&mut r, &mut buf).await else { return };
            let more = match (q.split(' ').next().unwrap(), self.wants) {
                ("OPTIONS", _) => "Public: OPTIONS, DESCRIBE, SETUP, PLAY, TEARDOWN, GET_PARAMETER\r\n".to_string(),
                (_, Some(p)) if !q.contains("Authorization: ") => {
                    let _ = p;
                    w.write_all(b"RTSP/1.0 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"made up\"\r\n\r\n").await.unwrap();
                    continue;
                }
                (_, Some(p)) if !q.contains(&base64::engine::general_purpose::STANDARD.encode(format!("viewer:{p}"))) => {
                    self.met.signed.fetch_add(1, Relaxed);
                    w.write_all(b"RTSP/1.0 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"made up\"\r\n\r\n").await.unwrap();
                    continue;
                }
                ("DESCRIBE", _) => {
                    let sdp = format!("v=0\r\nm=audio 0 RTP/AVP 0\r\na=control:sound\r\nm=video 0 RTP/AVP 96\r\na=rtpmap:96 {}/90000\r\na=fmtp:96 packetization-mode=1\r\na=control:picture\r\n", self.codec);
                    format!("Content-Type: application/sdp\r\nContent-Length: {}\r\n\r\n{sdp}", sdp.len())
                }
                // The next channel on purpose: the camera decides.
                ("SETUP", _) => {
                    assert!(q.contains("/small/picture "), "only the video is asked for: {q}");
                    "Session: abc;timeout=10\r\nTransport: RTP/AVP/TCP;unicast;interleaved=4-5\r\n".into()
                }
                ("PLAY", _) => {
                    self.met.played.fetch_add(1, Relaxed);
                    w.write_all(b"RTSP/1.0 200 OK\r\n\r\n").await.unwrap();
                    break;
                }
                q => panic!("nobody asks {q:?}"),
            };
            let end = if more.contains("\r\n\r\n") { "" } else { "\r\n" };
            w.write_all(format!("RTSP/1.0 200 OK\r\n{more}{end}").as_bytes()).await.unwrap();
        }
        // Then the film, over and over, while it listens for the end.
        let met = self.met.clone();
        let (answer, mut say) = tokio::sync::mpsc::unbounded_channel();
        let ears = tokio::spawn(async move {
            while let Some(q) = question(&mut r, &mut buf).await {
                if q.starts_with("TEARDOWN") {
                    met.goodbye.fetch_add(1, Relaxed);
                    return;
                }
                assert!(q.starts_with("GET_PARAMETER") && q.contains("Session: abc"), "{q}");
                met.alive.fetch_add(1, Relaxed);
                let _ = answer.send(());
            }
        });
        let (mut number, mut sent) = (65_500u16, 0);
        for (n, picture) in film.iter().cycle().enumerate().take(self.ends) {
            let mut out = vec![];
            while say.try_recv().is_ok() {
                out.extend(b"RTSP/1.0 200 OK\r\n\r\n");
            }
            for (last, data) in pack(picture) {
                sent += 1;
                number = number.wrapping_add(1);
                if (self.loses)(sent) {
                    continue;
                }
                let mut p = vec![0x80, 96 | (last as u8) << 7];
                p.extend(number.to_be_bytes());
                p.extend((n as u32 * 3600).to_be_bytes());
                p.extend([9; 4]);
                p.extend(data);
                out.extend([b'$', 4]);
                out.extend((p.len() as u16).to_be_bytes());
                out.extend(p);
                // Something of the sound in between: not for the video.
                out.extend([b'$', 5, 0, 3, 1, 2, 3]);
            }
            if ears.is_finished() || w.write_all(&out).await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        ears.abort();
    }
}
async fn question(r: &mut tokio::net::tcp::OwnedReadHalf, buf: &mut Vec<u8>) -> Option<String> {
    loop {
        if let Some(n) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            return Some(String::from_utf8(buf.drain(..n + 4).collect()).unwrap());
        }
        if r.read_buf(buf).await.ok()? == 0 {
            return None;
        }
    }
}
/// The settings together in one packet, large parts in pieces of 300 bytes, and which one is the last.
fn pack(picture: &[Vec<u8>]) -> Vec<(bool, Vec<u8>)> {
    let mut out: Vec<Vec<u8>> = vec![];
    let (sets, rest): (Vec<_>, Vec<_>) = picture.iter().partition(|n| matches!(n[0] & 0x1F, 7 | 8));
    if !sets.is_empty() {
        out.push(std::iter::once(24).chain(sets.iter().flat_map(|n| [(n.len() as u16).to_be_bytes().to_vec(), n.to_vec()].concat())).collect());
    }
    for n in rest {
        if n.len() <= 300 {
            out.push(n.clone());
            continue;
        }
        let pieces: Vec<&[u8]> = n[1..].chunks(300).collect();
        for (i, p) in pieces.iter().enumerate() {
            let head = (i == 0) as u8 * 0x80 | (i + 1 == pieces.len()) as u8 * 0x40 | n[0] & 0x1F;
            out.push([&[n[0] & 0xE0 | 28, head], *p].concat());
        }
    }
    let n = out.len();
    out.into_iter().enumerate().map(|(i, d)| (i + 1 == n, d)).collect()
}

async fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..200 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("it never came to this: {what}")
}
/// The picture is the green one with the bar, and nothing is torn.
fn whole(f: &Frame) {
    assert_eq!((f.width, f.height, f.rgba.len()), (WIDTH, HEIGHT, WIDTH * HEIGHT * 4));
    let at = |x: usize, y: usize| { let i = (y * WIDTH + x) * 4; [f.rgba[i], f.rgba[i + 1], f.rgba[i + 2], f.rgba[i + 3]] };
    for x in (4..WIDTH).step_by(40) {
        let [r, g, b, a] = at(x, 30);
        assert!(r < 60 && (130..190).contains(&g) && b < 80 && a == 255, "at {x}: {r} {g} {b}");
    }
    let bars = (0..WIDTH / 8).filter(|i| at(i * 8 + 4, 130)[1] > 200).count();
    assert_eq!(bars, 1, "one bar, as it was sent");
}

#[tokio::test(flavor = "multi_thread")]
async fn plays_for_all_who_look_and_ends_by_itself() {
    let c = Camera::new(|_| {}).await;
    let p = c.start(None);
    let woken = Arc::new(AtomicUsize::new(0));
    let n = woken.clone();
    let mut a = Viewer::new(p.number, move || { n.fetch_add(1, Relaxed); }).unwrap();
    let mut b = Viewer::new(c.start(None).number, || {}).unwrap();
    let (mut seen, mut last) = (0, 0);
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end {
        if let Some(f) = a.newest() {
            assert!(f.seq > last, "always a newer one");
            (last, seen) = (f.seq, seen + 1);
            whole(&f);
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(seen > 50, "{seen} pictures");
    assert!(woken.load(Relaxed) >= seen, "told of each one");
    let now = a.now();
    assert_eq!((now.state, now.codec.as_str(), now.width, now.height, now.lost), (State::Playing, "H264", WIDTH, HEIGHT, 0));
    assert!((20.0..52.0).contains(&now.fps), "{}", now.fps);
    assert!(b.newest().is_some() && b.newest().is_none(), "the other one has the newest picture too, once");
    assert_eq!(c.met(|m| &m.calls), 1, "one connection for both");
    // Nobody asks any more, although both are still there.
    until("it ends", || a.now().state == State::Ended).await;
    until("the camera knows", || c.met(|m| &m.goodbye) == 1).await;
    // Whoever comes back starts it again.
    let mut again = Viewer::new(c.start(None).number, || {}).unwrap();
    until("it plays again", || again.now().state == State::Playing).await;
    assert!(again.newest().is_some());
    assert_eq!(c.met(|m| &m.calls), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn goes_on_for_as_long_as_somebody_looks() {
    let c = Camera::new(|_| {}).await;
    let mut v = Viewer::new(c.start(None).number, || {}).unwrap();
    // The camera gives up after ten seconds without a sign of life.
    let end = Instant::now() + Duration::from_secs(11);
    while Instant::now() < end {
        v.newest();
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!((v.now().state, c.met(|m| &m.calls)), (State::Playing, 1));
    assert!(c.met(|m| &m.alive) >= 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_packets_never_show_a_torn_picture() {
    let c = Camera::new(|c| c.loses = |n| n % 97 == 50).await;
    let mut v = Viewer::new(c.start(None).number, || {}).unwrap();
    let (mut seen, end) = (0, Instant::now() + Duration::from_secs(5));
    while Instant::now() < end {
        if let Some(f) = v.newest() {
            whole(&f);
            seen += 1;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let now = v.now();
    assert!(seen > 10 && now.lost > 3 && now.state == State::Playing, "{seen} pictures, {now:?}");
    assert_eq!(c.met(|m| &m.calls), 1, "a hole is no reason to call again");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_sign_in_is_tried_once() {
    let c = Camera::new(|c| c.wants = Some("made-up-word")).await;
    let p = c.start(Some("not-this-one"));
    until("it stops", || p.state() == State::Stopped).await;
    let now = p.now();
    assert!(now.code == "sign_in_refused" && now.why.contains("did not accept"), "{now:?}");
    tokio::time::sleep(Duration::from_secs(4)).await;
    // Somebody opens the camera again, or another video of it: the answer is known.
    for url in [c.url(), c.url().replace("small", "large")] {
        let v = live(Path::new("test"), &url, p.login.clone(), false, Duration::from_secs(1)).await.unwrap();
        assert_eq!((v["state"].as_str(), v["code"].as_str()), (Some("stopped"), Some("sign_in_refused")), "{v}");
        assert!(!v.to_string().contains("not-this-one"));
    }
    assert_eq!((c.met(|m| &m.calls), c.met(|m| &m.signed)), (1, 1));
    // A person asked for one more.
    let v = live(Path::new("test"), &c.url(), p.login.clone(), true, Duration::from_secs(2)).await.unwrap();
    assert_eq!((v["state"].as_str(), c.met(|m| &m.signed)), (Some("stopped"), 2));
    // Without a sign-in it says that it wants one. With the right one it plays.
    let v = live(Path::new("test"), &c.url(), None, false, Duration::from_secs(2)).await.unwrap();
    assert_eq!(v["code"], "sign_in_needed");
    let p = c.start(Some("made-up-word"));
    until("it plays", || p.state() == State::Playing).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn says_what_cannot_be_played() {
    for (codec, word) in [("H265", "H.265"), ("JPEG", "JPEG")] {
        let c = Camera::new(|c| c.codec = codec).await;
        let v = live(Path::new("test"), &c.url(), None, false, Duration::from_secs(5)).await.unwrap();
        assert_eq!((v["state"].as_str(), v["code"].as_str(), v["codec"].as_str()), (Some("stopped"), Some("codec"), Some(codec)), "{v}");
        assert!(v["why"].as_str().unwrap().contains(&format!("sends this video as {word}.")), "{v}");
        assert_eq!((c.met(|m| &m.calls), c.met(|m| &m.played)), (1, 0), "it is not even started");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn comes_back_with_growing_pauses() {
    let c = Camera::new(|c| c.ends = 15).await;
    let mut v = Viewer::new(c.start(None).number, || {}).unwrap();
    let (mut waited, end) = (false, Instant::now() + Duration::from_secs(6));
    while Instant::now() < end {
        v.newest();
        let now = v.now();
        waited |= now.state == State::Waiting && now.why.contains("closed the connection");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(waited);
    // At once, after one second, after two more; the next only after four.
    assert_eq!(c.met(|m| &m.calls), 3);
    // Nobody listens there at all. Windows tries for two seconds before it says so, and then it is tried again.
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut v = Viewer::new(start(Path::new("test"), &format!("rtsp://127.0.0.1:{port}/x"), None, true).number, || {}).unwrap();
    let (mut said, end) = (false, Instant::now() + Duration::from_secs(8));
    while !said && Instant::now() < end {
        v.newest();
        let now = v.now();
        said = now.state == State::Waiting && now.why.contains("nothing listens");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(said, "{:?}", v.now().why);
}

/// What the window asks while it draws must not look like a fault in the log.
#[tokio::test]
async fn no_video_is_a_state_and_only_a_wrong_question_an_error() {
    let dir = std::env::temp_dir().join(format!("c4net-live-{}", std::process::id()));
    let ctx = c4_ctx::Ctx::new(c4_ctx::CtxConfig { target: None, auto_connect: false, data_dir: dir.clone(), ..c4_ctx::CtxConfig::from_env() });
    let ask = async |a: Value| crate::dispatch("camera_live", a, &ctx).await;
    for a in [json!({ "id": 105 }), json!({ "address": "203.0.113.5" })] {
        let v = ask(a).await.unwrap();
        assert!(v["state"] == "stopped" && !v["why"].as_str().unwrap().is_empty() && v["stream"].is_null(), "{v}");
    }
    for a in [json!({}), json!({ "address": "front door" })] {
        assert_eq!(ask(a).await.unwrap_err().status, 400);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn large_pictures_get_smaller() {
    let mut big = [10, 20, 30, 255].repeat(2560 * 100);
    // One point white: a quarter of it is left in the small picture.
    big[..3].copy_from_slice(&[250; 3]);
    let (w, h, small) = smaller(2560, 100, big);
    assert_eq!((w, h, small.len()), (1280, 50, 1280 * 50 * 4));
    assert_eq!((&small[..4], &small[4..8]), (&[70, 77, 85, 255][..], &[10, 20, 30, 255][..]));
    let (w, h, small) = smaller(3000, 1001, vec![7; 3000 * 1001 * 4]);
    assert!((w, h) == (1280, 427) && small.chunks(4).all(|p| p == [7, 7, 7, 255]));
    assert_eq!(smaller(1280, 1, vec![1; 1280 * 4]).0, 1280);
}
