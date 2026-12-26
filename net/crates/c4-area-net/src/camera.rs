//! ONVIF cameras: what they are, their streams, a picture, moving them. The sign-in is typed
//! by a person; the password goes out as a digest (WS-UsernameToken), never as it is.
use crate::device::Device;
use crate::engine::Engine;
use crate::http::{Login, Request, Url};
use crate::logins::{self, needed, refused};
use crate::target;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use c4_ctx::{AreaError, AreaResult, Value, json};
use roxmltree::{Document, Node};
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::Mutex;
use std::time::Duration;

const DEVICE: &str = "http://www.onvif.org/ver10/device/wsdl";
const MEDIA: &str = "http://www.onvif.org/ver10/media/wsdl";
const PTZ: &str = "http://www.onvif.org/ver20/ptz/wsdl";
const SCHEMA: &str = "http://www.onvif.org/ver10/schema";

#[derive(Clone, Debug, Default, Serialize)]
pub struct Profile {
    pub token: String,
    pub name: String,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub kbit: u32,
    /// The video address, without a sign-in in it.
    pub stream: String,
    pub snapshot: String,
    pub ptz: bool,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct Camera {
    pub address: String,
    pub signed_in: bool,
    pub user: String,
    pub maker: String,
    pub model: String,
    pub firmware: String,
    pub serial: String,
    pub hardware: String,
    pub name: String,
    pub host_name: String,
    /// Seconds the clock of the camera is ahead of this computer. `None`: it did not say.
    pub clock_off: Option<i64>,
    pub clock: String,
    pub time_from: String,
    pub ptz: bool,
    pub profiles: Vec<Profile>,
    pub presets: Vec<(String, String)>,
    pub network: Vec<Net>,
    /// Parts that could not be read, with the reason: not the same as "it has none".
    pub missing: Vec<String>,
    /// Why the kept sign-in was not used.
    pub note: String,
    pub read_at: i64,
    #[serde(skip)]
    services: Services,
}
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Net {
    pub name: String,
    pub mac: String,
    pub address: String,
    pub prefix: Option<u8>,
    pub dhcp: Option<bool>,
    pub gateway: String,
    pub dns: String,
}
#[derive(Clone, Debug, Default)]
struct Services {
    media: String,
    ptz: String,
}

#[derive(Default)]
pub struct Cameras(pub Mutex<HashMap<String, Camera>>);

/// `PasswordDigest` of WS-UsernameToken: Base64(SHA-1(nonce + created + password)).
fn digest(nonce: &[u8], created: &str, password: &str) -> String {
    let mut h = Sha1::new();
    h.update(nonce);
    h.update(created.as_bytes());
    h.update(password.as_bytes());
    B64.encode(h.finalize())
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
/// `ahead`: how far the camera's clock is from ours. A token with another time is refused.
fn envelope(body: &str, login: Option<&Login>, ahead: i64) -> String {
    let head = login.map_or(String::new(), |l| {
        let nonce: [u8; 16] = rand::random();
        let created = (chrono::Utc::now() + chrono::Duration::seconds(ahead)).format("%Y-%m-%dT%H:%M:%S.000Z").to_string();
        format!(
            r#"<s:Header><Security s:mustUnderstand="1" xmlns="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-secext-1.0.xsd"><UsernameToken><Username>{}</Username><Password Type="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-username-token-profile-1.0#PasswordDigest">{}</Password><Nonce EncodingType="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-soap-message-security-1.0#Base64Binary">{}</Nonce><Created xmlns="http://docs.oasis-open.org/wss/2004/01/oasis-200401-wss-wssecurity-utility-1.0.xsd">{created}</Created></UsernameToken></Security></s:Header>"#,
            escape(&l.user),
            digest(&nonce, &created, &l.password),
            B64.encode(nonce)
        )
    });
    format!(r#"<?xml version="1.0" encoding="UTF-8"?><s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" xmlns:tt="{SCHEMA}">{head}<s:Body>{body}</s:Body></s:Envelope>"#)
}

fn child<'a>(n: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|c| c.tag_name().name() == name)
}
fn deep<'a>(n: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    n.descendants().find(|c| c.tag_name().name() == name)
}
fn text(n: Node, path: &str) -> String {
    path.split('/').try_fold(n, |n, p| deep(n, p)).and_then(|n| n.text()).unwrap_or("").trim().to_string()
}

/// One conversation with one camera.
struct Talk<'a> {
    host: String,
    login: Option<&'a Login>,
    ahead: i64,
}
impl Talk<'_> {
    /// The address a camera gives for its services may be an old one, or another device. The
    /// sign-in only ever goes to the camera it was typed for.
    fn here(&self, url: &str) -> AreaResult<Url> {
        let mut u = Url::parse(url)?;
        u.host = self.host.clone();
        Ok(u)
    }
    async fn ask(&self, url: &str, body: &str) -> AreaResult<String> {
        let q = envelope(body, self.login, self.ahead).into_bytes();
        let r = Request::post(self.here(url)?, "application/soap+xml; charset=utf-8", q).login(self.login).limit(Duration::from_secs(10)).send().await?;
        let t = r.text();
        if (200..300).contains(&r.status) && !t.is_empty() {
            return Ok(t);
        }
        let no = |s: &str| if self.login.is_some() { refused(s) } else { needed(s) };
        if matches!(r.status, 401 | 403) {
            return Err(no(&self.host));
        }
        let why = Document::parse(t.trim()).ok().map(|d| (d.descendants().filter(|n| n.tag_name().name() == "Value").filter_map(|n| n.text()).collect::<Vec<_>>().join(" "), text(d.root(), "Reason/Text")));
        if let Some((code, reason)) = why {
            if code.contains("NotAuthorized") || reason.to_lowercase().contains("not authorized") || code.contains("FailedAuthentication") {
                return Err(no(&self.host));
            }
            return Err(AreaError::new(502, "camera_refused", format!("The camera answered: {}", if reason.is_empty() { code } else { reason })));
        }
        Err(AreaError::new(502, "not_onvif", format!("{} answered with error {}. ONVIF may be switched off in the camera.", self.host, r.status)))
    }
}

