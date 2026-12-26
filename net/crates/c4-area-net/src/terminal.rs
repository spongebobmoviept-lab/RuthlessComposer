//! Terminals: SSH, Telnet, plain TCP or UDP, a serial port. The screen is kept here, so every
//! window and an AI see the same one.
//!
//! What a person types is never logged. The log of a session holds only what the device said.
use crate::device::now;
use crate::engine::{Engine, read_json, write_json};
use crate::http::{Login, broken, resolve, slow};
use crate::logins::{needed, refused};
use c4_ctx::{AreaError, AreaResult, Value, json};
use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::ssh_key::{Algorithm, HashAlg};
use russh::{ChannelMsg, kex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

const SCROLLBACK: usize = 5000;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Open {
    /// `ssh`, `telnet`, `tcp`, `udp`, `serial`.
    pub kind: String,
    pub host: String,
    pub port: Option<u16>,
    pub user: String,
    pub password: String,
    /// A private key file, in place of a password.
    pub key_file: String,
    pub remember: bool,
    /// The fingerprint of the device that a person said is right.
    pub trust: String,
    pub path: String,
    pub baud: Option<u32>,
    pub data_bits: Option<u8>,
    pub stop_bits: Option<u8>,
    pub parity: String,
    pub flow: String,
    /// What Enter sends: `cr`, `lf`, `crlf`.
    pub enter: String,
    pub echo: Option<bool>,
    /// Keep what the device says in a file.
    pub log: Option<bool>,
    pub model: String,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
}

enum Say { Data(Vec<u8>), Size(u16, u16) }
struct Session {
    kind: String,
    title: String,
    model: String,
    screen: vt100::Parser,
    seq: u64,
    size: (u16, u16),
    /// Why it ended; empty while it runs.
    ended: String,
    started: i64,
    enter: &'static [u8],
    echo: bool,
    /// The line ends of plain devices are often only one half.
    plain: bool,
    last: u8,
    say: UnboundedSender<Say>,
    log: Option<(PathBuf, std::fs::File, Strip)>,
    ssh: Option<Arc<Handle<Client>>>,
    task: Option<tokio::task::AbortHandle>,
}
#[derive(Default)]
pub struct Terminals(Mutex<(i64, BTreeMap<i64, Session>)>);

// ------------------------------------------------------------------------ SSH

/// The keys of devices that a person accepted once, by address.
type Known = BTreeMap<String, String>;
fn known(dir: &Path) -> Known { read_json(&dir.join("known-hosts.json")).unwrap_or_default() }

pub struct Client { place: String, dir: PathBuf, trust: String, asked: Arc<Mutex<Option<AreaError>>> }
impl client::Handler for Client {
    type Error = russh::Error;
    async fn check_server_key(&mut self, k: &russh::keys::PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let russh::keys::PublicKeyOrCertificate::PublicKey { key, .. } = k else { return Ok(false) };
        let print = key.fingerprint(HashAlg::Sha256).to_string();
        let mut all = known(&self.dir);
        let old = all.get(&self.place).cloned();
        if old.as_ref() == Some(&print) { return Ok(true) }
        if self.trust == print {
            all.insert(self.place.clone(), print);
            let _ = write_json(&self.dir.join("known-hosts.json"), &all);
            return Ok(true);
        }
        let detail = json!({ "fingerprint": print, "key": key.algorithm().to_string(), "before": old });
        *self.asked.lock().unwrap() = Some(match old {
            None => AreaError::new(409, "new_device", format!("First time at {}. Its key is {print}. Is this the right device?", self.place)),
            Some(_) => AreaError::new(409, "device_changed", format!("{} shows another key than last time. That is normal after a reset or a replacement. If nobody did that, another device may be pretending to be it: do not sign in.", self.place)),
        }.with_detail(detail));
        Ok(false)
    }
}

/// Old switches and amplifiers only know old ways. They are offered last, so nothing that can
/// do better uses them.
fn config() -> client::Config {
    let mut c = client::Config::default();
    (c.keepalive_interval, c.nodelay) = (Some(Duration::from_secs(30)), true);
    let p = &mut c.preferred;
    p.kex.to_mut().extend([kex::DH_G14_SHA1, kex::DH_GEX_SHA1, kex::DH_G1_SHA1].into_iter().filter(|k| !russh::Preferred::DEFAULT.kex.contains(k)).collect::<Vec<_>>());
    let old = Algorithm::Rsa { hash: None };
    if !p.key.contains(&old) { p.key.to_mut().push(old) }
    c
}

async fn sign_in(e: &Engine, o: &Open, port: u16) -> AreaResult<(Handle<Client>, String)> {
    let place = format!("{}:{port}", o.host);
    let key = format!("ssh:{place}");
    let login = if o.password.is_empty() && o.key_file.is_empty() {
        e.logins.get(&e.dir, &key).await.filter(|l| o.user.is_empty() || l.user == o.user)
    } else {
        Some(crate::logins::typed(&o.user, &o.password)?)
    };
    let at = resolve(&o.host, port).await?;
    let tcp = tokio::time::timeout(Duration::from_secs(8), tokio::net::TcpStream::connect(at)).await.map_err(|_| slow(&o.host))?.map_err(|x| broken(&o.host, &x))?;
    let asked = Arc::new(Mutex::new(None));
    let c = Client { place, dir: e.dir.clone(), trust: o.trust.clone(), asked: asked.clone() };
    let failed = |x: russh::Error| asked.lock().unwrap().take().unwrap_or_else(|| AreaError::new(502, "ssh", format!("{} did not agree on a safe connection: {x}", o.host)));
    let mut h = tokio::time::timeout(Duration::from_secs(20), client::connect_stream(Arc::new(config()), tcp, c)).await.map_err(|_| slow(&o.host))?.map_err(failed)?;
    // Only now, when the device is known to be the right one, is a sign-in sent.
    let Some(login) = login else { return Err(needed(&o.host)) };
    let bad = |x: russh::Error| AreaError::new(502, "ssh", format!("{} broke the connection off: {x}", o.host));
    if !o.key_file.is_empty() {
        let pass = (!o.password.is_empty()).then_some(o.password.as_str());
        let k = russh::keys::load_secret_key(&o.key_file, pass).map_err(|x| AreaError::bad_request(format!("The key file could not be used: {x}")))?;
        let hash = h.best_supported_rsa_hash().await.map_err(bad)?.flatten();
        if !h.authenticate_publickey(&login.user, russh::keys::PrivateKeyWithHashAlg::new(Arc::new(k), hash)).await.map_err(bad)?.success() { return Err(refused(&o.host)) }
        return Ok((h, login.user));
    }
    let mut ok = false;
    let mut ask = true;
    match h.authenticate_password(&login.user, &login.password).await.map_err(bad)? {
        AuthResult::Success => ok = true,
        // The same password again only where the device has no other way than questions.
        AuthResult::Failure { remaining_methods, .. } => ask = remaining_methods.contains(&russh::MethodKind::KeyboardInteractive) && !remaining_methods.contains(&russh::MethodKind::Password),
    }
    if !ok && ask {
        let mut r = h.authenticate_keyboard_interactive_start(&login.user, None).await.map_err(bad)?;
        for _ in 0..4 {
            match r {
                KeyboardInteractiveAuthResponse::Success => { ok = true; break }
                KeyboardInteractiveAuthResponse::Failure { .. } => break,
                KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                    // One hidden question is the password. Anything else (a code) cannot be answered here.
                    if prompts.len() > 1 || prompts.iter().any(|p| p.echo) { return Err(AreaError::unsupported("This device asks for more than a password.")) }
                    r = h.authenticate_keyboard_interactive_respond(prompts.iter().map(|_| login.password.clone()).collect()).await.map_err(bad)?;
                }
            }
        }
    }
    if !ok { e.logins.forget(&e.dir, &key).await; return Err(refused(&o.host)) }
    e.logins.set(&e.dir, &key, Login { user: login.user.clone(), password: login.password }, o.remember).await;
    Ok((h, login.user))
}

