//! Clock, source of the time, address and the snapshot of a real controller: what Composer's System Manager has on its pages
//! Time, Network and Logging.
//!
//! The lines were recorded from System Manager 2026.11.11 on 2026-12-25 (`date`, `time`, `ntp config`, snapshot), or stand
//! in the controller's own `net help`, and all were tried on a lab controller with OS 3.4.2. Learned there: the controller
//! takes **any** text as an address and says OK, so it is checked here; `net nameserver2 ""` clears it; what is set stands
//! beside what is in use until `net save`, `net apply`, `net restart`, and a changed address even until a reboot; and what was not saved belongs to the connection it was
//! set on, and goes with it.
//! Automatic addresses (`dhcp`) are in the help and were **not tried**.

use crate::sysline::{each, pairs, spot, talk, Spot};
use c4_ctx::c4_core::{ConnectOptions, ControllerRest};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use std::net::Ipv4Addr;
use std::time::Duration;

/// The lab controller took 31 s for 7 MB; a full one takes minutes.
const SNAPSHOT: Duration = Duration::from_secs(10 * 60);

fn no(m: impl Into<String>) -> AreaError { AreaError::conflict(m.into()) }
fn bad(m: impl Into<String>) -> AreaError { AreaError::bad_request(m.into()) }
/// All lines on one connection, each with a good answer. It stops at the first without one.
async fn all(at: &Spot, lines: &[String]) -> AreaResult<Vec<String>> {
    talk(at, &lines.iter().map(String::as_str).collect::<Vec<_>>()).await
}
fn lines(l: &[&str]) -> Vec<String> { l.iter().map(|s| s.to_string()).collect() }
/// The network port that counts: the cable, where there is one.
fn port(t: &str) -> AreaResult<String> {
    let l: Vec<&str> = t.lines().map(str::trim).filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric())).collect();
    l.iter().find(|n| **n == "eth0").or(l.first()).map(|s| s.to_string()).ok_or_else(|| no("The controller names no network port."))
}

// ------------------------------------------------------------------ clock