pub(crate) fn private(host: &str) -> AreaResult<Ipv4Addr> {
    let ip: Ipv4Addr = host.trim().parse().map_err(|_| AreaError::bad_request("Give the IP address of the camera."))?;
    if target::is_private(ip) { Ok(ip) } else { Err(AreaError::new(403, "public_address", "Only cameras on a private network can be opened.")) }
}
fn where_is(e: &Engine, host: &str) -> String {
    let said = e.device(None, Some(host)).ok().and_then(|d: Device| d.fact(crate::device::ONVIF).map(str::to_string));
    said.unwrap_or_else(|| format!("http://{host}/onvif/device_service"))
}

/// Everything about one camera. Without a sign-in only what it tells everybody.
pub async fn read(e: &Engine, host: &str) -> AreaResult<Camera> {
    let host = private(host)?.to_string();
    let at = where_is(e, &host);
    let (mut c, mut note) = (None, String::new());
    match e.login("camera", &host).await {
        Ok(None) => {}
        Ok(Some(l)) => match e.tried("camera", &host, open(&at, &host, Some(&l)).await).await {
            Err(x) if x.code == logins::AGAIN => note = x.message,
            r => c = Some(r?),
        },
        Err(x) if x.code == logins::AGAIN => note = x.message,
        Err(x) => return Err(x),
    }
    let c = match c {
        Some(c) => c,
        // What it tells everybody, and why there is not more.
        None => Camera { note, ..open(&at, &host, None).await? },
    };
    e.cameras.0.lock().unwrap().insert(host, c.clone());
    Ok(c)
}

