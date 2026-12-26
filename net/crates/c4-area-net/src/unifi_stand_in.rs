//! A made-up UniFi console behind a made-up `api.ui.com`, for the tests here and of the screens. Its answers have the
//! shapes of `UNIFI-API.md`; the devices are the ones of the made-up house. Only with the feature `testing`.
use crate::engine::engine;
use c4_ctx::{Ctx, Value, json};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub const KEY: &str = "made-up-key";
/// Takes no change.
pub const READ_ONLY: &str = "made-up-read-only-key";
pub const HOUSE: &str = "AAAA0001:1";
pub const SWITCH: &str = "24:5A:4C:10:00:05";

pub struct State {
    pub hosts: Vec<Value>,
    pub devices: Vec<Value>,
    pub clients: Vec<Value>,
    pub stat: Vec<Value>,
    pub sta: Vec<Value>,
    pub users: Vec<Value>,
    /// The key does not work any more.
    pub dead: bool,
    /// Says yes to a change and does nothing.
    pub lazy: bool,
    /// The way to the console breaks while a change is on it.
    pub lost: bool,
    /// Every question: method, path and body.
    pub asked: Vec<(String, String, Value)>,
}
#[derive(Clone)]
pub struct Console(pub Arc<Mutex<State>>);
impl Console {
    /// The changes that came.
    pub fn changes(&self) -> Vec<(String, String, Value)> {
        self.0.lock().unwrap().asked.iter().filter(|a| a.0 != "GET").cloned().collect()
    }
    pub fn times(&self, path: &str) -> usize {
        self.0.lock().unwrap().asked.iter().filter(|a| a.1.contains(path)).count()
    }
}

