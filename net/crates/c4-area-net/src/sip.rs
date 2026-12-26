//! Can a phone or a door station sign in to this SIP server, and does a call get through?
//!
//! `test` changes nothing: it asks whether the server is there, and signs in with a question
//! ("who is signed in with this name?") that takes no place on the server.
//!
//! `call` makes a call that no person can hear: only to the name that this test itself has
//! signed in for a minute, only when nobody else is signed in with it, and our own side always
//! answers "busy". Nothing is ever picked up, and a call that rings anywhere is taken back.
use crate::http::{Login, authorize};
use crate::sys;
use c4_ctx::{AreaError, AreaResult, Value, json};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};

pub struct Ask {
    pub server: String,
    pub port: u16,
    pub tcp: bool,
    /// The part after the "@" when it is not the server.
    pub domain: String,
    pub login: Option<Login>,
}

enum Wire {
    Udp(UdpSocket),
    Tcp(TcpStream, Vec<u8>),
}

/// One message, a question or an answer.
#[derive(Debug, Clone, Default)]
struct Message {
    /// `INVITE sip:.. SIP/2.0` or `SIP/2.0 200 OK`.
    first: String,
    headers: Vec<(String, String)>,
}
impl Message {
    fn read(b: &[u8]) -> Option<Message> {
        let t = String::from_utf8_lossy(b);
        let head = t.split("\r\n\r\n").next()?;
        let mut lines = head.split("\r\n");
        let first = lines.next()?.trim().to_string();
        if !first.contains("SIP/2.0") {
            return None;
        }
        let mut headers: Vec<(String, String)> = vec![];
        for l in lines {
            // A line that starts with a space goes on from the last one.
            if l.starts_with([' ', '\t']) && let Some(h) = headers.last_mut() {
                h.1 += &format!(" {}", l.trim());
                continue;
            }
            let Some((k, v)) = l.split_once(':') else { continue };
            // Every header has a short form.
            let k = match k.trim().to_ascii_lowercase().as_str() { "v" => "via".into(), "f" => "from".into(), "t" => "to".into(), "i" => "call-id".into(), "m" => "contact".into(), "l" => "content-length".into(), k => k.to_string() };
            headers.push((k, v.trim().to_string()));
        }
        Some(Message { first, headers })
    }
    fn all<'a>(&'a self, k: &'a str) -> impl Iterator<Item = &'a str> {
        self.headers.iter().filter(move |h| h.0 == k).map(|h| h.1.as_str())
    }
    fn get(&self, k: &str) -> &str {
        self.headers.iter().find(|h| h.0 == k).map_or("", |h| &h.1)
    }
    /// The number of an answer; nothing for a question.
    fn code(&self) -> Option<u16> {
        self.first.strip_prefix("SIP/2.0 ")?.split(' ').next()?.parse().ok()
    }
    fn reason(&self) -> &str {
        self.first.splitn(3, ' ').nth(2).unwrap_or("")
    }
    /// Who is signed in: `"Door" <sip:door@10.0.0.7:5060>;expires=300`, several in one line too.
    fn contacts(&self) -> Vec<String> {
        let mut out = vec![];
        for line in self.all("contact") {
            let (mut quoted, mut angle, mut one) = (false, false, String::new());
            for c in line.chars() {
                match c {
                    '"' => quoted = !quoted,
                    '<' => angle = true,
                    '>' => angle = false,
                    ',' if !quoted && !angle => {
                        out.push(std::mem::take(&mut one));
                        continue;
                    }
                    _ => {}
                }
                one.push(c);
            }
            out.push(one);
        }
        out.into_iter().map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect()
    }
}

struct Phone {
    wire: Wire,
    server: SocketAddr,
    me: SocketAddrV4,
    tcp: bool,
    domain: String,
    login: Option<Login>,
    /// Goes into our contact, so that we know it again whatever a router does to the address.
    mark: String,
    seq: u32,
    /// Questions from the other side that came while we waited for an answer.
    calls: Vec<Message>,
}
fn word(n: usize) -> String {
    hex::encode(rand::random::<[u8; 16]>())[..n].to_string()
}