/// Try what was typed. Only when the camera accepts it is it kept.
pub async fn sign_in(e: &Engine, host: &str, login: Login, remember: bool) -> AreaResult<Value> {
    let host = private(host)?.to_string();
    let c = open(&where_is(e, &host), &host, Some(&login)).await?;
    if !c.signed_in {
        return Err(refused(&host));
    }
    let kept = e.keep_login("camera", &host, login, remember).await;
    e.cameras.0.lock().unwrap().insert(host, c.clone());
    Ok(json!({ "camera": c, "kept": kept }))
}
pub async fn sign_out(e: &Engine, host: &str) {
    e.forget_login("camera", host).await;
    e.cameras.0.lock().unwrap().remove(host);
}

async fn open(service: &str, host: &str, login: Option<&Login>) -> AreaResult<Camera> {
    let mut c = Camera { address: host.into(), read_at: crate::device::now(), ..Default::default() };
    // The clock may be asked without a sign-in, and is needed to sign in.
    let open = Talk { host: host.into(), login: None, ahead: 0 };
    let mut ahead = 0;
    match open.ask(service, &format!("<GetSystemDateAndTime xmlns=\"{DEVICE}\"/>")).await {
        Ok(t) => {
            if let Some((utc, from)) = read_clock(&t) {
                ahead = (utc - chrono::Utc::now().naive_utc()).num_seconds();
                (c.clock_off, c.clock, c.time_from) = (Some(ahead), utc.format("%Y-%m-%d %H:%M:%S UTC").to_string(), from);
            }
        }
        Err(e) if matches!(e.code.as_str(), "sign_in_needed" | "camera_refused") => {}
        Err(e) => return Err(e),
    }
    let t = Talk { host: host.into(), login, ahead };
    match t.ask(service, &format!("<GetDeviceInformation xmlns=\"{DEVICE}\"/>")).await {
        Ok(x) => {
            let d = parse(&x)?;
            let get = |k: &str| text(d.root(), k);
            (c.maker, c.model, c.firmware, c.serial, c.hardware) = (get("Manufacturer"), get("Model"), get("FirmwareVersion"), get("SerialNumber"), get("HardwareId"));
        }
        // Nobody signed in yet: that is a state, not a fault.
        Err(e) if e.code == "sign_in_needed" => return Ok(c),
        Err(e) => return Err(e),
    }
    if let Some(l) = login {
        (c.signed_in, c.user) = (true, l.user.clone());
    }
    let mut miss = |what: &str, e: AreaError| c.missing.push(format!("{what}: {}", e.message));

    match t.ask(service, &format!("<GetCapabilities xmlns=\"{DEVICE}\"><Category>All</Category></GetCapabilities>")).await {
        Ok(x) => {
            let d = parse(&x)?;
            c.services.media = text(d.root(), "Media/XAddr");
            c.services.ptz = text(d.root(), "PTZ/XAddr");
        }
        Err(e) => miss("Services", e),
    }
    match t.ask(service, &format!("<GetScopes xmlns=\"{DEVICE}\"/>")).await {
        Ok(x) => {
            let d = parse(&x)?;
            let all = d.descendants().filter(|n| n.tag_name().name() == "ScopeItem").filter_map(|n| n.text());
            c.name = all.filter_map(|s| s.split_once("onvif.org/name/")).map(|(_, v)| crate::discover::unescape(v)).next().unwrap_or_default();
        }
        Err(e) => miss("Name", e),
    }
    match t.ask(service, &format!("<GetHostname xmlns=\"{DEVICE}\"/>")).await {
        Ok(x) => c.host_name = text(parse(&x)?.root(), "HostnameInformation/Name"),
        Err(e) => miss("Host name", e),
    }
    match network(&t, service).await {
        Ok(n) => c.network = n,
        Err(e) => miss("Network settings", e),
    }
    if c.services.media.is_empty() {
        c.services.media = service.replace("device_service", "media_service");
    }
    match profiles(&t, &c.services.media).await {
        Ok((p, trouble)) => {
            c.profiles = p;
            if let Some(e) = trouble {
                miss("Video addresses", e)
            }
        }
        Err(e) => miss("Video", e),
    }
    c.ptz = !c.services.ptz.is_empty() && c.profiles.iter().any(|p| p.ptz);
    if c.ptz
        && let Some(p) = c.profiles.iter().find(|p| p.ptz)
        && let Ok(x) = t.ask(&c.services.ptz, &format!("<GetPresets xmlns=\"{PTZ}\"><ProfileToken>{}</ProfileToken></GetPresets>", escape(&p.token))).await
    {
        let d = parse(&x)?;
        c.presets = d.descendants().filter(|n| n.tag_name().name() == "Preset").filter_map(|n| Some((n.attribute("token")?.to_string(), text(n, "Name")))).collect();
    }
    Ok(c)
}

