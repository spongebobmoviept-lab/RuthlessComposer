//! WattBox power outlets, over the protocol that the maker publishes (version 1.7: lines of
//! text on port 23).
//!
//! Nothing is switched without a yes, and never all outlets at once. A restart is done by the
//! box alone: the outlet comes on again even when the network itself hung on it.
use crate::engine::Engine;
use crate::http::{Login, broken, slow};
use crate::{logins, target};
use c4_ctx::{AreaError, AreaResult, Value, json};
use std::net::Ipv4Addr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const LIMIT: Duration = Duration::from_secs(5);

struct Line {
    s: TcpStream,
    host: String,
    got: String,
    /// Bytes of a Telnet command that are still to come.
    skip: u8,
}

impl Line {
    async fn open(e: &Engine, ip: Ipv4Addr) -> AreaResult<Line> {
        if !target::is_private(ip) {
            return Err(AreaError::new(403, "public_address", "Only a WattBox on a private network can be opened."));
        }
        let host = ip.to_string();
        let l = e.login("wattbox", &host).await?.ok_or_else(|| logins::needed(&host))?;
        e.tried("wattbox", &host, Line::sign_in(&host, &l).await).await
    }
    async fn sign_in(host: &str, l: &Login) -> AreaResult<Line> {
        let s = match tokio::time::timeout(LIMIT, TcpStream::connect((host, 23))).await {
            Ok(Ok(s)) => s,
            Ok(Err(x)) if x.kind() == std::io::ErrorKind::ConnectionRefused => return Err(AreaError::new(502, "closed", format!("{host} has no Telnet port open. A WattBox needs \"Telnet\" switched on in its settings, and older models do not have it."))),
            Ok(Err(x)) => return Err(broken(host, &x)),
            Err(_) => return Err(slow(host)),
        };
        let mut me = Line { s, host: host.into(), got: String::new(), skip: 0 };
        me.until(&["user", "login:"]).await?;
        me.send(&l.user).await?;
        me.until(&["pass"]).await?;
        me.send(&l.password).await?;
        // The words after it differ between versions, and some say nothing. A question now would
        // count as the next try when the password was wrong, so wait for the words first.
        let mut quiet = Duration::from_millis(1500);
        while let Ok(r) = tokio::time::timeout(quiet, me.more()).await {
            r?;
            quiet = Duration::from_millis(300);
        }
        let low = me.got.to_lowercase();
        if ["user", "login:", "invalid", "incorrect", "denied", "fail"].iter().any(|w| low.contains(w)) {
            return Err(logins::refused(host));
        }
        me.got.clear();
        match me.ask("?Model").await {
            Ok(Some(_)) => Ok(me),
            Ok(None) => Err(AreaError::new(502, "not_a_wattbox", format!("{host} let us in, but does not know the questions of a WattBox."))),
            Err(e) => Err(e),
        }
    }
    /// Read what is there now.
    async fn more(&mut self) -> AreaResult<()> {
        let mut b = [0; 2048];
        let n = self.s.read(&mut b).await.map_err(|x| broken(&self.host, &x))?;
        if n == 0 {
            return Err(AreaError::new(502, "broken_off", format!("{} closed the connection.", self.host)));
        }
        let mut text = vec![];
        for x in &b[..n] {
            match (self.skip, x) {
                (0, 255) => self.skip = 2,
                (0, _) => text.push(*x),
                _ => self.skip -= 1,
            }
        }
        self.got += &String::from_utf8_lossy(&text);
        if self.got.len() > 100_000 {
            return Err(AreaError::new(502, "not_a_wattbox", format!("{} does not speak like a WattBox.", self.host)));
        }
        Ok(())
    }
    /// Wait for a prompt with one of these words.
    async fn until(&mut self, words: &[&str]) -> AreaResult<()> {
        let end = tokio::time::Instant::now() + LIMIT;
        while !words.iter().any(|w| self.got.to_lowercase().contains(w)) {
            match tokio::time::timeout_at(end, self.more()).await {
                Ok(r) => r?,
                Err(_) => return Err(AreaError::new(502, "not_a_wattbox", format!("{} does not ask for a sign-in like a WattBox.", self.host))),
            }
        }
        self.got.clear();
        Ok(())
    }
    async fn send(&mut self, t: &str) -> AreaResult<()> {
        self.s.write_all(format!("{t}\n").as_bytes()).await.map_err(|x| broken(&self.host, &x))
    }
    /// The value after "=", or nothing when the box answers with an error: older boxes do not
    /// know every question.
    async fn ask(&mut self, q: &str) -> AreaResult<Option<String>> {
        self.send(q).await?;
        let name = q.split('=').next().unwrap_or(q);
        let end = tokio::time::Instant::now() + LIMIT;
        loop {
            while let Some(i) = self.got.find('\n') {
                let line = self.got[..i].trim().to_string();
                self.got.drain(..=i);
                if line.starts_with('#') {
                    return Ok(None);
                }
                if q.starts_with('!') && line.eq_ignore_ascii_case("ok") {
                    return Ok(Some(String::new()));
                }
                // "~..." comes by itself, and some terminals repeat what was typed.
                if line != q && let Some(v) = line.strip_prefix(name).and_then(|r| r.strip_prefix('=')) {
                    return Ok(Some(v.trim().to_string()));
                }
            }
            match tokio::time::timeout_at(end, self.more()).await {
                Ok(r) => r?,
                Err(_) => return Err(slow(&self.host)),
            }
        }
    }
}