fn port(n: u64, up: bool, speed: u64, watts: &str, last: &str) -> Value {
    json!({ "port_idx": n, "media": "GE", "port_poe": n <= 6, "poe_caps": 3, "last_connection": { "connected": up, "mac": last }, "op_mode": "switch", "poe_mode": "auto", "enable": true, "is_uplink": n == 8, "poe_enable": n <= 6, "poe_good": watts != "0.00", "poe_power": watts, "speed": speed, "up": up, "name": format!("Port {n}") })
}
fn wired(mac: &str, ip: &str, port: u64) -> Value {
    json!({ "mac": mac, "ip": ip, "last_ip": ip, "is_wired": true, "sw_mac": "24:5a:4c:10:00:05", "sw_port": port, "network_id": "net1", "oui": "" })
}
fn house() -> State {
    let user = |id: &str, mac: &str, host: &str, fixed: &str| {
        let mut v = json!({ "_id": id, "mac": mac, "hostname": host, "use_fixedip": !fixed.is_empty(), "oui": "", "last_ip": "" });
        if !fixed.is_empty() {
            (v["fixed_ip"], v["network_id"]) = (json!(fixed), json!("net1"));
        }
        v
    };
    let device = |id: &str, mac: &str, ip: &str, name: &str, model: &str, can: &str| json!({ "id": id, "macAddress": mac, "ipAddress": ip, "name": name, "model": model, "state": "ONLINE", "supported": true, "firmwareVersion": "7.1.26", "firmwareUpdatable": false, "features": [can], "interfaces": [if can == "accessPoint" { "radios" } else { "ports" }] });
    State {
        hosts: vec![json!({ "id": HOUSE, "reportedState": { "name": "Example House" } })],
        devices: vec![device("d-sw", "24:5a:4c:10:00:05", "10.77.0.5", "Rack Pro 8", "USW Pro 8", "switching"), device("d-ap", "24:5a:4c:10:00:06", "10.77.0.6", "Hall Wi-Fi", "U6 Lite", "accessPoint"), device("d-pdu", "24:5a:4c:10:00:07", "10.77.0.7", "Rack Power", "USP PDU", "switching")],
        clients: vec![
            json!({ "type": "WIRED", "id": "c1", "name": "Gate Camera", "ipAddress": "10.77.0.20", "macAddress": "bc:ad:28:10:00:20", "uplinkDeviceId": "d-sw" }),
            json!({ "type": "WIRELESS", "id": "c2", "name": "Phone of Sam", "ipAddress": "10.77.0.90", "macAddress": "02:11:22:33:44:55", "uplinkDeviceId": "d-ap" }),
        ],
        stat: vec![
            json!({ "type": "usw", "mac": "24:5a:4c:10:00:05", "port_overrides": null, "port_table": [
                port(1, true, 1000, "6.40", "bc:ad:28:10:00:20"), port(2, true, 1000, "7.10", "24:5a:4c:10:00:06"), port(3, true, 1000, "12.00", "00:0f:ff:10:00:10"),
                port(4, true, 100, "0.00", "10:59:32:10:00:32"), port(5, false, 0, "0.00", "bc:ad:28:10:00:21"), port(6, true, 1000, "3.00", "02:00:00:00:77:77"),
                port(7, true, 1000, "0.00", "3c:52:82:10:00:40"), port(8, true, 1000, "0.00", "24:5a:4c:10:00:01"),
            ] }),
            json!({ "type": "uap", "mac": "24:5a:4c:10:00:06", "port_table": [{ "port_idx": 1, "up": true, "speed": 1000, "is_uplink": true, "port_poe": false, "last_connection": { "mac": "24:5a:4c:10:00:05" } }] }),
            json!({ "type": "usw", "mac": "24:5a:4c:10:00:07", "port_table": [], "outlet_table": [{ "index": 1, "name": "Modem", "relay_state": true, "outlet_power": "9.5" }, { "index": 2, "name": "Fan", "relay_state": false }] }),
        ],
        sta: vec![wired("bc:ad:28:10:00:20", "10.77.0.20", 1), wired("00:0f:ff:10:00:10", "10.77.0.10", 3), wired("10:59:32:10:00:32", "10.77.0.32", 4), wired("3c:52:82:10:00:40", "10.77.0.40", 7), json!({ "mac": "02:11:22:33:44:55", "ip": "10.77.0.90", "is_wired": false, "network_id": "net1" })],
        users: vec![user("u1", "bc:ad:28:10:00:20", "cam-20", ""), user("u2", "00:0f:ff:10:00:10", "core3", "10.77.0.10"), user("u3", "10:59:32:10:00:32", "roku", ""), user("u4", "3c:52:82:10:00:40", "RACK-PC", ""), user("u5", "bc:ad:28:10:00:21", "cam-21", ""), user("u6", "00:11:22:33:44:66", "old-camera", "10.77.0.70")],
        dead: false,
        lazy: false,
        lost: false,
        asked: vec![],
    }
}