// --------------------------------------------------------------------- Telnet

/// The commands inside a Telnet stream.
#[derive(Default)]
struct Telnet { state: u8, verb: u8, sub: Vec<u8>, size: (u16, u16), told_size: bool }
impl Telnet {
    /// Text for the screen, and what to answer.
    fn read(&mut self, b: &[u8]) -> (Vec<u8>, Vec<u8>) {
        const IAC: u8 = 255;
        let (mut text, mut back) = (vec![], vec![]);
        for &x in b {
            match (self.state, x) {
                (0, IAC) => self.state = 1,
                (0, _) => text.push(x),
                (1, IAC) => { text.push(x); self.state = 0 }
                (1, 251..=254) => { self.verb = x; self.state = 2 }
                (1, 250) => { self.sub.clear(); self.state = 3 }
                (1, _) => self.state = 0,
                (2, o) => {
                    self.state = 0;
                    match (self.verb, o) {
                        // It may echo (1) and leave out "go ahead" (3).
                        (251, 1 | 3) => back.extend([IAC, 253, o]),
                        (251, _) => back.extend([IAC, 254, o]),
                        (253, 31) => { back.extend([IAC, 251, 31]); self.told_size = true; back.extend(self.window()) }
                        (253, 24 | 3) => back.extend([IAC, 251, o]),
                        (253, _) => back.extend([IAC, 252, o]),
                        _ => {}
                    }
                }
                (3, IAC) => self.state = 4,
                (3, _) => if self.sub.len() < 256 { self.sub.push(x) },
                (4, 240) => { self.state = 0; if self.sub.starts_with(&[24, 1]) { back.extend([IAC, 250, 24, 0]); back.extend(b"XTERM"); back.extend([IAC, 240]) } }
                (4, _) => self.state = 3,
                _ => self.state = 0,
            }
        }
        (text, back)
    }
    fn window(&self) -> Vec<u8> {
        let mut v = vec![255, 250, 31];
        for b in [self.size.0.to_be_bytes(), self.size.1.to_be_bytes()].concat() { v.push(b); if b == 255 { v.push(b) } }
        v.extend([255, 240]);
        v
    }
}