fn numbers(t: &str) -> Vec<f64> {
    t.split(',').filter_map(|x| x.trim().parse().ok()).collect()
}
/// `{Router},{NAS, large}`.
fn names(t: &str) -> Vec<String> {
    t.trim().trim_start_matches('{').trim_end_matches('}').split("},{").map(|n| n.trim().to_string()).collect()
}

pub async fn sign_in(e: &Engine, ip: Ipv4Addr, l: Login, remember: bool) -> AreaResult<Value> {
    if !target::is_private(ip) {
        return Err(AreaError::new(403, "public_address", "Only a WattBox on a private network can be opened."));
    }
    // Tried once; only what works is kept.
    drop(Line::sign_in(&ip.to_string(), &l).await?);
    let kept = e.keep_login("wattbox", &ip.to_string(), l, remember).await;
    Ok(json!({ "ok": true, "kept": kept }))
}

pub async fn read(e: &Engine, ip: Ipv4Addr) -> AreaResult<Value> {
    let mut b = Line::open(e, ip).await?;
    let model = b.ask("?Model").await?;
    let name = b.ask("?Hostname").await?;
    let serial = b.ask("?Serial").await?;
    let firmware = b.ask("?Firmware").await?;
    let on = b.ask("?OutletStatus").await?.map(|t| numbers(&t)).unwrap_or_default();
    let called = b.ask("?OutletName").await?.map(|t| names(&t)).unwrap_or_default();
    let power = b.ask("?PowerStatus").await?.map(|t| numbers(&t)).filter(|p| p.len() >= 3);
    let auto = b.ask("?AutoReboot").await?.map(|t| t == "1");
    let ups = match b.ask("?UPSConnection").await?.as_deref() {
        Some("1") => b.ask("?UPSStatus").await?.map(|t| {
            let p: Vec<&str> = t.split(',').map(str::trim).collect();
            let at = |i: usize| p.get(i).copied().unwrap_or("");
            json!({ "charge": at(0).parse::<i64>().ok(), "load": at(1).parse::<i64>().ok(), "health": at(2), "power_lost": at(3).eq_ignore_ascii_case("true"), "minutes": at(4).parse::<i64>().ok() })
        }),
        _ => None,
    };
    let mut outlets = vec![];
    for (i, o) in on.iter().enumerate() {
        let n = i + 1;
        let p = b.ask(&format!("?OutletPowerStatus={n}")).await?.map(|t| numbers(&t)).filter(|p| p.len() >= 4);
        let at = |k: usize| p.as_ref().map(|p| p[k]);
        outlets.push(json!({ "outlet": n, "name": called.get(i).filter(|n| !n.is_empty()), "on": *o == 1.0, "watts": at(1), "amps": at(2), "volts": at(3) }));
    }
    Ok(json!({ "address": ip.to_string(), "model": model, "name": name, "serial": serial, "firmware": firmware, "auto_reboot": auto, "ups": ups, "outlets": outlets, "at": crate::device::now(),
        "power": power.map(|p| json!({ "amps": p[0], "watts": p[1], "volts": p[2], "safe": p.get(3).map(|s| *s == 1.0) })) }))
}

/// `what`: `restart`, `on` or `off`. Without `yes` it only says what would happen.
pub async fn set(e: &Engine, ip: Ipv4Addr, outlet: i64, what: &str, yes: bool) -> AreaResult<Value> {
    let action = match what {
        "restart" => "RESET",
        "on" => "ON",
        "off" => "OFF",
        _ => return Err(AreaError::bad_request("Say restart, on or off.")),
    };
    // 0 would mean every outlet at once.
    if outlet < 1 {
        return Err(AreaError::bad_request("Give the number of one outlet."));
    }
    let mut b = Line::open(e, ip).await?;
    let on = b.ask("?OutletStatus").await?.map(|t| numbers(&t)).unwrap_or_default();
    let called = b.ask("?OutletName").await?.map(|t| names(&t)).unwrap_or_default();
    let i = outlet as usize - 1;
    let Some(state) = on.get(i) else { return Err(AreaError::not_found(format!("This WattBox has no outlet {outlet}."))) };
    let name = called.get(i).filter(|n| !n.is_empty()).cloned().unwrap_or(format!("Outlet {outlet}"));
    if !yes {
        let does = match what {
            "restart" => "loses power for a moment and starts again",
            "off" => "loses power and stays off",
            _ => "gets power",
        };
        return Err(AreaError::conflict(format!("\"{name}\" (outlet {outlet}) {does}.")).with_detail(json!({ "confirm": "confirm", "outlet": outlet, "name": name, "on": *state == 1.0 })));
    }
    if b.ask(&format!("!OutletSet={outlet},{action}")).await?.is_none() {
        return Err(AreaError::new(502, "refused", format!("The WattBox did not do it. \"{name}\" may be set to \"always on\" or \"restart only\" in its settings.")));
    }
    if what != "restart" {
        // Look whether it happened.
        for _ in 0..8 {
            if b.ask("?OutletStatus").await?.map(|t| numbers(&t)).and_then(|o| o.get(i).copied()) == Some(if what == "on" { 1.0 } else { 0.0 }) {
                return Ok(json!({ "outlet": outlet, "name": name, "did": what }));
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        return Err(AreaError::new(502, "not_confirmed", format!("The WattBox said yes, but \"{name}\" still shows the old state.")));
    }
    Ok(json!({ "outlet": outlet, "name": name, "did": what }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_answers_of_the_document() {
        assert_eq!(names("{Router},{NAS, large},{}"), ["Router", "NAS, large", ""]);
        assert_eq!(numbers("60.00,600.00,110.00,1"), [60.0, 600.0, 110.0, 1.0]);
    }
}