fn when(date: &str, time: &str) -> Option<NaiveDateTime> { Some(NaiveDate::parse_from_str(date.trim(), "%m/%d/%Y").ok()?.and_time(NaiveTime::parse_from_str(time.trim(), "%H:%M:%S").ok()?)) }
/// Two names of a zone that is the same one are told apart; then the person decides.
fn my_zone() -> String { iana_time_zone::get_timezone().unwrap_or_default() }
/// `server`: the controller takes the time from the internet and gives it to the others. `local`: its own clock. Anything
/// else is the address it asks.
fn source(t: &str) -> (&'static str, String) { match t.trim() { "server" => ("internet", String::new()), "local" => ("own", String::new()), a => ("server", a.strip_prefix("client").unwrap_or(a).trim().to_string()) } }

/// `controller_setup`: clock, source of the time, and the address: in use and stored.
pub async fn read(ctx: &Ctx, a: &Args) -> AreaResult {
    let at = spot(ctx, a).await?;
    let first = each(&at, &["net iface", "date", "time", "timezone", "ntp config", "net", "net real"]).await?;
    let take = |i: usize| first[i].clone().map_err(|e| no(format!("The controller did not tell it: {e}.")));
    let p = port(&take(0)?)?;
    let two = all(&at, &[format!("net iface {p}"), format!("net iface {p} real")]).await?;
    let zone = first[3].clone().unwrap_or_default().trim().to_string();
    let (date, time) = (take(1)?.trim().to_string(), take(2)?.trim().to_string());
    let (from, server) = source(&take(4)?);
    Ok(json!({
        "clock": clock(&date, &time, &zone, &my_zone(), chrono::Local::now().naive_local()),
        "source": from, "server": server, "port": p,
        "stored": address(&two[0], &take(5)?), "in_use": address(&two[1], &take(6)?),
    }))
}
fn clock(date: &str, time: &str, zone: &str, mine: &str, now: NaiveDateTime) -> Value {
    let same = zone.is_empty() || mine.is_empty() || zone == mine;
    let off = when(date, time).filter(|_| same).map(|t| (t - now).num_seconds());
    json!({ "date": date, "time": time, "zone": zone, "computer_zone": mine, "same_zone": same, "ahead_seconds": off })
}
fn address(iface: &str, names: &str) -> Value {
    let (i, n) = (pairs(iface), pairs(names));
    let get = |m: &std::collections::HashMap<String, String>, k: &str| m.get(k).cloned().unwrap_or_default();
    json!({ "automatic": get(&i, "type") == "dhcp", "address": get(&i, "address"), "netmask": get(&i, "netmask"), "gateway": get(&i, "gateway"), "mac": get(&i, "mac"),
        "dns_automatic": get(&n, "nstype") == "dhcp", "dns": (1..=3).map(|x| get(&n, &format!("nameserver{x}"))).filter(|s| !s.is_empty()).collect::<Vec<_>>(), "domain": get(&n, "domain") })
}

/// `controller_clock_set`: the clock of the controller, to this computer's time or to one that is given.
pub async fn set_clock(ctx: &Ctx, a: &Args) -> AreaResult {
    let at = spot(ctx, a).await?;
    let given = match (a.opt_str("date")?, a.opt_str("time")?) {
        (None, None) => None,
        (Some(d), Some(t)) => {
            let d = NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").map_err(|_| bad("The date is written like 2026-12-25."))?;
            let t = NaiveTime::parse_from_str(t.trim(), "%H:%M:%S").or_else(|_| NaiveTime::parse_from_str(t.trim(), "%H:%M")).map_err(|_| bad("The time is written like 17:30 or 17:30:00."))?;
            Some(d.and_time(t))
        }
        _ => return Err(bad("Give the date and the time, or neither for the time of this computer.")),
    };
    if given.is_none() {
        let zone = all(&at, &lines(&["timezone"])).await?[0].trim().to_string();
        if !zone.is_empty() && !my_zone().is_empty() && zone != my_zone() { return Err(no(format!("The controller is in the time zone {zone} and this computer in {}. Give the date and the time that is right there.", my_zone()))) }
    }
    ctx.before_change("set the clock", &at.name)?;
    let t = given.unwrap_or_else(|| chrono::Local::now().naive_local());
    all(&at, &[format!("date {}", t.format("%m/%d/%Y")), format!("time {}", t.format("%H:%M:%S"))]).await?;
    let now = all(&at, &lines(&["date", "time", "ntp config"])).await?;
    let is = when(&now[0], &now[1]).ok_or_else(|| no("The controller's clock could not be read back."))?;
    let off = (is - t).num_seconds();
    // Reading and setting takes some seconds.
    if !(-5..=60).contains(&off) { return Err(no(format!("The controller did not take it: its clock says {} {}.", now[0].trim(), now[1].trim()))) }
    let more = if source(&now[2]).0 == "own" { "" } else { " It keeps asking for the time by itself, so it may move again." };
    Ok(json!({ "date": now[0].trim(), "time": now[1].trim(), "note": format!("The clock of the controller says {} {}.{more}", now[0].trim(), now[1].trim()) }))
}

/// `controller_time_source`: where the controller gets the time.
pub async fn set_source(ctx: &Ctx, a: &Args) -> AreaResult {
    let (want, server) = (a.str("source")?.to_string(), a.str_or("server", "")?.trim().to_string());
    let line = match want.as_str() { "internet" => "ntp config server".to_string(), "own" => "ntp config local".into(), "server" => format!("ntp config client {}", host(&server)?), _ => return Err(bad("The source is internet, own or server.")) };
    let at = spot(ctx, a).await?;
    let was = source(&all(&at, &lines(&["ntp config"])).await?[0]);
    ctx.before_change("change where the time comes from", &at.name)?;
    all(&at, &[line]).await?;
    let now = source(&all(&at, &lines(&["ntp config"])).await?[0]);
    if now.0 != want || want == "server" && now.1 != server { return Err(no("The controller did not take it: it still gets the time as before.")) }
    let call = |s: &(&str, String)| { let mut v = json!({ "source": s.0, "server": s.1 }); if let Some(id) = at.id { v["id"] = json!(id) } json!([{ "area": "tools", "op": "controller_time_source", "args": v }]) };
    Ok(json!({ "source": now.0, "server": now.1, "undo": call(&was), "redo": call(&now) }))
}
/// A name or an address, and nothing that would be another word of the line.
fn host(t: &str) -> AreaResult<&str> {
    if t.is_empty() || t.len() > 253 || t.starts_with('-') || matches!(t, "server" | "local" | "alt" | "client") || !t.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c)) { return Err(bad("Write the name or the address of the time server, like pool.ntp.org.")) }
    if t.chars().all(|c| c.is_ascii_digit() || c == '.') && t.parse::<Ipv4Addr>().is_err() { return Err(bad(format!("{t} is not an address."))) }
    Ok(t)
}

