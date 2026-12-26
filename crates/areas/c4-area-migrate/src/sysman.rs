//! The System Manager of one controller, by its address: also of one that has no project any more, which the ops of the
//! area `tools` cannot name. One line, one answer, on port 5810 (TLS) or 5800 (plain) where that one is closed.
use c4_core::Identity;
use openssl::ssl::{SslConnector, SslFiletype, SslMethod, SslVerifyMode};
use std::{collections::BTreeMap, pin::Pin, time::Duration};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::{net::TcpStream, time::timeout};

const WAIT: Duration = Duration::from_secs(8);

trait Both: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Both for T {}

#[derive(Clone)]
pub struct Line { pub host: String, pub ports: (u16, u16), pub identity: Identity }
/// A controller as its System Manager tells it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told { pub version: String, pub timezone: String, pub services: BTreeMap<String, bool> }

impl Line {
    pub fn new(host: &str, identity: &Identity) -> Line { Line { host: host.into(), ports: (5810, 5800), identity: identity.clone() } }
    async fn tls(&self) -> Result<Box<dyn Both>, String> {
        let tcp = timeout(WAIT, TcpStream::connect((self.host.as_str(), self.ports.0))).await.map_err(|_| "it does not answer".to_string())?.map_err(|e| e.to_string())?;
        let ssl = || -> Result<_, openssl::error::ErrorStack> {
            let mut b = SslConnector::builder(SslMethod::tls_client())?;
            b.set_verify(SslVerifyMode::NONE);
            b.set_certificate_chain_file(&self.identity.cert_path)?;
            b.set_private_key_file(&self.identity.key_path, SslFiletype::PEM)?;
            let mut c = b.build().configure()?;
            c.set_verify_hostname(false);
            tokio_openssl::SslStream::new(c.into_ssl(&self.host)?, tcp)
        };
        let mut s = ssl().map_err(|_| "the certificate of this program could not be used".to_string())?;
        timeout(WAIT, Pin::new(&mut s).connect()).await.map_err(|_| "it does not answer".to_string())?.map_err(|e| e.to_string())?;
        Ok(Box::new(s))
    }
    async fn open(&self) -> Result<Box<dyn Both>, String> {
        if let Ok(s) = self.tls().await { return Ok(s) }
        match timeout(WAIT, TcpStream::connect((self.host.as_str(), self.ports.1))).await {
            Ok(Ok(s)) => Ok(Box::new(s)),
            Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => Err("it has no System Manager to ask. A controller needs half a minute after a start; a virtual one never has it".into()),
            _ => Err("it does not answer on the network".into()),
        }
    }
    /// Several lines on one connection.
    async fn ask(&self, lines: &[&str]) -> Result<Vec<String>, String> {
        let mut s = self.open().await?;
        let mut out = vec![];
        for l in lines { out.push(one(&mut s, l).await?) }
        let _ = s.write_all(b"QUIT\n").await;
        Ok(out)
    }
    pub async fn told(&self) -> Result<Told, String> {
        let a = self.ask(&["version", "status", "timezone"]).await?;
        Ok(Told { version: version(&a[0]).unwrap_or_default(), services: services(&a[1]), timezone: a[2].lines().next().unwrap_or("").trim().to_string() })
    }
    pub async fn services(&self) -> Result<BTreeMap<String, bool>, String> { Ok(services(&self.ask(&["status"]).await?[0])) }
    /// Turn one service on or off, and read back that it is.
    pub async fn set(&self, name: &str, on: bool) -> Result<(), String> {
        let line = format!("{} {name}", if on { "enable" } else { "disable" });
        let a = self.ask(&[&line, "status"]).await?;
        match services(&a[1]).get(name) {
            Some(now) if *now == on => Ok(()),
            Some(_) => Err(format!("{name} is still {}", if on { "off" } else { "on" })),
            None => Err(format!("it has no {name}")),
        }
    }
}