/// Takes the colours and movements out of the text, for the log.
#[derive(Default)]
struct Strip(u8);
impl Strip {
    fn text(&mut self, b: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        for &x in b {
            match (self.0, x) {
                (0, 27) => self.0 = 1,
                (0, 0..=8 | 11..=31 | 127) => {}
                (0, _) => out.push(x),
                (1, b'[') => self.0 = 2,
                (1, b']') => self.0 = 3,
                (1, b'(' | b')') => self.0 = 5,
                (1, _) => self.0 = 0,
                (2, 0x40..=0x7E) => self.0 = 0,
                (3, 7) => self.0 = 0,
                (3, 27) => self.0 = 4,
                (4 | 5, _) => self.0 = 0,
                _ => {}
            }
        }
        out
    }
}

// ------------------------------------------------------------------- sessions

fn heard(e: &Engine, id: i64, b: &[u8]) {
    let seq = {
        let mut t = e.terminals.0.lock().unwrap();
        let Some(s) = t.1.get_mut(&id) else { return };
        if let Some((_, f, strip)) = &mut s.log { let _ = f.write_all(&strip.text(b)); }
        s.show(b);
        s.seq
    };
    e.ctx.emit("net", "term", json!({ "id": id, "seq": seq }));
}
fn ended(e: &Engine, id: i64, why: &str) {
    let mut t = e.terminals.0.lock().unwrap();
    let Some(s) = t.1.get_mut(&id) else { return };
    if s.ended.is_empty() { s.ended = why.into() }
    s.seq += 1;
    (s.ssh, s.log) = (None, None);
    let seq = s.seq;
    drop(t);
    e.ctx.emit("net", "term", json!({ "id": id, "seq": seq, "ended": why }));
}
impl Session {
    fn show(&mut self, b: &[u8]) {
        if self.plain {
            let mut full = Vec::with_capacity(b.len() + 8);
            for &x in b { if x == b'\n' && self.last != b'\r' { full.push(b'\r') } full.push(x); self.last = x }
            self.screen.process(&full);
        } else { self.screen.process(b) }
        self.seq += 1;
    }
}