impl Phone {
    async fn open(a: &Ask) -> AreaResult<Phone> {
        let server = crate::http::resolve(&a.server, a.port).await?;
        let ip = match server { SocketAddr::V4(s) => *s.ip(), _ => return Err(AreaError::unsupported("Only servers with an IPv4 address are tested.")) };
        let from = sys::source_for(ip).unwrap_or(Ipv4Addr::UNSPECIFIED);
        let closed = || AreaError::new(502, "closed", format!("Nothing answers on port {} ({}) of {}.", a.port, if a.tcp { "TCP" } else { "UDP" }, a.server));
        let (wire, port) = if a.tcp {
            let s = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(server)).await.map_err(|_| closed())?.map_err(|_| closed())?;
            let p = s.local_addr().map(|l| l.port()).unwrap_or(5060);
            (Wire::Tcp(s, vec![]), p)
        } else {
            let s = UdpSocket::bind((from, 0)).await.map_err(|e| AreaError::internal(format!("No port is free: {e}")))?;
            let p = s.local_addr().map(|l| l.port()).unwrap_or(5060);
            (Wire::Udp(s), p)
        };
        let domain = if a.domain.is_empty() { a.server.clone() } else { a.domain.clone() };
        Ok(Phone { wire, server, me: SocketAddrV4::new(from, port), tcp: a.tcp, domain, login: a.login.clone(), mark: word(10), seq: 0, calls: vec![] })
    }
    async fn send(&mut self, t: &str) -> AreaResult<()> {
        let broken = |e: std::io::Error| AreaError::new(502, "broken_off", format!("The connection to the server broke: {e}"));
        match &mut self.wire {
            Wire::Udp(s) => s.send_to(t.as_bytes(), self.server).await.map(|_| ()).map_err(broken),
            Wire::Tcp(s, _) => s.write_all(t.as_bytes()).await.map_err(broken),
        }
    }
    /// The next message from the server. Nothing when the time is over.
    async fn next(&mut self, end: Instant) -> AreaResult<Option<Message>> {
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            match &mut self.wire {
                Wire::Udp(s) => {
                    let mut b = vec![0; 65_536];
                    match tokio::time::timeout(left, s.recv_from(&mut b)).await {
                        Err(_) => return Ok(None),
                        // "Port unreachable" comes back as an error of the socket.
                        Ok(Err(_)) => tokio::time::sleep(Duration::from_millis(50)).await,
                        Ok(Ok((n, from))) if from.ip() == self.server.ip() => if let Some(m) = Message::read(&b[..n]) { return Ok(Some(m)) },
                        Ok(Ok(_)) => {}
                    }
                }
                Wire::Tcp(s, got) => {
                    if let Some(i) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                        let m = Message::read(&got[..i + 4]);
                        let body = m.as_ref().and_then(|m| m.get("content-length").parse::<usize>().ok()).unwrap_or(0).min(1 << 20);
                        if got.len() >= i + 4 + body {
                            got.drain(..i + 4 + body);
                            if m.is_some() { return Ok(m) } else { continue }
                        }
                    }
                    let mut b = [0; 4096];
                    match tokio::time::timeout(left, s.read(&mut b)).await {
                        Err(_) => return Ok(None),
                        Ok(Ok(n)) if n > 0 => got.extend(&b[..n]),
                        _ => return Err(AreaError::new(502, "broken_off", "The server closed the connection.")),
                    }
                }
            }
        }
    }
    fn way(&self) -> &'static str {
        if self.tcp { "TCP" } else { "UDP" }
    }
    fn user(&self) -> &str {
        self.login.as_ref().map_or("test", |l| &l.user)
    }
    fn contact(&self) -> String {
        format!("<sip:{}@{};transport={};t={}>", self.user(), self.me, self.way().to_lowercase(), self.mark)
    }
    /// Ask, repeat when nothing comes (UDP), sign in when asked to. `more`: header lines.
    async fn ask(&mut self, method: &str, uri: &str, to: &str, more: &str, body: &str) -> AreaResult<Option<(Message, Dialog)>> {
        let (id, tag) = (format!("{}@{}", word(20), self.me.ip()), word(8));
        let mut auth = String::new();
        let mut tries = 0;
        loop {
            self.seq += 1;
            let d = Dialog { id: id.clone(), tag: tag.clone(), seq: self.seq, branch: format!("z9hG4bK{}", word(12)), uri: uri.into(), to: to.into() };
            let text = self.text(method, &d, &format!("{auth}{more}"), body);
            let Some(m) = self.answer(&text, &d, method).await? else { return Ok(None) };
            let code = m.code().unwrap_or(0);
            if !matches!(code, 401 | 407) || self.login.is_none() {
                return Ok(Some((m, d)));
            }
            if method == "INVITE" {
                self.ack(&d, &m).await?;
            }
            let (asked, header) = if code == 401 { ("www-authenticate", "Authorization") } else { ("proxy-authenticate", "Proxy-Authorization") };
            let asked: Vec<&str> = m.all(asked).collect();
            tries += 1;
            // Asked again after an answer: the password is wrong, unless only the number was old.
            if tries > 1 && !asked.iter().any(|a| a.to_ascii_lowercase().replace(' ', "").contains("stale=true")) || tries > 2 {
                return Ok(Some((m, d)));
            }
            let Some(a) = authorize(&asked, self.login.as_ref().unwrap(), method, uri) else { return Ok(Some((m, d))) };
            auth = format!("{header}: {a}\r\n");
        }
    }
    fn text(&self, method: &str, d: &Dialog, more: &str, body: &str) -> String {
        format!(
            "{method} {} SIP/2.0\r\nVia: SIP/2.0/{} {};branch={};rport\r\nMax-Forwards: 70\r\nFrom: <sip:{}@{}>;tag={}\r\nTo: {}\r\nCall-ID: {}\r\nCSeq: {} {method}\r\nUser-Agent: Network test\r\n{more}Content-Length: {}\r\n\r\n{body}",
            d.uri, self.way(), self.me, d.branch, self.user(), self.domain, d.tag, d.to, d.id, d.seq, body.len()
        )
    }
    /// The final answer to this question. Calls that come in meanwhile are kept.
    async fn answer(&mut self, text: &str, d: &Dialog, method: &str) -> AreaResult<Option<Message>> {
        let end = Instant::now() + Duration::from_secs(6);
        let mut wait = Duration::from_millis(500);
        // "100 Trying": it works on it. For a call that is not the answer yet: a question for the
        // password can still come.
        let mut trying = None;
        self.send(text).await?;
        loop {
            match self.next((Instant::now() + wait).min(end)).await? {
                Some(m) if m.code().is_none() => {
                    self.calls.push(m);
                    // Our own call is back here already: somebody has to answer it.
                    if let Some(t) = trying.take() {
                        return Ok(Some(t));
                    }
                }
                Some(m) if m.get("call-id") == d.id && m.get("cseq").starts_with(&format!("{} ", d.seq)) => {
                    let code = m.code().unwrap_or(0);
                    if code >= 200 || method == "INVITE" && (code > 100 || !self.calls.is_empty()) {
                        return Ok(Some(m));
                    }
                    wait = Duration::from_secs(4);
                    trying = Some(m);
                }
                Some(_) => {}
                None if Instant::now() >= end => return Ok(trying.filter(|_| method == "INVITE")),
                None => {
                    if !self.tcp && trying.is_none() {
                        self.send(text).await?;
                    }
                    wait *= 2;
                }
            }
        }
    }
    /// Every refused call has to be told that the refusal arrived.
    async fn ack(&mut self, d: &Dialog, m: &Message) -> AreaResult<()> {
        let d = Dialog { to: m.get("to").into(), ..d.clone() };
        let t = self.text("ACK", &d, "", "");
        self.send(&t).await
    }
    /// Our side of a call that comes in: always busy.
    async fn busy(&mut self, m: &Message) -> AreaResult<()> {
        let tag = word(8);
        let via: String = m.all("via").map(|v| format!("Via: {v}\r\n")).collect();
        let to = if m.get("to").contains("tag=") { m.get("to").to_string() } else { format!("{};tag={tag}", m.get("to")) };
        self.send(&format!("SIP/2.0 486 Busy Here\r\n{via}From: {}\r\nTo: {to}\r\nCall-ID: {}\r\nCSeq: {}\r\nContent-Length: 0\r\n\r\n", m.get("from"), m.get("call-id"), m.get("cseq"))).await
    }
}
#[derive(Clone)]
struct Dialog { id: String, tag: String, seq: u32, branch: String, uri: String, to: String }