async fn one(s: &mut Box<dyn Both>, line: &str) -> Result<String, String> {
    s.write_all(format!("{line}\n").as_bytes()).await.map_err(|e| e.to_string())?;
    s.flush().await.map_err(|e| e.to_string())?;
    let (mut got, mut buf) = (Vec::new(), [0u8; 16384]);
    loop {
        match timeout(WAIT, s.read(&mut buf)).await {
            Err(_) => return Err(format!("it did not finish its answer to {line}")),
            Ok(Err(e)) => return Err(e.to_string()),
            Ok(Ok(0)) => return Err(format!("it closed the line at {line}")),
            Ok(Ok(n)) => got.extend_from_slice(&buf[..n]),
        }
        let t = String::from_utf8_lossy(&got);
        match t.trim_end().rsplit('\n').next().map(str::trim) {
            Some("OK") => return Ok(t.trim_end().trim_end_matches("OK").trim_end().to_string()),
            Some("ERROR") => return Err(format!("it refused {line}")),
            _ => {}
        }
    }
}
/// The line `system-version` of the list of packages.
fn version(t: &str) -> Option<String> {
    t.lines().find_map(|l| { let mut w = l.split_whitespace().skip_while(|w| *w != "system-version"); w.next()?; w.next().map(str::to_string) })
}
/// A table `NAME STATE`.
fn services(t: &str) -> BTreeMap<String, bool> {
    t.lines().filter_map(|l| { let mut w = l.split_whitespace(); Some((w.next()?.to_string(), match w.next()? { "enabled" => true, "disabled" => false, _ => return None })) }).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncBufReadExt, BufReader};

    pub struct Fake { pub services: BTreeMap<String, bool>, pub heard: Vec<String>, /** Says OK and does nothing. */ pub deaf: bool }
    /// A made-up System Manager on this computer.
    pub async fn fake(on: &[(&str, bool)], deaf: bool) -> (Line, Arc<Mutex<Fake>>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let f = Arc::new(Mutex::new(Fake { services: on.iter().map(|(n, o)| (n.to_string(), *o)).collect(), heard: vec![], deaf }));
        let at = f.clone();
        tokio::spawn(async move {
            while let Ok((s, _)) = l.accept().await {
                let at = at.clone();
                tokio::spawn(async move {
                    let (r, mut w) = s.into_split();
                    let mut lines = BufReader::new(r).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        let out = {
                            let mut f = at.lock().unwrap();
                            f.heard.push(line.clone());
                            let p: Vec<&str> = line.split(' ').collect();
                            match p[..] {
                                ["version"] => "||/ Name  Version\nii  system-version    4.3.0.766019-res   all   System Version\nOK\n".into(),
                                ["timezone"] => "America/Denver\nOK\n".into(),
                                ["status"] => format!("NAME STATE\n{}OK\n", f.services.iter().map(|(n, o)| format!("{n} {}\n", if *o { "enabled" } else { "disabled" })).collect::<String>()),
                                [v @ ("enable" | "disable"), n] => { if !f.deaf { if let Some(s) = f.services.get_mut(n) { *s = v == "enable" } } "OK\n".into() }
                                _ => return,
                            }
                        };
                        if w.write_all(String::as_bytes(&out)).await.is_err() { return }
                    }
                });
            }
        });
        (Line { host: "127.0.0.1".into(), ports: (1, port), identity: Identity::new("/nowhere/c.pem", "/nowhere/k.pem") }, f)
    }

    #[tokio::test]
    async fn a_controller_tells_its_version_and_services_and_a_change_is_read_back() {
        let (line, f) = fake(&[("director", true), ("broker", true)], false).await;
        let t = line.told().await.unwrap();
        assert_eq!((t.version.as_str(), t.timezone.as_str(), t.services["director"]), ("4.3.0.766019-res", "America/Denver", true));
        line.set("director", false).await.unwrap();
        assert!(!f.lock().unwrap().services["director"]);
        assert_eq!(line.set("zserver3", true).await.unwrap_err(), "it has no zserver3");
        let (line, _) = fake(&[("director", true)], true).await;
        assert_eq!(line.set("director", false).await.unwrap_err(), "director is still on");
    }
    #[tokio::test]
    async fn nobody_there_is_said_in_words() {
        let line = Line { host: "127.0.0.1".into(), ports: (1, 1), identity: Identity::new("/nowhere/c.pem", "/nowhere/k.pem") };
        assert!(line.told().await.unwrap_err().contains("no System Manager"));
    }
}