/// Carry bytes both ways until one side ends.
async fn carry(e: Arc<Engine>, id: i64, mut c: impl AsyncRead + AsyncWrite + Unpin, mut say: UnboundedReceiver<Say>, mut telnet: Option<Telnet>) -> String {
    let mut b = vec![0; 16384];
    loop {
        tokio::select! {
            r = c.read(&mut b) => match r {
                Ok(0) => return "The device closed the connection.".into(),
                Err(x) => return format!("The connection broke: {}", x.kind()),
                Ok(n) => match &mut telnet {
                    None => heard(&e, id, &b[..n]),
                    Some(t) => { let (text, back) = t.read(&b[..n]); if !back.is_empty() && c.write_all(&back).await.is_err() { return "The connection broke.".into() } if !text.is_empty() { heard(&e, id, &text) } }
                }
            },
            s = say.recv() => match s {
                None => return "Closed.".into(),
                Some(Say::Data(d)) => { let d = if telnet.is_some() { d.iter().flat_map(|b| if *b == 255 { vec![255, 255] } else { vec![*b] }).collect() } else { d }; if c.write_all(&d).await.is_err() || c.flush().await.is_err() { return "The connection broke.".into() } }
                Some(Say::Size(w, h)) => if let Some(t) = &mut telnet { t.size = (w, h); if t.told_size { let _ = c.write_all(&t.window()).await; } }
            }
        }
    }
}