// ------------------------------------------------------------------ address

/// What is to be stored. The controller would take any nonsense.
#[derive(Clone, Debug, PartialEq)]
struct Plan { automatic: bool, address: String, netmask: String, gateway: String, dns_automatic: bool, dns: Vec<String>, domain: String }
impl Plan {
    fn stored(v: &Value) -> Plan {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        Plan { automatic: v["automatic"] == true, address: s("address"), netmask: s("netmask"), gateway: s("gateway"), dns_automatic: v["dns_automatic"] == true, dns: v["dns"].as_array().into_iter().flatten().filter_map(|d| d.as_str().map(str::to_string)).collect(), domain: s("domain") }
    }
    fn check(&self) -> AreaResult<()> {
        let ip = |what: &str, t: &str| t.parse::<Ipv4Addr>().ok().filter(|i| !i.is_unspecified() && !i.is_loopback() && !i.is_multicast() && !i.is_broadcast()).ok_or_else(|| bad(if t.is_empty() { format!("The {what} is missing.") } else { format!("\"{t}\" cannot be the {what}.") }));
        if !self.automatic {
            let a = u32::from(ip("address", &self.address)?);
            let m = u32::from(self.netmask.parse::<Ipv4Addr>().map_err(|_| bad(format!("\"{}\" is not a subnet mask. In most houses it is 255.255.255.0.", self.netmask)))?);
            if m.leading_ones() + m.trailing_zeros() != 32 || !(8..=30).contains(&m.leading_ones()) { return Err(bad(format!("\"{}\" is not a subnet mask. In most houses it is 255.255.255.0.", self.netmask))) }
            if a & !m == 0 || a & !m == !m { return Err(bad(format!("{} is the first or the last address of its network, and no device can have it.", self.address))) }
            let g = u32::from(ip("gateway", &self.gateway)?);
            if g == a { return Err(bad("The controller and the gateway cannot have the same address.")) }
            if g & m != a & m { return Err(bad(format!("The gateway {} is not in the network of {}. The controller would not reach anything outside.", self.gateway, self.address))) }
        }
        if !self.dns_automatic {
            if self.dns.is_empty() { return Err(bad("Give at least one DNS server. In most houses it is the router.")) }
            if self.dns.len() > 3 { return Err(bad("The controller keeps three DNS servers.")) }
            for d in &self.dns { ip("DNS server", d)?; }
        } else if !self.automatic { return Err(bad("DNS servers only come from the router when the address does too. Write them down.")) }
        if !self.domain.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c)) { return Err(bad(format!("\"{}\" is not a domain name.", self.domain))) }
        Ok(())
    }
    fn lines(&self, port: &str) -> Vec<String> {
        let mut l = vec![];
        if self.automatic { l.push(format!("net iface {port} dhcp")) } else {
            l.push(format!("net iface {port} static"));
            for (k, v) in [("address", &self.address), ("netmask", &self.netmask), ("gateway", &self.gateway)] { l.push(format!("net iface {port} {k} {v}")) }
        }
        l.push(format!("net nstype {}", if self.dns_automatic { "dhcp" } else { "static" }));
        // Without a value the line only reads: two quotes clear it.
        if !self.dns_automatic { for i in 0..3 { l.push(format!("net nameserver{} {}", i + 1, self.dns.get(i).map_or("\"\"", String::as_str))) } }
        if !self.domain.is_empty() { l.push(format!("net domain {}", self.domain)) }
        l
    }
    /// What counts of it is the same. An automatic address is not known before.
    fn same(&self, o: &Plan) -> bool {
        self.automatic == o.automatic && (self.automatic || (&self.address, &self.netmask) == (&o.address, &o.netmask)) && self.dns_automatic == o.dns_automatic && (self.dns_automatic || self.dns == o.dns) && (self.domain.is_empty() || self.domain == o.domain)
    }
}