fn step(what: &str, ok: Option<bool>, ms: Option<f32>, says: impl Into<String>) -> Value {
    json!({ "what": what, "ok": ok, "ms": ms, "says": says.into() })
}
/// Something to know, neither good nor bad.
fn fact(what: &str, says: impl Into<String>) -> Value {
    json!({ "what": what, "ok": null, "info": true, "says": says.into() })
}
fn since(t: Instant) -> Option<f32> {
    Some(t.elapsed().as_secs_f32() * 1000.0)
}
/// Why a sign-in or a call did not work, in plain words.
fn why(m: &Message) -> String {
    let c = m.code().unwrap_or(0);
    match c {
        401 | 407 => "The user name or the password is wrong.".into(),
        403 => "The server refuses this user (403). The password may be wrong, or this network is not allowed.".into(),
        404 => "The server does not know this user (404).".into(),
        408 | 504 => format!("The server got no answer from the next one ({c})."),
        480 => "The server says that nobody is there (480).".into(),
        488 | 606 => format!("The server does not accept this kind of call ({c})."),
        500..=599 => format!("The server has a problem of its own ({c} {}).", m.reason()),
        _ => format!("The server said {c} {}.", m.reason()),
    }
}

/// Is it there, and does the sign-in work? Nothing changes on the server.
pub async fn test(a: &Ask) -> AreaResult<Value> {
    let mut p = Phone::open(a).await?;
    let (steps, others, _) = sign_in(&mut p, a).await?;
    Ok(done(a, steps, others))
}
fn done(a: &Ask, steps: Vec<Value>, others: Option<Vec<String>>) -> Value {
    let bad = steps.iter().find(|s| s["ok"] == false);
    let text = match (bad, a.login.is_some()) {
        (Some(b), _) => b["says"].as_str().unwrap_or("").to_string(),
        (_, true) => "The server is there and the sign-in works.".into(),
        _ => "The server is there. Type a user name and a password to test the sign-in.".into(),
    };
    json!({ "server": a.server, "good": bad.is_none() && a.login.is_some(), "text": text, "steps": steps, "signed_in": others, "at": crate::device::now() })
}
/// The steps, who else is signed in with this name, and whether the sign-in worked.
async fn sign_in(p: &mut Phone, a: &Ask) -> AreaResult<(Vec<Value>, Option<Vec<String>>, bool)> {
    let mut steps = vec![];
    let base = format!("sip:{}", p.domain);
    let t = Instant::now();
    // Any answer says that it is there, also "I do not like this question".
    match p.ask("OPTIONS", &base, &format!("<{base}>"), "Accept: application/sdp\r\n", "").await? {
        Some((m, _)) => {
            let name = [m.get("server"), m.get("user-agent")].into_iter().find(|s| !s.is_empty()).map(|s| format!(" It calls itself {s}.")).unwrap_or_default();
            steps.push(step("Server", Some(true), since(t), format!("It answers.{name}")));
        }
        None => steps.push(step("Server", None, None, "It does not answer the usual question. Some servers never do.")),
    }
    if a.login.is_none() {
        if steps[0]["ok"].is_null() {
            steps[0] = step("Server", Some(false), None, format!("Nothing answers on port {} ({}).", a.port, p.way()));
        }
        return Ok((steps, None, false));
    }
    let who = format!("<sip:{}@{}>", p.user(), p.domain);
    let t = Instant::now();
    // Without a contact this only asks who is signed in.
    let Some((m, _)) = p.ask("REGISTER", &base, &who, "", "").await? else {
        steps.push(step("Sign-in", Some(false), None, format!("The server does not answer a sign-in on port {} ({}).", a.port, p.way())));
        return Ok((steps, None, false));
    };
    if m.code() != Some(200) {
        steps.push(step("Sign-in", Some(false), since(t), why(&m)));
        return Ok((steps, None, false));
    }
    let others = m.contacts();
    steps.push(step("Sign-in", Some(true), since(t), "User name and password are accepted."));
    steps.push(match others.len() {
        0 => fact("Others", "The server names no other device with this sign-in."),
        n => fact("Others", format!("{n} {} signed in with this name now.", if n == 1 { "device is" } else { "devices are" })),
    });
    Ok((steps, Some(others), true))
}

