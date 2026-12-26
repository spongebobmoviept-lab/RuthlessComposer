//! Address reservations on the router. MikroTik has a documented service for this (REST); for
//! every other router the answer says so, and its own web page is the way.
use crate::engine::Engine;
use crate::http::{Login, Request, Url};
use crate::{logins, target, vendor};
use c4_ctx::{AreaError, AreaResult, Value, json};
use std::net::Ipv4Addr;
use std::time::Duration;

const LEASES: &str = "/rest/ip/dhcp-server/lease";

struct Router<'a> {
    base: Url,
    host: String,
    login: Login,
    /// The sign-in was kept, not typed just now.
    kept: Option<&'a Engine>,
}

/// Does its documented service answer there? It says 401 in its own way. Nothing: no web page
/// at all.
async fn is_mikrotik(ip: Ipv4Addr, scheme: &str) -> Option<bool> {
    let u = Url::parse(&format!("{scheme}://{ip}/rest/system/resource")).ok()?;
    let r = Request::get(u).limit(Duration::from_secs(5)).most(20_000).send().await.ok()?;
    let v: Value = serde_json::from_str(&r.text()).unwrap_or_default();
    Some(r.status == 401 && v["error"] == 401 && v["message"].is_string())
}
enum Found {
    Service(Url),
    /// Another router: the address of its web page.
    Web(String),
    Nothing,
}

/// `plain`: also without encryption, when the user said yes to that.
async fn find(ip: Ipv4Addr, plain: bool) -> AreaResult<Found> {
    if !target::is_private(ip) {
        return Err(AreaError::new(403, "public_address", "Only a router on a private network can be opened."));
    }
    let (secure, open) = tokio::join!(is_mikrotik(ip, "https"), is_mikrotik(ip, "http"));
    if secure == Some(true) || open == Some(true) && plain {
        return Url::parse(&format!("{}://{ip}/", if secure == Some(true) { "https" } else { "http" })).map(Found::Service);
    }
    if open == Some(true) {
        return Err(AreaError::conflict("This router only answers without encryption. The password would be readable on the network.").with_detail(json!({ "confirm": "plain" })));
    }
    Ok(match (open, secure) {
        (None, None) => Found::Nothing,
        (Some(_), _) => Found::Web(format!("http://{ip}/")),
        _ => Found::Web(format!("https://{ip}/")),
    })
}
fn no_service() -> AreaError {
    AreaError::unsupported("This program cannot change the reservations of this router. Use its own web page.")
}