/// `controller_address`: a fixed or an automatic address, the DNS servers and the domain. What is not given stays.
pub async fn set_address(ctx: &Ctx, a: &Args) -> AreaResult {
    let at = spot(ctx, a).await?;
    let first = all(&at, &lines(&["net iface", "net"])).await?;
    let p = port(&first[0])?;
    let two = all(&at, &[format!("net iface {p}"), format!("net iface {p} real")]).await?;
    let was = Plan::stored(&address(&two[0], &first[1]));
    // Its own address answers, too: going back to it before a reboot is no clash.
    let used = pairs(&two[1]).remove("address").unwrap_or_default();
    let want = wanted(&was, a)?;
    want.check()?;
    if want.address != was.address && want.address != used && !want.automatic && taken(&want.address).await { return Err(no(format!("Something else already answers at {}. Pick a free address.", want.address))) }
    if !a.bool_or("confirm", false)? { return Err(AreaError::new(409, "needs_confirm", "The network of the controller starts again: apps, touch screens and drivers can lose it for a moment. Another address counts after a reboot, and then they have to find it anew. Send confirm: true.")) }
    ctx.before_change("change the address", &at.name)?;
    // On paper first: set, read back, and let go with the connection. The second time it is saved; `talk` stops at the first
    // line without a good answer, so half of it is never stored.
    let refused = |e: AreaError| no(format!("{} Nothing was changed.", e.message));
    let mut l = want.lines(&p);
    let n = l.len();
    l.extend([format!("net iface {p}"), "net".to_string()]);
    let r = all(&at, &l).await.map_err(refused)?;
    let kept = Plan::stored(&address(&r[n], &r[n + 1]));
    if !kept.same(&want) || !want.automatic && kept.gateway != want.gateway { return Err(no("The controller did not take the values as they were sent. Nothing was changed.")) }
    l.truncate(n);
    l.push("net save".into());
    all(&at, &l).await.map_err(|e| no(format!("{} Whether the new values are stored is not known; look at them again.", e.message)))?;
    all(&at, &lines(&["net apply"])).await.map_err(|e| no(format!("{} The new values are stored and may only count after the next start.", e.message)))?;
    // The line may break here: that is no failure.
    let _ = each(&at, &["net restart"]).await;
    // DNS and domain count now. Another address counts after a reboot (seen on the lab controller); until then the old one answers.
    let mut old = 0;
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let Ok(Ok(r)) = tokio::time::timeout(Duration::from_secs(5), all(&at, &[format!("net iface {p} real"), "net real".into()])).await else { continue };
        if Plan::stored(&address(&r[0], &r[1])).same(&want) { return Ok(json!({ "stored": true, "needs_reboot": false, "note": "The controller uses the new values." })) }
        old += 1;
        if old == 3 { break }
    }
    let to = if want.automatic { "The router gives it an address then: find it under Connect.".to_string() } else { format!("Connect to {} then.", want.address) };
    if old > 0 { return Ok(json!({ "stored": true, "needs_reboot": true, "address": if want.automatic { "" } else { &want.address }, "note": format!("The new address is stored and counts after a reboot of the controller. {to}") })) }
    Ok(json!({ "stored": true, "needs_reboot": Value::Null, "address": if want.automatic { "" } else { &want.address }, "note": format!("The new values are stored. The controller has not answered at {} since, so it may have moved already. {to}", at.host) }))
}
/// What is stored, with what was given over it.
fn wanted(was: &Plan, a: &Args) -> AreaResult<Plan> {
    let mut w = was.clone();
    let text = |k: &str, to: &mut String| -> AreaResult<bool> { if let Some(v) = a.opt_str(k)? { *to = v.trim().to_string(); return Ok(true) } Ok(false) };
    let fixed = text("address", &mut w.address)? | text("netmask", &mut w.netmask)? | text("gateway", &mut w.gateway)?;
    text("domain", &mut w.domain)?;
    w.automatic = a.bool_or("automatic", was.automatic && !fixed)?;
    if w.automatic && fixed { return Err(bad("An automatic address comes from the router: leave address, netmask and gateway out.")) }
    if a.has("dns") {
        w.dns = a.value("dns")?.as_array().ok_or_else(|| bad("dns is a list of addresses."))?.iter().map(|d| d.as_str().unwrap_or("").trim().to_string()).filter(|d| !d.is_empty()).collect();
        w.dns_automatic = w.dns.is_empty() && w.automatic;
    } else if w.automatic != was.automatic { w.dns_automatic = w.automatic }
    Ok(w)
}
/// Something is at this address: it takes a connection, or says at once that this door is closed.
async fn taken(ip: &str) -> bool {
    futures_util::future::join_all([80u16, 443, 22, 5020].map(|p| async move {
        matches!(tokio::time::timeout(Duration::from_millis(1200), tokio::net::TcpStream::connect((ip, p))).await, Ok(Ok(_))) || matches!(tokio::time::timeout(Duration::from_millis(1200), tokio::net::TcpStream::connect((ip, p))).await, Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused)
    })).await.into_iter().any(|x| x)
}