/// The same, and then a call to ourselves.
pub async fn call(a: &Ask) -> AreaResult<Value> {
    if a.login.is_none() {
        return Err(AreaError::bad_request("A test call needs a user name and a password."));
    }
    let mut p = Phone::open(a).await?;
    let (mut steps, others, ok) = sign_in(&mut p, a).await?;
    if !ok {
        return Ok(done(a, steps, others));
    }
    if others.as_ref().is_some_and(|o| !o.is_empty()) {
        steps.push(step("Test call", None, None, "Not made: it would ring at the device that is signed in with this name. Use a sign-in that nobody uses."));
        let mut v = done(a, steps, others);
        v["text"] = json!("The sign-in works. The test call was left out, because it would ring somewhere.");
        return Ok(v);
    }
    // Take the place for one minute.
    let base = format!("sip:{}", p.domain);
    let who = format!("<sip:{}@{}>", p.user(), p.domain);
    let contact = p.contact();
    let place = |s: u32| format!("Contact: {contact};expires={s}\r\nExpires: {s}\r\n");
    let r = p.ask("REGISTER", &base, &who, &place(60), "").await?;
    let list = r.as_ref().filter(|(m, _)| m.code() == Some(200)).map(|(m, _)| m.contacts());
    let ours = list.as_ref().and_then(|l| l.iter().find(|c| c.contains(&p.mark)).cloned());
    let result = match (&list, &ours) {
        (None, _) => step("Test call", None, None, format!("Not made: the server did not give us a place. {}", r.map_or("It did not answer.".into(), |(m, _)| why(&m)))),
        (Some(_), None) => step("Test call", None, None, "Not made: the server does not tell who is signed in, so the call could ring somewhere."),
        (Some(l), Some(_)) if l.len() > 1 => step("Test call", None, None, "Not made: another device signed in with this name just now."),
        (_, Some(c)) => {
            if !c.contains(&p.me.to_string()) {
                steps.push(step("Way back", None, None, "A router on the way changes the address inside the messages (often called SIP ALG). That breaks many calls."));
            }
            ring(&mut p, &who).await?
        }
    };
    steps.push(result);
    // Give the place back, whatever happened.
    if list.is_some() {
        let r = p.ask("REGISTER", &base, &who, &place(0), "").await?;
        let gone = r.is_some_and(|(m, _)| m.code() == Some(200) && !m.contacts().iter().any(|c| c.contains(&p.mark)));
        steps.push(if gone { step("Signed out", Some(true), None, "The server is as it was before.") } else { step("Signed out", None, None, "The server did not confirm it. Our place ends by itself within a minute.") });
    }
    let made = steps.iter().find(|s| s["what"] == "Test call").map(|s| s["ok"].clone()).unwrap_or_default();
    let mut v = done(a, steps, others);
    if made == true {
        v["text"] = json!("The sign-in works, and a call gets through in both directions.");
    } else if made.is_null() {
        v["text"] = json!("The sign-in works. The test call could not be made.");
    }
    Ok(v)
}