pub async fn open(e: &Arc<Engine>, mut o: Open) -> AreaResult<Value> {
    o.host = o.host.trim().trim_start_matches('[').to_string();
    let (w, h) = (o.cols.unwrap_or(100).clamp(20, 400), o.rows.unwrap_or(30).clamp(5, 200));
    if o.kind != "serial" && o.host.is_empty() { return Err(AreaError::bad_request("Give the address of the device.")) }
    let port = o.port.or(match o.kind.as_str() { "ssh" => Some(22), "telnet" => Some(23), _ => None });
    let need_port = || port.ok_or_else(|| AreaError::bad_request("Give the port."));
    let (say, hear) = unbounded_channel();
    let mut ssh = None;
    let title;
    type Work = std::pin::Pin<Box<dyn Future<Output = String> + Send>>;
    let work: Box<dyn FnOnce(i64) -> Work + Send> = match o.kind.as_str() {
        "ssh" => {
            let (handle, user) = sign_in(e, &o, need_port()?).await?;
            title = format!("{user}@{}", o.host);
            let bad = |x: russh::Error| AreaError::new(502, "ssh", format!("{} gives no terminal: {x}", o.host));
            let mut ch = handle.channel_open_session().await.map_err(bad)?;
            ch.request_pty(false, "xterm-256color", w as u32, h as u32, 0, 0, &[]).await.map_err(bad)?;
            ch.request_shell(false).await.map_err(bad)?;
            let handle = Arc::new(handle);
            ssh = Some(handle.clone());
            let (e, mut hear) = (e.clone(), hear);
            Box::new(move |id| Box::pin(async move {
                let _keep = handle;
                loop {
                    tokio::select! {
                        m = ch.wait() => match m {
                            Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => heard(&e, id, &data),
                            Some(ChannelMsg::ExitStatus { exit_status }) => return if exit_status == 0 { "The session ended.".into() } else { format!("The session ended with number {exit_status}.") },
                            None | Some(ChannelMsg::Close) => return "The device closed the connection.".into(),
                            _ => {}
                        },
                        s = hear.recv() => match s {
                            None => return "Closed.".to_string(),
                            Some(Say::Data(d)) => if ch.data_bytes(d).await.is_err() { return "The connection broke.".into() },
                            Some(Say::Size(w, h)) => { let _ = ch.window_change(w as u32, h as u32, 0, 0).await; }
                        }
                    }
                }
            }))
        }
        "telnet" | "tcp" => {
            let port = need_port()?;
            let at = resolve(&o.host, port).await?;
            let c = tokio::time::timeout(Duration::from_secs(8), tokio::net::TcpStream::connect(at)).await.map_err(|_| slow(&o.host))?.map_err(|x| broken(&o.host, &x))?;
            let _ = c.set_nodelay(true);
            title = format!("{}:{port}", o.host);
            let t = (o.kind == "telnet").then(|| Telnet { size: (w, h), ..Default::default() });
            let e = e.clone();
            Box::new(move |id| Box::pin(carry(e, id, c, hear, t)))
        }
        "udp" => {
            let port = need_port()?;
            let at = resolve(&o.host, port).await?;
            let s = tokio::net::UdpSocket::bind(("0.0.0.0", 0)).await?;
            s.connect(at).await?;
            title = format!("{}:{port} UDP", o.host);
            let (e, mut hear) = (e.clone(), hear);
            Box::new(move |id| Box::pin(async move {
                let mut b = vec![0; 65536];
                loop {
                    tokio::select! {
                        r = s.recv(&mut b) => match r { Ok(n) => heard(&e, id, &b[..n]), Err(_) => heard(&e, id, b"\n(Nothing listens on this port.)\n") },
                        x = hear.recv() => match x { None => return "Closed.".to_string(), Some(Say::Data(d)) => { let _ = s.send(&d).await; } _ => {} }
                    }
                }
            }))
        }
        "serial" => {
            use serial2_tokio::{CharSize, FlowControl, Parity, SerialPort, Settings, StopBits};
            let bad = |t: &str| AreaError::bad_request(format!("{t} is not a setting of a serial port."));
            let baud = o.baud.unwrap_or(9600);
            let bits = match o.data_bits.unwrap_or(8) { 5 => CharSize::Bits5, 6 => CharSize::Bits6, 7 => CharSize::Bits7, 8 => CharSize::Bits8, x => return Err(bad(&format!("{x} data bits"))) };
            let stop = match o.stop_bits.unwrap_or(1) { 1 => StopBits::One, 2 => StopBits::Two, x => return Err(bad(&format!("{x} stop bits"))) };
            let parity = match o.parity.as_str() { "" | "none" => Parity::None, "odd" => Parity::Odd, "even" => Parity::Even, x => return Err(bad(x)) };
            let flow = match o.flow.as_str() { "" | "none" => FlowControl::None, "hardware" => FlowControl::RtsCts, "software" => FlowControl::XonXoff, x => return Err(bad(x)) };
            if o.path.trim().is_empty() { return Err(AreaError::bad_request("Choose a serial port.")) }
            let p = SerialPort::open(&o.path, |mut s: Settings| { s.set_raw(); s.set_baud_rate(baud)?; s.set_char_size(bits); s.set_stop_bits(stop); s.set_parity(parity); s.set_flow_control(flow); Ok(s) })
                .map_err(|x| AreaError::new(502, "serial", match x.kind() {
                    std::io::ErrorKind::PermissionDenied => format!("This user may not open {}. On Linux the user must be in the group \"dialout\".", o.path),
                    std::io::ErrorKind::NotFound => format!("There is no port {}. Is the adapter plugged in?", o.path),
                    _ => format!("{} could not be opened: {x}", o.path),
                }))?;
            title = format!("{} at {baud}", o.path.rsplit(['/', '\\']).next().unwrap_or(""));
            let e = e.clone();
            Box::new(move |id| Box::pin(carry(e, id, p, hear, None)))
        }
        _ => return Err(AreaError::bad_request("A terminal is ssh, telnet, tcp, udp or serial.")),
    };
    let plain = matches!(o.kind.as_str(), "tcp" | "udp" | "serial");
    let enter: &'static [u8] = match (o.enter.as_str(), o.kind.as_str()) { ("lf", _) => b"\n", ("cr", _) | ("", "ssh" | "serial") => b"\r", ("crlf" | "", _) => b"\r\n", _ => return Err(AreaError::bad_request("Enter sends cr, lf or crlf.")) };
    let (id, title, log_path) = {
        let mut t = e.terminals.0.lock().unwrap();
        let title = free_title(&title, |n| t.1.values().any(|s| s.title == n));
        let log = if o.log.unwrap_or(true) { log_file(&e.dir, &title) } else { None };
        let log_path = log.as_ref().map(|l| l.0.display().to_string());
        t.0 += 1;
        let id = t.0;
        t.1.insert(id, Session { kind: o.kind.clone(), title: title.clone(), model: o.model.clone(), screen: vt100::Parser::new(nz(h), nz(w), SCROLLBACK), seq: 0, size: (w, h), ended: String::new(), started: now(), enter, echo: o.echo.unwrap_or(plain), plain, last: 0, say, log, ssh, task: None });
        (id, title, log_path)
    };
    let me = e.clone();
    let work = work(id);
    let task = tokio::spawn(async move { let why = work.await; ended(&me, id, &why) });
    if let Some(s) = e.terminals.0.lock().unwrap().1.get_mut(&id) { s.task = Some(task.abort_handle()) }
    Ok(json!({ "id": id, "title": title, "log": log_path }))
}