impl Router<'_> {
    async fn open(e: &Engine, ip: Ipv4Addr, plain: bool) -> AreaResult<Router<'_>> {
        let host = ip.to_string();
        let Found::Service(base) = find(ip, plain).await? else { return Err(no_service()) };
        let login = e.login("router", &host).await?.ok_or_else(|| logins::needed(&host))?;
        Ok(Router { base, host, login, kept: Some(e) })
    }
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> AreaResult<Value> {
        let (headers, body) = match body {
            Some(b) => (vec![("Content-Type".to_string(), "application/json".to_string())], Some(b.to_string().into_bytes())),
            None => (vec![], None),
        };
        let r = Request::custom(method, self.base.join(path)?, headers, body).login(Some(&self.login)).limit(Duration::from_secs(15)).most(8 << 20).send().await?;
        let v: Value = serde_json::from_str(&r.text()).unwrap_or_default();
        match r.status {
            200 | 201 | 204 => Ok(v),
            401 => match self.kept {
                Some(e) => e.tried("router", &self.host, Err(logins::refused(&self.host))).await,
                None => Err(logins::refused(&self.host)),
            },
            _ => {
                let say = [&v["detail"], &v["message"]].into_iter().find_map(Value::as_str).unwrap_or("no reason given");
                Err(AreaError::new(502, "refused", format!("The router did not do it: {say} ({}).", r.status)))
            }
        }
    }
    async fn leases(&self) -> AreaResult<Vec<Lease>> {
        Ok(self.call("GET", LEASES, None).await?.as_array().into_iter().flatten().map(Lease::read).collect())
    }
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Lease {
    pub id: String,
    pub ip: String,
    pub mac: String,
    pub name: String,
    pub note: String,
    /// Always the same address: a reservation.
    pub fixed: bool,
    /// The device has the address now.
    pub active: bool,
    pub server: String,
    /// Seconds until it has to ask again.
    pub left: Option<u64>,
}
/// "1w2d3h4m5s" and "00:09:12".
fn seconds(t: &str) -> Option<u64> {
    if t.contains(':') {
        return t.split(':').try_fold(0, |a, x| Some(a * 60 + x.trim().parse::<u64>().ok()?));
    }
    let (mut all, mut n, mut some) = (0, 0, false);
    for c in t.trim().chars() {
        let unit = match c {
            '0'..='9' => {
                n = n * 10 + u64::from(c as u8 - b'0');
                continue;
            }
            'w' => 604_800,
            'd' => 86_400,
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        (all, n, some) = (all + n * unit, 0, true);
    }
    some.then_some(all)
}
impl Lease {
    /// All values of this service are texts.
    fn read(v: &Value) -> Lease {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let first = |a: &str, b: &str| if s(a).is_empty() { s(b) } else { s(a) };
        Lease { id: s(".id"), ip: first("address", "active-address"), mac: vendor::tidy_mac(&first("mac-address", "active-mac-address")).unwrap_or_default(), name: s("host-name"), note: s("comment"), fixed: s("dynamic") != "true", active: s("status") == "bound", server: s("server"), left: seconds(&s("expires-after")) }
    }
}

pub async fn sign_in(e: &Engine, ip: Ipv4Addr, l: Login, remember: bool, plain: bool) -> AreaResult<Value> {
    let Found::Service(base) = find(ip, plain).await? else { return Err(no_service()) };
    let r = Router { base, host: ip.to_string(), login: l, kept: None };
    // Tried once; only what works is kept.
    r.call("GET", "/rest/system/resource", None).await?;
    let kept = e.keep_login("router", &r.host, r.login, remember).await;
    Ok(json!({ "ok": true, "kept": kept }))
}

pub async fn read(e: &Engine, ip: Ipv4Addr, plain: bool) -> AreaResult<Value> {
    let web = match find(ip, plain).await? {
        Found::Service(u) => u.join("/").map(|u| u.to_string()).unwrap_or_default(),
        // Not known is not "none": there is no list of leases in this answer.
        Found::Web(web) => return Ok(json!({ "router": ip.to_string(), "kind": "other", "web": web, "at": crate::device::now() })),
        Found::Nothing => return Err(AreaError::new(502, "no_answer", format!("No web page answers at {ip}. Is this the address of the router?"))),
    };
    let r = Router::open(e, ip, plain).await?;
    let about = r.call("GET", "/rest/system/resource", None).await?;
    let mut all = r.leases().await?;
    all.sort_by_key(|l| l.ip.parse::<Ipv4Addr>().map(u32::from).unwrap_or(u32::MAX));
    Ok(json!({ "router": ip.to_string(), "kind": "mikrotik", "model": about["board-name"], "version": about["version"], "web": web, "leases": all, "at": crate::device::now() }))
}

/// Always give this device this address.
pub async fn fix(e: &Engine, router: Ipv4Addr, mac: &str, ip: Ipv4Addr, name: &str, plain: bool) -> AreaResult<Value> {
    let mac = vendor::tidy_mac(mac).ok_or_else(|| AreaError::bad_request("The MAC address of the device is needed for this."))?;
    let r = Router::open(e, router, plain).await?;
    let all = r.leases().await?;
    let want = ip.to_string();
    if let Some(o) = all.iter().find(|l| l.fixed && l.ip == want && l.mac != mac) {
        let who = [&o.note, &o.name, &o.mac].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_default();
        return Err(AreaError::conflict(format!("{want} is reserved for another device: {who}.")));
    }
    let mine = all.iter().filter(|l| l.mac == mac).max_by_key(|l| (l.fixed, l.ip == want, l.active));
    let mut created = false;
    match mine {
        Some(l) if l.fixed && l.ip == want => return Ok(json!({ "fixed": true, "already": true, "lease": l })),
        Some(l) => {
            if !l.fixed {
                r.call("POST", &format!("{LEASES}/make-static"), Some(json!({ ".id": l.id }))).await?;
            }
            if l.ip != want {
                r.call("PATCH", &format!("{LEASES}/{}", l.id), Some(json!({ "address": want }))).await?;
            }
        }
        None => {
            created = true;
            r.call("PUT", LEASES, Some(json!({ "address": want, "mac-address": mac, "comment": name }))).await?;
        }
    }
    // Look whether it happened.
    match r.leases().await?.into_iter().find(|l| l.fixed && l.mac == mac && l.ip == want) {
        Some(l) => Ok(json!({ "fixed": true, "already": false, "created": created, "lease": l, "was": mine })),
        None => Err(AreaError::new(502, "not_confirmed", "The router said yes, but the reservation is not in its list.")),
    }
}

/// Take a reservation away. The device keeps its address until it asks again.
pub async fn free(e: &Engine, router: Ipv4Addr, id: &str, yes: bool, plain: bool) -> AreaResult<Value> {
    if !id.strip_prefix('*').is_some_and(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit())) {
        return Err(AreaError::bad_request("Give the id of a line of the list."));
    }
    let r = Router::open(e, router, plain).await?;
    let l = r.leases().await?.into_iter().find(|l| l.id == id).ok_or_else(|| AreaError::not_found("This line is not in the list of the router any more."))?;
    if !l.fixed {
        return Err(AreaError::bad_request("This address is not reserved."));
    }
    if !yes {
        let who = [&l.note, &l.name, &l.mac].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_default();
        return Err(AreaError::conflict(format!("{who} may get another address than {} after this.", l.ip)).with_detail(json!({ "confirm": "confirm" })));
    }
    r.call("DELETE", &format!("{LEASES}/{id}"), None).await?;
    if r.leases().await?.iter().any(|x| x.id == id) {
        return Err(AreaError::new(502, "not_confirmed", "The router said yes, but the reservation is still in its list."));
    }
    Ok(json!({ "freed": true, "lease": l }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_a_line_of_the_document() {
        // All values are texts, also the numbers and yes and no.
        let l = Lease::read(&json!({ ".id": "*18", "address": "10.77.0.40", "mac-address": "3c:52:82:10:00:40", "host-name": "RACK-PC", "dynamic": "true", "status": "bound", "server": "dhcp1", "expires-after": "7m30s" }));
        assert_eq!((l.fixed, l.active, l.mac.as_str(), l.id.as_str()), (false, true, "3C:52:82:10:00:40", "*18"));
        assert_eq!((l.left, seconds("1w2d3h4m5s"), seconds("00:09:12"), seconds(""), seconds("never")), (Some(450), Some(788_645), Some(552), None, None));
        assert!(Lease::read(&json!({ ".id": "*19", "address": "10.77.0.41", "dynamic": "false", "status": "waiting" })).fixed);
    }
}