/// Starts it, and the engine of `ctx` asks it in place of Ubiquiti.
pub async fn start(ctx: &Ctx) -> Console {
    let me = Console(Arc::new(Mutex::new(house())));
    let door = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    ask_at(ctx, &format!("http://{}", door.local_addr().expect("an address")));
    let c = me.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = door.accept().await {
            let c = c.clone();
            tokio::spawn(async move {
                let mut b = Vec::new();
                let (head, body) = loop {
                    if s.read_buf(&mut b).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let t = String::from_utf8_lossy(&b).into_owned();
                    let Some((head, body)) = t.split_once("\r\n\r\n") else { continue };
                    let long = header(head, "content-length").and_then(|n| n.parse().ok()).unwrap_or(0);
                    if body.len() >= long {
                        break (head.to_string(), body.to_string());
                    }
                };
                let (status, v) = answer(&mut c.0.lock().unwrap(), &head, &body);
                let v = if v.is_null() { String::new() } else { v.to_string() };
                let _ = s.write_all(format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{v}", v.len()).as_bytes()).await;
            });
        }
    });
    me
}
/// Ask there in place of Ubiquiti.
pub fn ask_at(ctx: &Ctx, base: &str) {
    *engine(ctx).expect("a data folder").unifi.at.lock().unwrap() = Some(base.into());
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim())
}
fn answer(st: &mut State, head: &str, body: &str) -> (u16, Value) {
    let mut line = head.split(' ');
    let (method, path) = (line.next().unwrap_or(""), line.next().unwrap_or(""));
    let body: Value = serde_json::from_str(body).unwrap_or_default();
    st.asked.push((method.into(), path.into(), body.clone()));
    let key = header(head, "x-api-key").unwrap_or("");
    if st.dead || ![KEY, READ_ONLY].contains(&key) {
        return (401, json!({ "code": "unauthorized", "httpStatusCode": 401, "message": format!("unauthorized {key}"), "traceId": "x" }));
    }
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    if path == "/v1/hosts" {
        // One a page.
        let at: usize = query.strip_prefix("nextToken=t").and_then(|n| n.parse().ok()).unwrap_or(0);
        let mut v = json!({ "data": st.hosts.iter().skip(at).take(1).collect::<Vec<_>>(), "httpStatusCode": 200 });
        if at + 1 < st.hosts.len() {
            v["nextToken"] = json!(format!("t{}", at + 1));
        }
        return (200, v);
    }
    let Some(path) = path.strip_prefix(&format!("/v1/connector/consoles/{HOUSE}/proxy/network/")) else { return (404, json!({ "message": "not found" })) };
    if method != "GET" && key == READ_ONLY {
        return (403, json!({ "message": "forbidden" }));
    }
    if method != "GET" && st.lost {
        return (504, json!({ "message": "gateway timeout" }));
    }
    // Two a page, whatever was asked for.
    let page = |all: &[Value]| {
        let at: usize = query.split('&').find_map(|q| q.strip_prefix("offset=")).and_then(|n| n.parse().ok()).unwrap_or(0);
        let some: Vec<&Value> = all.iter().skip(at).take(2).collect();
        (200, json!({ "offset": at, "limit": 2, "count": some.len(), "totalCount": all.len(), "data": some }))
    };
    let old = |all: &[Value]| (200, json!({ "meta": { "rc": "ok" }, "data": all }));
    match (method, path) {
        ("GET", "integration/v1/sites") => page(&[json!({ "id": "s1", "internalReference": "default", "name": "Default" })]),
        ("GET", "integration/v1/sites/s1/devices") => page(&st.devices),
        ("GET", "integration/v1/sites/s1/clients") => page(&st.clients),
        ("GET", "api/s/default/stat/device") => old(&st.stat),
        ("GET", "api/s/default/stat/sta") => old(&st.sta),
        ("GET", "api/s/default/rest/user") => old(&st.users),
        ("GET", "integration/v1/sites/s1/devices/d-sw") => {
            let ports: Vec<Value> = (1..=8).map(|n| if n <= 6 { json!({ "idx": n, "state": "UP", "connector": "RJ45", "poe": { "standard": "802.3at", "type": 2, "enabled": n != 4, "state": "UP" } }) } else { json!({ "idx": n, "state": "UP", "connector": "RJ45" }) }).collect();
            (200, json!({ "id": "d-sw", "interfaces": { "ports": ports } }))
        }
        ("PUT", p) if p.starts_with("api/s/default/rest/user/") => {
            let lazy = st.lazy;
            let Some(u) = st.users.iter_mut().find(|u| p.ends_with(&format!("/{}", u["_id"].as_str().unwrap_or("-")))) else { return (400, json!({ "meta": { "rc": "error", "msg": "api.err.IdInvalid" }, "data": [] })) };
            if !lazy {
                for (k, v) in body.as_object().into_iter().flatten() {
                    u[k] = v.clone();
                }
            }
            (200, json!({ "meta": { "rc": "ok" }, "data": [u] }))
        }
        ("POST", p) if p.ends_with("/actions") => (200, Value::Null),
        _ => (404, json!({ "message": "not found" })),
    }
}