/// Two terminals at one device must be told apart: the second one gets a number.
fn free_title(title: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(title) { return title.into() }
    (2..).map(|n| format!("{title} ({n})")).find(|t| !taken(t)).unwrap_or_default()
}
fn log_file(dir: &Path, title: &str) -> Option<(PathBuf, std::fs::File, Strip)> {
    let d = dir.join("logs");
    std::fs::create_dir_all(&d).ok()?;
    let name: String = title.chars().map(|c| if c.is_alphanumeric() || ".-@".contains(c) { c } else { '-' }).collect();
    let p = d.join(format!("{} {name}.txt", chrono::Local::now().format("%Y-%m-%d %H-%M-%S")));
    let mut o = std::fs::OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    Some((p.clone(), o.open(&p).ok()?, Strip::default()))
}

fn nz(n: u16) -> std::num::NonZeroU16 { std::num::NonZeroU16::new(n).unwrap_or(std::num::NonZeroU16::MIN) }

impl Terminals {
    fn with<R>(&self, id: i64, f: impl FnOnce(&mut Session) -> AreaResult<R>) -> AreaResult<R> {
        let mut t = self.0.lock().unwrap();
        f(t.1.get_mut(&id).ok_or_else(|| AreaError::not_found("This terminal is closed."))?)
    }
    pub fn list(&self) -> Value {
        let t = self.0.lock().unwrap();
        json!({ "terminals": t.1.iter().map(|(id, s)| json!({ "id": id, "kind": s.kind, "title": s.title, "model": s.model, "ended": s.ended, "started": s.started, "files": s.ssh.is_some() })).collect::<Vec<_>>() })
    }
    /// `text` goes out as it is; "\r" stands for Enter.
    pub fn send(e: &Engine, id: i64, text: &str) -> AreaResult<()> {
        let echo = e.terminals.with(id, |s| {
            if !s.ended.is_empty() { return Err(AreaError::conflict(s.ended.clone())) }
            let mut out = Vec::with_capacity(text.len() + 2);
            for b in text.bytes() { if b == b'\r' { out.extend_from_slice(s.enter) } else { out.push(b) } }
            s.say.send(Say::Data(out)).map_err(|_| AreaError::conflict("This terminal is closed."))?;
            if s.echo { s.show(text.replace('\r', "\r\n").as_bytes()); }
            Ok(s.echo.then_some(s.seq))
        })?;
        if let Some(seq) = echo { e.ctx.emit("net", "term", json!({ "id": id, "seq": seq })) }
        Ok(())
    }
    pub fn resize(&self, id: i64, w: u16, h: u16) -> AreaResult<()> {
        self.with(id, |s| {
            let (w, h) = (w.clamp(20, 400), h.clamp(5, 200));
            if s.size != (w, h) { s.size = (w, h); s.screen.set_size(nz(h), nz(w)); s.seq += 1; let _ = s.say.send(Say::Size(w, h)); }
            Ok(())
        })
    }
    pub fn close(&self, id: i64) {
        if let Some(s) = self.0.lock().unwrap().1.remove(&id) && let Some(t) = s.task { t.abort() }
    }
    /// The screen as lines of runs: text, ink, paper, marks (1 bold, 2 faint, 4 italic, 8 underlined, 16 the other way round).
    pub fn screen(&self, id: i64, back: usize) -> AreaResult<Value> {
        self.with(id, |s| {
            s.screen.screen_mut().set_scrollback(back);
            let v = s.screen.screen();
            let (rows, cols) = (v.size().0.get(), v.size().1.get());
            let ink = |c: vt100::Color| match c { vt100::Color::Default => Value::Null, vt100::Color::Idx(i) => json!(i), vt100::Color::Rgb(r, g, b) => json!(format!("#{r:02x}{g:02x}{b:02x}")) };
            let mut lines = vec![];
            for r in 0..rows {
                let mut runs: Vec<(String, vt100::Color, vt100::Color, u8)> = vec![];
                for c in 0..cols {
                    let Some(x) = v.cell(r, c) else { continue };
                    if x.is_wide_continuation() { continue }
                    let marks = x.bold() as u8 | (x.dim() as u8) << 1 | (x.italic() as u8) << 2 | (x.underline() as u8) << 3 | (x.inverse() as u8) << 4;
                    let t = if x.has_contents() { x.contents() } else { " " };
                    match runs.last_mut() { Some(l) if (l.1, l.2, l.3) == (x.fgcolor(), x.bgcolor(), marks) => l.0.push_str(t), _ => runs.push((t.into(), x.fgcolor(), x.bgcolor(), marks)) }
                }
                if let Some(l) = runs.last_mut() && l.2 == vt100::Color::Default && l.3 & 16 == 0 { l.0.truncate(l.0.trim_end().len()) }
                lines.push(runs.into_iter().filter(|r| !r.0.is_empty()).map(|r| json!([r.0, ink(r.1), ink(r.2), r.3])).collect::<Vec<_>>());
            }
            let (y, x) = v.cursor_position();
            let out = json!({ "id": id, "seq": s.seq, "rows": lines, "size": [cols, rows], "back": v.scrollback(), "history": v.scrollback_len(), "cursor": if v.hide_cursor() || back > 0 { Value::Null } else { json!([x, y]) }, "keys": v.application_cursor(), "paste": v.bracketed_paste(), "ended": s.ended });
            s.screen.screen_mut().set_scrollback(0);
            Ok(out)
        })
    }
    /// Everything on the screen and before it, as text.
    pub fn text(&self, id: i64, lines: usize) -> AreaResult<Value> {
        self.with(id, |s| {
            let mut all: Vec<String> = vec![];
            let (rows, cols) = (s.screen.screen().size().0.get(), s.screen.screen().size().1.get());
            let mut back = s.screen.screen().scrollback_len();
            while back > 0 { s.screen.screen_mut().set_scrollback(back); let n = back.min(rows as usize); all.extend(s.screen.screen().rows(0, cols).take(n)); back -= n }
            s.screen.screen_mut().set_scrollback(0);
            all.extend(s.screen.screen().rows(0, cols));
            while all.last().is_some_and(|l| l.trim().is_empty()) { all.pop(); }
            let from = all.len().saturating_sub(lines);
            Ok(json!({ "text": all[from..].join("\n"), "ended": s.ended }))
        })
    }
    pub fn ssh(&self, id: i64) -> AreaResult<Arc<Handle<Client>>> { self.with(id, |s| s.ssh.clone().ok_or_else(|| AreaError::unsupported("Files need an SSH connection that is open."))) }
}