fn parse(x: &str) -> AreaResult<Document<'_>> {
    Document::parse(x.trim_start_matches('\u{feff}').trim()).map_err(|_| AreaError::new(502, "bad_reply", "The camera sent an answer that cannot be read."))
}

fn read_clock(x: &str) -> Option<(chrono::NaiveDateTime, String)> {
    let d = parse(x).ok()?;
    let u = deep(d.root(), "UTCDateTime")?;
    let n = |p: &str| text(u, p).parse::<u32>().ok();
    let day = chrono::NaiveDate::from_ymd_opt(n("Date/Year")? as i32, n("Date/Month")?, n("Date/Day")?)?;
    Some((day.and_hms_opt(n("Time/Hour")?, n("Time/Minute")?, n("Time/Second")?.min(59))?, text(d.root(), "DateTimeType")))
}

async fn network(t: &Talk<'_>, service: &str) -> AreaResult<Vec<Net>> {
    let x = t.ask(service, &format!("<GetNetworkInterfaces xmlns=\"{DEVICE}\"/>")).await?;
    let g = t.ask(service, &format!("<GetNetworkDefaultGateway xmlns=\"{DEVICE}\"/>")).await.unwrap_or_default();
    let n = t.ask(service, &format!("<GetDNS xmlns=\"{DEVICE}\"/>")).await.unwrap_or_default();
    let of = |x: &str, k: &str| Document::parse(x.trim()).ok().map(|d| d.descendants().filter(|n| n.tag_name().name() == k).filter_map(|n| n.text()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    let mut all = read_network(&x)?;
    for i in &mut all {
        (i.gateway, i.dns) = (of(&g, "IPv4Address"), of(&n, "IPv4Address"));
    }
    Ok(all)
}
fn read_network(x: &str) -> AreaResult<Vec<Net>> {
    let d = parse(x)?;
    let all = d.descendants().filter(|n| n.tag_name().name() == "NetworkInterfaces" && n.attribute("token").is_some());
    Ok(all
        .map(|n| {
            let v4 = deep(n, "IPv4");
            let from = v4.and_then(|v| child(v, "Config")).unwrap_or(n);
            let set = ["Manual", "FromDHCP", "LinkLocal"].iter().find_map(|k| deep(from, k)).unwrap_or(from);
            Net {
                name: text(n, "Info/Name"),
                mac: crate::vendor::tidy_mac(&text(n, "HwAddress")).unwrap_or_default(),
                address: text(set, "Address"),
                prefix: text(set, "PrefixLength").parse().ok(),
                dhcp: text(from, "DHCP").parse().ok(),
                ..Default::default()
            }
        })
        .collect())
}

fn read_profiles(x: &str) -> AreaResult<Vec<Profile>> {
    let d = parse(x)?;
    let all = d.descendants().filter(|n| n.tag_name().name() == "Profiles" && n.attribute("token").is_some());
    Ok(all
        .map(|n| {
            let v = deep(n, "VideoEncoderConfiguration");
            let num = |p: &str| v.map_or(0.0, |v| text(v, p).parse::<f32>().unwrap_or(0.0)) as u32;
            Profile {
                token: n.attribute("token").unwrap_or("").into(),
                name: child(n, "Name").and_then(|n| n.text()).unwrap_or("").trim().into(),
                codec: v.map_or(String::new(), |v| text(v, "Encoding")),
                width: num("Resolution/Width"),
                height: num("Resolution/Height"),
                fps: num("RateControl/FrameRateLimit"),
                kbit: num("RateControl/BitrateLimit"),
                ptz: child(n, "PTZConfiguration").is_some(),
                ..Default::default()
            }
        })
        .collect())
}
async fn profiles(t: &Talk<'_>, media: &str) -> AreaResult<(Vec<Profile>, Option<AreaError>)> {
    let mut all = read_profiles(&t.ask(media, &format!("<GetProfiles xmlns=\"{MEDIA}\"/>")).await?)?;
    let mut trouble = None;
    for p in all.iter_mut().take(12) {
        let token = escape(&p.token);
        let q = format!("<GetStreamUri xmlns=\"{MEDIA}\"><StreamSetup><tt:Stream>RTP-Unicast</tt:Stream><tt:Transport><tt:Protocol>RTSP</tt:Protocol></tt:Transport></StreamSetup><ProfileToken>{token}</ProfileToken></GetStreamUri>");
        match t.ask(media, &q).await {
            Ok(x) => p.stream = tidy_stream(&text(parse(&x)?.root(), "Uri"), &t.host),
            Err(e) => trouble = Some(e),
        }
        if let Ok(x) = t.ask(media, &format!("<GetSnapshotUri xmlns=\"{MEDIA}\"><ProfileToken>{token}</ProfileToken></GetSnapshotUri>")).await {
            p.snapshot = text(parse(&x)?.root(), "Uri");
        }
    }
    Ok((all, trouble))
}
/// Some cameras write a sign-in, or an old address, into the address they give out.
fn tidy_stream(uri: &str, host: &str) -> String {
    let Some(rest) = uri.strip_prefix("rtsp://") else { return uri.to_string() };
    let cut = rest.find(['/', '?']).unwrap_or(rest.len());
    let (place, path) = rest.split_at(cut);
    let place = place.rsplit('@').next().unwrap_or(place);
    let port = place.rsplit_once(':').map_or(String::new(), |(_, p)| format!(":{p}"));
    format!("rtsp://{host}{port}{path}")
}

/// Read before, or read now.
async fn known(e: &Engine, host: &str) -> AreaResult<Camera> {
    let have = e.cameras.0.lock().unwrap().get(host).cloned();
    match have {
        Some(c) => Ok(c),
        None => read(e, host).await,
    }
}

/// One picture: its type and its bytes.
pub async fn snapshot(e: &Engine, host: &str, profile: Option<&str>) -> AreaResult<(String, Vec<u8>)> {
    let host = private(host)?.to_string();
    let c = known(e, &host).await?;
    let login = e.login("camera", &host).await?;
    let p = c.profiles.iter().filter(|p| !p.snapshot.is_empty()).find(|p| profile.is_none_or(|w| p.token == w));
    let Some(p) = p else {
        return Err(if c.signed_in { AreaError::unsupported("This camera does not offer single pictures.") } else { needed(&host) });
    };
    let t = Talk { host: host.clone(), login: login.as_ref(), ahead: 0 };
    let r = Request::get(t.here(&p.snapshot)?).login(login.as_ref()).most(12 << 20).limit(Duration::from_secs(10)).follow(1).send().await?;
    as_picture(r, &host, login.is_some())
}
/// The picture in an answer: its type and its bytes. `signed`: a sign-in went with the question.
pub(crate) fn as_picture(r: crate::http::Reply, host: &str, signed: bool) -> AreaResult<(String, Vec<u8>)> {
    match r.status {
        200 => {}
        401 | 403 => return Err(if signed { refused(host) } else { needed(host) }),
        s => return Err(AreaError::new(502, "camera_refused", format!("The camera sent no picture (error {s})."))),
    }
    let kind = match r.body.as_slice() {
        [0xFF, 0xD8, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        _ => return Err(AreaError::new(502, "bad_reply", "What the camera sent is not a picture.")),
    };
    Ok((kind.into(), r.body))
}

/// Move: `left`, `right`, `up`, `down`, `in`, `out`, `stop`, `home`, or a preset.
pub async fn ptz(e: &Engine, host: &str, profile: Option<&str>, go: &str, speed: f32, preset: Option<&str>) -> AreaResult<()> {
    let host = private(host)?.to_string();
    let c = known(e, &host).await?;
    if !c.ptz {
        return Err(AreaError::unsupported("This camera cannot be moved from here."));
    }
    let login = e.login("camera", &host).await?;
    let t = Talk { host, login: login.as_ref(), ahead: c.clock_off.unwrap_or(0) };
    let p = c.profiles.iter().find(|p| profile.map_or(p.ptz, |w| p.token == w)).map(|p| escape(&p.token)).unwrap_or_default();
    let v = speed.clamp(0.05, 1.0);
    let (x, y, z) = match go {
        "left" => (-v, 0.0, 0.0),
        "right" => (v, 0.0, 0.0),
        "up" => (0.0, v, 0.0),
        "down" => (0.0, -v, 0.0),
        "in" => (0.0, 0.0, v),
        "out" => (0.0, 0.0, -v),
        "stop" | "home" | "preset" => (0.0, 0.0, 0.0),
        _ => return Err(AreaError::bad_request("A camera moves left, right, up, down, in or out, or to home or a preset.")),
    };
    let body = match go {
        "stop" => format!("<Stop xmlns=\"{PTZ}\"><ProfileToken>{p}</ProfileToken><PanTilt>true</PanTilt><Zoom>true</Zoom></Stop>"),
        "home" => format!("<GotoHomePosition xmlns=\"{PTZ}\"><ProfileToken>{p}</ProfileToken></GotoHomePosition>"),
        "preset" => format!("<GotoPreset xmlns=\"{PTZ}\"><ProfileToken>{p}</ProfileToken><PresetToken>{}</PresetToken></GotoPreset>", escape(preset.ok_or_else(|| AreaError::bad_request("Which preset?"))?)),
        // It stops by itself after five seconds, also when the "stop" never arrives.
        _ if z != 0.0 => format!("<ContinuousMove xmlns=\"{PTZ}\"><ProfileToken>{p}</ProfileToken><Velocity><tt:Zoom x=\"{z}\"/></Velocity><Timeout>PT5S</Timeout></ContinuousMove>"),
        _ => format!("<ContinuousMove xmlns=\"{PTZ}\"><ProfileToken>{p}</ProfileToken><Velocity><tt:PanTilt x=\"{x}\" y=\"{y}\"/></Velocity><Timeout>PT5S</Timeout></ContinuousMove>"),
    };
    t.ask(&c.services.ptz, &body).await.map(|_| ())
}

/// The video of a found camera to play, and its sign-in: the profile that was asked for, or a small one that is large
/// enough to look at, or with `large` the largest.
pub async fn stream(e: &Engine, host: &str, profile: Option<&str>, large: bool) -> AreaResult<(String, Option<Login>)> {
    let host = private(host)?.to_string();
    let c = known(e, &host).await?;
    let login = e.login("camera", &host).await?;
    match choose(&c.profiles, profile, large) {
        Some(p) => Ok((p.stream.clone(), login)),
        None if !c.signed_in => Err(needed(&host)),
        None => Err(AreaError::unsupported(if profile.is_some() { "This camera has no such video." } else { "This camera gives no video address." })),
    }
}
fn choose<'a>(all: &'a [Profile], profile: Option<&str>, large: bool) -> Option<&'a Profile> {
    let all: Vec<&Profile> = all.iter().filter(|p| p.stream.starts_with("rtsp://")).collect();
    if let Some(t) = profile {
        return all.into_iter().find(|p| p.token == t);
    }
    let fits: Vec<&Profile> = all.iter().copied().filter(|p| p.codec == "H264").collect();
    let fits = if fits.is_empty() { all } else { fits };
    let most = fits.iter().copied().max_by_key(|p| p.width);
    if large { most } else { fits.iter().copied().filter(|p| p.width >= 480).min_by_key(|p| p.width).or(most) }
}

/// The video address tested step by step, with the sign-in of the camera.
pub async fn stream_test(e: &Engine, url: &str, seconds: u64) -> AreaResult<crate::rtsp::Test> {
    let (host, port) = crate::rtsp::parse(url)?;
    let at = crate::http::resolve(&host, port).await?;
    if let std::net::SocketAddr::V4(a) = at
        && !target::is_private(*a.ip())
    {
        return Err(AreaError::new(403, "public_address", "Only cameras on a private network can be tested."));
    }
    let login = e.login("camera", &host).await?;
    crate::rtsp::test(url, login.as_ref(), Duration::from_secs(seconds.clamp(1, 30))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_digest_is_the_one_of_the_onvif_guide() {
        // From the ONVIF Application Programmer's Guide, section on WS-UsernameToken.
        let nonce = B64.decode("LKqI6G/AikKCQrN0zqZFlg==").unwrap();
        assert_eq!(digest(&nonce, "2010-09-16T07:50:45Z", "userpassword"), "tuOSpGlFlIXsozq4HFNeeGeFLEI=");
    }

    #[test]
    fn the_password_is_not_in_the_message() {
        let x = envelope("<x/>", Some(&Login { user: "a&b".into(), password: "made-up-word".into() }), 0);
        assert!(!x.contains("made-up-word") && x.contains("a&amp;b"));
        assert!(Document::parse(&x).is_ok());
        assert!(!envelope("<x/>", None, 0).contains("Header"));
    }

    #[test]
    fn the_smaller_video_that_can_be_played() {
        let p = |token: &str, codec: &str, width| Profile { token: token.into(), codec: codec.into(), width, stream: "rtsp://10.77.0.20/x".into(), ..Default::default() };
        let all = [p("4k", "H265", 3840), p("main", "H264", 2560), p("sub", "H264", 640), p("tiny", "H264", 320), Profile { stream: "http://10.77.0.20/x".into(), ..p("web", "H264", 640) }];
        let of = |all: &[Profile], profile, large| choose(all, profile, large).map(|p| p.token.clone());
        assert_eq!((of(&all, None, false).as_deref(), of(&all, None, true).as_deref(), of(&all, Some("4k"), false).as_deref()), (Some("sub"), Some("main"), Some("4k")));
        assert_eq!((of(&all[..1], None, false).as_deref(), of(&all[3..], None, false).as_deref()), (Some("4k"), Some("tiny")), "only that one is there");
        assert_eq!((of(&all, Some("web"), false), of(&[], None, true)), (None, None));
    }

    #[test]
    fn stream_addresses_lose_the_sign_in() {
        assert_eq!(tidy_stream("rtsp://viewer:made-up@192.168.1.64:8554/ch1?x=1", "10.77.0.20"), "rtsp://10.77.0.20:8554/ch1?x=1");
        assert_eq!(tidy_stream("rtsp://192.168.1.64", "10.77.0.20"), "rtsp://10.77.0.20");
    }

    #[test]
    fn reads_the_clock_and_the_network() {
        let x = "<E><SystemDateAndTime><DateTimeType>NTP</DateTimeType><UTCDateTime><Time><Hour>7</Hour><Minute>5</Minute><Second>9</Second></Time><Date><Year>2026</Year><Month>12</Month><Day>23</Day></Date></UTCDateTime></SystemDateAndTime></E>";
        let (t, from) = read_clock(x).unwrap();
        assert_eq!((t.to_string().as_str(), from.as_str()), ("2026-12-23 07:05:09", "NTP"));
        let x = "<E><NetworkInterfaces token='eth0'><Info><Name>eth0</Name><HwAddress>bc:ad:28:00:00:01</HwAddress></Info><IPv4><Enabled>true</Enabled><Config><Manual><Address>10.77.0.20</Address><PrefixLength>24</PrefixLength></Manual><DHCP>false</DHCP></Config></IPv4></NetworkInterfaces></E>";
        let n = &read_network(x).unwrap()[0];
        assert_eq!((n.address.as_str(), n.prefix, n.dhcp), ("10.77.0.20", Some(24), Some(false)));
    }
}