// ------------------------------------------------------------------ snapshot

/// `controller_snapshot`: every log and the state of the system as one zip, made by the controller itself.
/// The zip a controller makes of its logs and state, whole.
pub(crate) async fn snapshot_bytes(ctx: &Ctx, a: &Args) -> AreaResult<Vec<u8>> {
    let at = spot(ctx, a).await?;
    let rest = ControllerRest::with_port(&at.host, 443, &at.identity, &ConnectOptions::default()).timeout(SNAPSHOT);
    let e = |e: c4_ctx::c4_core::Error| no(format!("The controller did not make a snapshot: {e}."));
    let token = rest.login().await.map_err(e)?;
    let body = rest.request("GET", &format!("sysman/snapshot?jwt={token}"), None, false, None).await.map_err(|x| no(format!("The controller did not make a snapshot: {}.", x.to_string().replace(&token, "..."))))?;
    Ok(body)
}
pub async fn snapshot(ctx: &Ctx, a: &Args) -> AreaResult {
    let at = spot(ctx, a).await?;
    let body = snapshot_bytes(ctx, a).await?;
    let holds = zip::ZipArchive::new(std::io::Cursor::new(&body)).map_err(|_| no("What the controller sent is not a whole zip. Try it again."))?.len();
    let name = if at.id.is_some() { at.name.clone() } else { "controller".into() };
    let path = crate::report::free_name(&crate::report::downloads()?, &format!("snapshot {name} {}.zip", chrono::Local::now().format("%Y-%m-%d %H%M")))?;
    std::fs::write(&path, &body)?;
    Ok(json!({ "file": path.to_string_lossy(), "bytes": body.len(), "holds": holds }))
}

#[cfg(test)]
mod tests {
    use super::*;
    const IFACE: &str = "name=eth0\nenabled=1\ntype=static\naddress=192.168.250.2\nnetmask=255.255.255.0\ngateway=192.168.250.1\nmac=02:00:00:EA:01:01\nup=1";
    const NAMES: &str = "hostname=ea1\ndomain=localdomain\nnstype=static\nnameserver1=192.168.250.1\nnameserver2=\nnameserver3=";
    fn was() -> Plan { Plan::stored(&address(IFACE, NAMES)) }
    fn with(v: Value) -> AreaResult<Plan> { let w = wanted(&was(), &Args::new(v))?; w.check()?; Ok(w) }