// ----------------------------------------------------------- saved for later

pub fn ports() -> Value {
    let mut all: Vec<Value> = vec![];
    match serial2_tokio::SerialPort::available_ports() {
        Ok(p) => for p in p { let s = p.display().to_string(); let name = s.rsplit(['/', '\\']).next().unwrap_or("").to_string(); all.push(json!({ "path": s, "name": name, "usb": name.contains("USB") || name.contains("ACM") || name.contains("usb") })) },
        Err(x) => return json!({ "ports": [], "error": x.to_string() }),
    }
    all.sort_by_key(|p| (p["usb"] != true, p["name"].as_str().unwrap_or("").to_string()));
    json!({ "ports": all })
}
pub fn logs(dir: &Path) -> Value {
    let mut all: Vec<(String, u64, PathBuf)> = std::fs::read_dir(dir.join("logs")).into_iter().flatten().flatten().filter_map(|f| Some((f.file_name().to_string_lossy().into_owned(), f.metadata().ok()?.len(), f.path()))).filter(|f| f.0.ends_with(".txt")).collect();
    all.sort_by(|a, b| b.0.cmp(&a.0));
    json!({ "folder": dir.join("logs").display().to_string(), "logs": all.into_iter().take(300).map(|(n, s, p)| json!({ "name": n.trim_end_matches(".txt"), "size": s, "path": p.display().to_string() })).collect::<Vec<_>>() })
}
pub fn log_text(dir: &Path, name: &str) -> AreaResult<Value> {
    if name.contains(['/', '\\', '\0']) || name.starts_with('.') { return Err(AreaError::bad_request("This is not the name of a log.")) }
    let b = std::fs::read(dir.join("logs").join(format!("{name}.txt"))).map_err(|_| AreaError::not_found("This log is gone."))?;
    let from = b.len().saturating_sub(1 << 20);
    Ok(json!({ "text": String::from_utf8_lossy(&b[from..]), "cut": from > 0 }))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Saved { pub name: String, pub text: String }
type Commands = BTreeMap<String, Vec<Saved>>;
/// Commands a person keeps, for each model of device.
pub fn commands(dir: &Path) -> Commands { read_json(&dir.join("commands.json")).unwrap_or_default() }
pub fn command_set(dir: &Path, model: &str, name: &str, text: Option<&str>) -> AreaResult<Value> {
    let (model, name) = (model.trim(), name.trim());
    if name.is_empty() { return Err(AreaError::bad_request("Give the command a name.")) }
    let mut all = commands(dir);
    let list = all.entry(model.into()).or_default();
    list.retain(|c| c.name != name);
    if let Some(t) = text { if t.trim().is_empty() { return Err(AreaError::bad_request("Type the command.")) } list.push(Saved { name: name.into(), text: t.into() }) }
    if list.is_empty() { all.remove(model); }
    write_json(&dir.join("commands.json"), &all)?;
    Ok(json!({ "commands": all }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_terminals_have_one_name() {
        let open = ["admin@10.77.0.12", "admin@10.77.0.12 (2)"];
        assert_eq!(free_title("admin@10.77.0.12", |n| open.contains(&n)), "admin@10.77.0.12 (3)");
        assert_eq!(free_title("admin@10.77.0.12", |n| n == open[1]), "admin@10.77.0.12", "the first one was closed");
    }

    #[test]
    fn telnet_talks_and_shows_text() {
        let mut t = Telnet { size: (100, 30), ..Default::default() };
        let (text, back) = t.read(&[255, 251, 1, 255, 253, 31, 255, 253, 24, b'H', b'i', 255, 255, 255, 251, 99, 255]);
        assert_eq!(text, [b'H', b'i', 255]);
        assert_eq!(back, [255, 253, 1, 255, 251, 31, 255, 250, 31, 0, 100, 0, 30, 255, 240, 255, 251, 24, 255, 254, 99]);
        // The command goes on in the next packet.
        let (text, back) = t.read(&[250, 24, 1, 255, 240, b'!']);
        assert_eq!((text.as_slice(), back.as_slice()), (&b"!"[..], &b"\xff\xfa\x18\0XTERM\xff\xf0"[..]));
    }
    #[test]
    fn a_log_holds_only_text() {
        let mut s = Strip::default();
        let mut out = s.text(b"\x1b[1;32mlogin\x1b[0m: ok\r\n\x1b]0;title\x07next\x1b");
        out.extend(s.text(b"[2Jend"));
        assert_eq!(String::from_utf8(out).unwrap(), "login: ok\nnextend");
    }
}