/// Call our own name. The call has to come back to us, and we say "busy".
async fn ring(p: &mut Phone, who: &str) -> AreaResult<Value> {
    let uri = who.trim_matches(['<', '>']).to_string();
    let ip = p.me.ip();
    let sdp = format!("v=0\r\no=- 1 1 IN IP4 {ip}\r\ns=test\r\nc=IN IP4 {ip}\r\nt=0 0\r\nm=audio 40000 RTP/AVP 0 8\r\na=rtpmap:0 PCMU/8000\r\na=rtpmap:8 PCMA/8000\r\na=inactive\r\n");
    let more = format!("Contact: {}\r\nAllow: INVITE, ACK, CANCEL, BYE\r\nContent-Type: application/sdp\r\n", p.contact());
    p.calls.clear();
    let t = Instant::now();
    let Some((mut m, d)) = p.ask("INVITE", &uri, who, &more, &sdp).await? else { return Ok(step("Test call", Some(false), None, "The server does not answer to a call.")) };
    let end = t + Duration::from_secs(8);
    let (mut came, mut cancelled) = (None, false);
    loop {
        // What came in: our own call. Always busy, whoever it is.
        for c in std::mem::take(&mut p.calls) {
            if c.first.starts_with("INVITE ") {
                came.get_or_insert(t.elapsed().as_secs_f32() * 1000.0);
                p.busy(&c).await?;
            }
        }
        if let Some(code) = m.code().filter(|c| *c >= 200) && m.get("call-id") == d.id && m.get("cseq").ends_with("INVITE") {
            if code >= 300 {
                p.ack(&d, &m).await?;
                return Ok(match came {
                    Some(ms) => step("Test call", Some(true), Some(ms), "The call went out, came back here, and was refused as busy. Nothing rang."),
                    None if cancelled => step("Test call", Some(false), None, "The server took the call, but it never came back here. A firewall between here and the server may hold it."),
                    None => step("Test call", Some(false), None, why(&m)),
                });
            }
            // Something picked up, such as a mailbox: hang up at once.
            let to = m.get("to").to_string();
            let ack = Dialog { to: to.clone(), branch: format!("z9hG4bK{}", word(12)), ..d.clone() };
            let t1 = p.text("ACK", &ack, "", "");
            p.send(&t1).await?;
            p.seq += 1;
            let bye = Dialog { to, seq: p.seq, branch: format!("z9hG4bK{}", word(12)), ..d.clone() };
            let t2 = p.text("BYE", &bye, "", "");
            p.answer(&t2, &bye, "BYE").await?;
            return Ok(step("Test call", came.map(|_| true), came, "The server itself picked up (a mailbox or a menu). It was hung up at once."));
        }
        match p.next(end.min(Instant::now() + Duration::from_millis(500))).await? {
            Some(n) if n.code().is_none() => p.calls.push(n),
            Some(n) if n.get("call-id") == d.id => m = n,
            Some(_) => {}
            None => {}
        }
        // It rings without us: that is somebody else. Or the time is over. Take it back.
        let strange = m.code() == Some(180) && came.is_none() && p.calls.is_empty() && t.elapsed() > Duration::from_secs(2);
        if !cancelled && (strange || t.elapsed() > Duration::from_secs(5)) {
            cancelled = true;
            let c = p.text("CANCEL", &d, "", "");
            p.send(&c).await?;
        }
        if Instant::now() >= end {
            return Ok(step("Test call", if came.is_some() { None } else { Some(false) }, came, if came.is_some() { "The call came back here, but the server did not say how it ended." } else { "The server took the call, but it never came back here." }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_messages() {
        let m = Message::read(b"SIP/2.0 200 OK\r\nv: SIP/2.0/UDP 10.77.0.50:5060;branch=z9\r\nm: \"Door, front\" <sip:door@10.77.0.62:5060;a=1,2>;expires=300, <sip:door@10.77.0.63>\r\nCSeq: 2\r\n REGISTER\r\n\r\n").unwrap();
        assert_eq!((m.code(), m.reason(), m.get("cseq")), (Some(200), "OK", "2 REGISTER"));
        let c = m.contacts();
        assert_eq!(c.len(), 2, "a comma in a name does not count: {c:?}");
        assert!(c[1].contains("10.77.0.63"));
        assert!(Message::read(b"HTTP/1.1 200 OK\r\n\r\n").is_none());
        assert_eq!(Message::read(b"INVITE sip:a@b SIP/2.0\r\n\r\n").unwrap().code(), None);
    }
}