    #[test]
    fn the_clock_is_compared_only_in_the_same_zone() {
        let now = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap().and_hms_opt(10, 0, 0).unwrap();
        let c = clock("12/25/2026", "10:01:57", "America/New_York", "America/New_York", now);
        assert_eq!(c["ahead_seconds"], 117);
        let c = clock("12/25/2026", "10:01:57", "America/Denver", "America/New_York", now);
        assert_eq!((&c["ahead_seconds"], &c["same_zone"]), (&Value::Null, &json!(false)));
    }
    #[test]
    fn the_source_of_the_time_is_read_as_the_controller_says_it() {
        assert_eq!([source("server"), source("local"), source("pool.ntp.org\n")], [("internet", "".into()), ("own", "".into()), ("server", "pool.ntp.org".into())]);
        assert!(host("pool.ntp.org").is_ok() && host("10.0.0.1").is_ok());
        for bad in ["", "a b", "999.1.1.1", "server", "x;reboot", "-h"] { assert!(host(bad).is_err(), "{bad}") }
    }
    #[test]
    fn only_what_is_given_changes() {
        let w = with(json!({ "dns": ["192.168.250.1", "8.8.8.8"] })).unwrap();
        assert_eq!((w.address.as_str(), w.dns.len()), ("192.168.250.2", 2));
        let w = with(json!({ "address": "192.168.250.7" })).unwrap();
        assert_eq!((w.dns, w.gateway.as_str()), (vec!["192.168.250.1".to_string()], "192.168.250.1"));
        // From automatic to fixed: what the router gave is gone, so it has to be written down.
        let auto = Plan { automatic: true, dns_automatic: true, dns: vec![], ..was() };
        let to = |v| { let w = wanted(&auto, &Args::new(v)).unwrap(); w.check().is_ok() && !w.automatic && !w.dns_automatic };
        assert!(!to(json!({ "address": "192.168.250.7" })) && to(json!({ "address": "192.168.250.7", "dns": ["192.168.250.1"] })));
    }
    #[test]
    fn nonsense_never_reaches_the_controller() {
        for v in [json!({ "address": "999.1.1.1" }), json!({ "address": "192.168.250.0" }), json!({ "address": "192.168.250.255" }), json!({ "address": "192.168.250.1" }), json!({ "address": "10.0.0.5" }), json!({ "netmask": "255.0.255.0" }), json!({ "netmask": "24" }), json!({ "gateway": "" }), json!({ "gateway": "192.168.1.1" }), json!({ "dns": [] }), json!({ "dns": ["router"] }), json!({ "domain": "a b" }), json!({ "automatic": true, "address": "192.168.250.7" })] {
            assert!(with(v.clone()).is_err(), "{v}")
        }
    }
    #[test]
    fn the_lines_are_the_ones_the_controller_knows() {
        assert_eq!(was().lines("eth0"), ["net iface eth0 static", "net iface eth0 address 192.168.250.2", "net iface eth0 netmask 255.255.255.0", "net iface eth0 gateway 192.168.250.1", "net nstype static", "net nameserver1 192.168.250.1", "net nameserver2 \"\"", "net nameserver3 \"\"", "net domain localdomain"]);
        assert_eq!(with(json!({ "automatic": true })).unwrap().lines("eth0"), ["net iface eth0 dhcp", "net nstype dhcp", "net domain localdomain"]);
        assert_eq!(port("eth1\neth0").unwrap(), "eth0");
    }
    /// Every job on the lab controller, and everything put back:
    /// `C4_HOST=192.168.250.2 C4_CERT=... C4_KEY=... cargo test -p c4-area-tools setup -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn on_the_lab_controller() {
        let mut cfg = c4_ctx::CtxConfig::from_env();
        assert_eq!(cfg.target.as_ref().expect("C4_HOST, C4_CERT, C4_KEY").host, "192.168.250.2", "only the lab: this changes the clock and the address");
        cfg.auto_connect = false;
        let ctx = Ctx::new(cfg);
        let a = |v: Value| Args::new(v);
        let first = read(&ctx, &a(json!({}))).await.unwrap();
        println!("{first:#}");
        println!("{}", set_clock(&ctx, &a(json!({}))).await.unwrap());
        println!("{}", set_clock(&ctx, &a(json!({ "date": "2026-12-24", "time": "08:15" }))).await.unwrap());
        assert!(read(&ctx, &a(json!({}))).await.unwrap()["clock"]["ahead_seconds"].as_i64().unwrap() < -80000);
        println!("{}", set_clock(&ctx, &a(json!({}))).await.unwrap());
        for s in [json!({ "source": "own" }), json!({ "source": "server", "server": "pool.ntp.org" }), json!({ "source": "internet" })] { println!("{}", set_source(&ctx, &a(s)).await.unwrap()) }
        assert_eq!(set_address(&ctx, &a(json!({ "address": "192.168.250.1", "gateway": "192.168.250.5" }))).await.unwrap_err().message, "Something else already answers at 192.168.250.1. Pick a free address.");
        assert_eq!(set_address(&ctx, &a(json!({ "address": "192.168.250.3" }))).await.unwrap_err().code, "needs_confirm");
        println!("{}", set_address(&ctx, &a(json!({ "dns": ["192.168.250.1", "192.168.250.9"], "domain": "lab.local", "confirm": true }))).await.unwrap());
        assert_eq!(read(&ctx, &a(json!({}))).await.unwrap()["in_use"]["dns"], json!(["192.168.250.1", "192.168.250.9"]));
        // Stored, and not in use without a reboot, which this test does not do.
        let moved = set_address(&ctx, &a(json!({ "address": "192.168.250.3", "confirm": true }))).await.unwrap();
        assert_eq!(moved["needs_reboot"], true, "{moved}");
        assert_eq!(read(&ctx, &a(json!({}))).await.unwrap()["stored"]["address"], "192.168.250.3");
        println!("{}", set_address(&ctx, &a(json!({ "address": "192.168.250.2", "dns": ["192.168.250.1"], "domain": "localdomain", "confirm": true }))).await.unwrap());
        let last = read(&ctx, &a(json!({}))).await.unwrap();
        assert_eq!((&last["in_use"], &last["stored"], &last["source"]), (&first["in_use"], &first["stored"], &first["source"]));
        println!("{}", snapshot(&ctx, &a(json!({}))).await.unwrap());
    }
}
