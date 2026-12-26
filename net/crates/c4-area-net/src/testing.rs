//! For the tests of the screens: a scan without its network part. The rest is the real thing: the
//! same rows, marks, address checks and saved scans as after a scan. Only with the feature
//! `testing`.
use crate::device::Device;
use crate::engine::engine;
use crate::scan::{Source, Status};
use crate::sys::Nic;
use c4_ctx::{AreaResult, Ctx, Value};
use std::net::Ipv4Addr;

/// These devices answered. `status` is how a finished scan reports itself (`devices` gives it).
pub fn scanned(ctx: &Ctx, me: Ipv4Addr, heard: Vec<Device>, status: &Value) {
    let e = engine(ctx).expect("a data folder");
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let fixed = |v: &Value| -> &'static str { Box::leak(text(v).into_boxed_str()) };
    {
        let mut l = e.live.lock().unwrap();
        l.nics = vec![Nic { name: "eth0".into(), system: "eth0".into(), label: "Wired".into(), mac: "02:00:00:00:00:50".into(), ip: me, prefix: 24, gateway: Some(Ipv4Addr::new(10, 77, 0, 1)), dns: vec![], default: true, virtual_net: false, speed: Some(1000) }];
        l.scope = crate::target::parse(&text(&status["ranges"])).expect("a range").into_iter().collect();
        l.status = Status {
            ranges: text(&status["ranges"]),
            started: status["started"].as_i64().unwrap_or(1),
            ended: status["ended"].as_i64().unwrap_or(2),
            done: status["done"].as_u64().unwrap_or(0) as usize,
            total: status["total"].as_u64().unwrap_or(0) as usize,
            sources: status["sources"].as_array().into_iter().flatten().map(|s| Source { key: fixed(&s["key"]), label: fixed(&s["label"]), state: fixed(&s["state"]), found: s["found"].as_u64().unwrap_or(0) as usize, note: text(&s["note"]) }).collect(),
            ..Default::default()
        };
    }
    e.scan_started();
    let at = status["ended"].as_i64().unwrap_or(2);
    {
        let mut l = e.live.lock().unwrap();
        // Which address had two devices is only known while it scans: that note comes along.
        l.by_ip = heard
            .into_iter()
            .filter_map(|mut d| {
                d.problems.retain(|p| p.starts_with("Two devices"));
                (d.mark, d.changes, d.first_seen, d.last_seen) = (String::new(), vec![], at, at);
                Some((d.ip.parse().ok()?, d))
            })
            .collect();
    }
    e.scan_ended(true);
    e.publish_devices();
}

/// A sign-in from an earlier day, as the keychain would give it.
pub async fn keep(ctx: &Ctx, key: &str, user: &str, password: &str) {
    let e = engine(ctx).expect("a data folder");
    e.logins.set(&e.dir, key, crate::http::Login { user: user.into(), password: password.into() }, false).await;
}
/// Would the kept sign-in be sent to this address? Its user name, never the password.
pub async fn login(ctx: &Ctx, what: &str, host: &str) -> AreaResult<Option<String>> {
    Ok(engine(ctx)?.login(what, host).await?.map(|l| l.user))
}
/// A minute goes by: what was checked before has to be checked again.
pub fn a_minute_later(ctx: &Ctx) {
    let ago = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(60)).expect("a computer that runs for a minute");
    engine(ctx).expect("a data folder").sure.0.lock().unwrap().values_mut().for_each(|(at, _)| *at = ago);
}
