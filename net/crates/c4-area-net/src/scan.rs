//! The scan: every way of finding devices at once, merged into one row per device.
use crate::arp::Arp;
use crate::device::*;
use crate::discover;
use crate::engine::Engine;
use crate::http::{Request, Url, title};
use crate::services::{self, MORE, PORTS};
use crate::icmp::Pinger;
use crate::sys::{self, Neighbour, Nic};
use crate::target;
use c4_ctx::{AreaError, AreaResult, json};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, Semaphore, mpsc};
use tokio::task::JoinSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Only who is there: ping and the neighbour table.
    Ping,
    /// Also names, announcements and the usual ports.
    #[default]
    Normal,
    /// Also many more ports.
    Deep,
}
impl Mode {
    /// Would such a scan notice this device? One that only shows by its ports is not gone when a ping finds nothing.
    pub fn finds(self, d: &Device) -> bool {
        self != Mode::Ping || d.via.contains("ping") || d.via.contains("arp")
    }
    /// The ports that it asks on every device.
    pub fn ports(self) -> impl Iterator<Item = u16> {
        let (usual, more) = match self {
            Mode::Ping => (0, 0),
            Mode::Normal => (PORTS.len(), 0),
            Mode::Deep => (PORTS.len(), MORE.len()),
        };
        PORTS[..usual].iter().chain(&MORE[..more]).map(|p| p.0)
    }
    pub fn asks(self, port: u16) -> bool {
        self.ports().any(|p| p == port)
    }
}
/// Probes a second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    Gentle,
    #[default]
    Normal,
    Fast,
}
impl Speed {
    fn per_second(self) -> f64 {
        match self {
            Speed::Gentle => 40.0,
            Speed::Normal => 150.0,
            Speed::Fast => 600.0,
        }
    }
}

/// How one source is doing. `note` says why when it could not look: that is not the same as
/// "found nothing".
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Source {
    pub key: &'static str,
    pub label: &'static str,
    /// `waiting`, `running`, `done`, `failed`, `off`.
    pub state: &'static str,
    pub found: usize,
    pub note: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub running: bool,
    pub stopped: bool,
    pub ranges: String,
    pub mode: Mode,
    pub speed: Speed,
    pub started: i64,
    pub ended: i64,
    /// Addresses asked, and how many there are to ask.
    pub done: usize,
    pub total: usize,
    pub sources: Vec<Source>,
    /// What cannot be seen from here, and why, in words.
    pub notes: Vec<String>,
}
impl Status {
    fn source(&mut self, key: &str, f: impl FnOnce(&mut Source)) {
        if let Some(s) = self.sources.iter_mut().find(|s| s.key == key) {
            f(s)
        }
    }
}

/// What is heard while it runs.
#[derive(Default)]
pub struct Live {
    pub by_ip: BTreeMap<Ipv4Addr, Device>,
    /// Every MAC address that answered for an address during this scan.
    pub macs: BTreeMap<Ipv4Addr, BTreeSet<String>>,
    pub scope: BTreeSet<Ipv4Addr>,
    pub nics: Vec<Nic>,
    pub status: Status,
    pub task: Option<tokio::task::AbortHandle>,
    /// Which run this is: a late message of a stopped one is dropped.
    pub run: u64,
}

pub struct Plan {
    pub ranges: String,
    pub ips: Vec<Ipv4Addr>,
    pub nics: Vec<Nic>,
    pub mode: Mode,
    pub speed: Speed,
}

/// Lets a limited number of probes through each second, for the whole scan together.
pub struct Pace(Mutex<tokio::time::Interval>);
impl Pace {
    fn new(s: Speed) -> Pace {
        Pace::of(s.per_second())
    }
    pub fn of(per_second: f64) -> Pace {
        let mut i = tokio::time::interval(Duration::from_secs_f64(1.0 / per_second));
        i.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        Pace(Mutex::new(i))
    }
    pub async fn turn(&self) {
        self.0.lock().await.tick().await;
    }
}

/// Said on the screen when a scanned network is not the own one. Silence would look like "there are none".
fn away(nets: &[String]) -> String {
    let (what, them) = if nets.len() == 1 { ("is", "it") } else { ("are", "them") };
    format!("{} {what} behind the router. Ping and open ports work from here. MAC addresses, makers, and the names that devices announce do not pass a router: for those, connect this computer to {them}.", list(nets))
}
/// "a, b and c".
fn list(all: &[String]) -> String {
    match all {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => all.concat(),
    }
}
/// Networks in which nearly every address answered, and all of them alike: there is one device that answers for the
/// whole network, and not 254. Gives the addresses that are not devices of their own.
fn echoes(by_ip: &BTreeMap<Ipv4Addr, Device>, scope: &BTreeSet<Ipv4Addr>) -> BTreeMap<String, Vec<Ipv4Addr>> {
    let mut nets: BTreeMap<String, Vec<Ipv4Addr>> = BTreeMap::new();
    for ip in scope {
        nets.entry(net_of(*ip)).or_default().push(*ip);
    }
    nets.retain(|_, ips| {
        let here: Vec<Ipv4Addr> = ips.iter().copied().filter(|ip| by_ip.get(ip).is_some_and(|d| d.via.contains("ping") && d.mac.is_empty() && !d.facts.contains_key(MAC))).collect();
        let first = here.first().map(|ip| &by_ip[ip].ports);
        // The last ones may still be on their way, and one port can have been too slow.
        let alike = here.iter().filter(|ip| Some(&by_ip[ip].ports) == first).count();
        let whole = nearly_all(here.len(), ips.len()) && alike * 20 >= here.len() * 19;
        *ips = here.into_iter().skip(1).collect();
        whole
    });
    nets
}
/// The written ranges that are not on a network of this computer.
fn far(ranges: &str, nics: &[Nic]) -> Vec<String> {
    let near = |ip: Ipv4Addr| ip.is_loopback() || nics.iter().any(|n| target::in_net(ip, n.ip, n.prefix));
    ranges.split([',', ';', ' ', '\n']).map(str::trim).filter(|r| target::parse(r).is_ok_and(|ips| !near(ips[0]))).map(str::to_string).collect()
}
/// The network of 254 addresses that this one is in: "192.168.2.0/24".
pub fn net_of(ip: Ipv4Addr) -> String {
    format!("{}/24", Ipv4Addr::from(u32::from(ip) & target::mask(24)))
}

/// How many addresses of a network behind a router are asked first.
const SAMPLE: usize = 12;
/// So many of the addresses of one network answer that one device must be speaking for all.
fn nearly_all(answer: usize, of: usize) -> bool {
    of >= 100 && answer * 20 >= of * 19
}
fn one_note(net: &str) -> String {
    format!("In {net} every address answers, all in the same way. So one device answers for the whole network, and it is listed once.")
}

/// Some routers answer themselves on a port of every address behind them, mostly on 53 for names. Seen from here,
/// every device there would have that port. So addresses that nobody uses are asked first: what answers even there
/// is the router.
struct Router {
    pinger: Option<Arc<Pinger>>,
    scope: Vec<Ipv4Addr>,
    mode: Mode,
    /// What was found out in earlier scans, for when no unused address is part of this one.
    before: BTreeMap<String, Vec<u16>>,
    nets: std::sync::Mutex<BTreeMap<String, Arc<tokio::sync::OnceCell<BTreeSet<u16>>>>>,
    samples: std::sync::Mutex<BTreeMap<String, Arc<tokio::sync::OnceCell<Sample>>>>,
}
/// A dozen addresses of a network, spread out: which answer a ping and which do not.
#[derive(Clone, Default)]
struct Sample {
    answer: Vec<Ipv4Addr>,
    silent: Vec<Ipv4Addr>,
}
impl Router {
    async fn speaks(&self, ip: Ipv4Addr, pace: &Pace) -> BTreeSet<u16> {
        let net = net_of(ip);
        let cell = self.nets.lock().unwrap().entry(net.clone()).or_default().clone();
        cell.get_or_init(|| async { self.ask(&net, pace).await.unwrap_or_else(|| self.before.get(&net).into_iter().flatten().copied().collect()) }).await.clone()
    }
    async fn sample(&self, net: &str, pace: &Pace) -> Sample {
        let cell = self.samples.lock().unwrap().entry(net.to_string()).or_default().clone();
        cell.get_or_init(|| self.pings(net, pace)).await.clone()
    }
    async fn pings(&self, net: &str, pace: &Pace) -> Sample {
        let Some(pinger) = self.pinger.as_ref() else { return Sample::default() };
        let mut maybe: Vec<Ipv4Addr> = self.scope.iter().copied().filter(|ip| net_of(*ip) == net).collect();
        // Spread out, and the same ones each time.
        maybe.sort_by_key(|ip| u32::from(ip.octets()[3]) * 97 % 256);
        maybe.truncate(SAMPLE);
        let mut pings = JoinSet::new();
        for ip in maybe.iter().copied() {
            pace.turn().await;
            let p = pinger.clone();
            pings.spawn(async move { p.ping(ip, Duration::from_millis(1000)).await.map(|_| ip) });
        }
        let answers: BTreeSet<Ipv4Addr> = pings.join_all().await.into_iter().flatten().collect();
        let (answer, silent) = maybe.into_iter().partition(|ip| answers.contains(ip));
        Sample { answer, silent }
    }
    /// It looks as if one device answers for this whole network: all of the sample are there, and the same ports are
    /// open on them. Whether that is so shows at the end of the sweep.
    async fn one_for_all(&self, net: &str, pace: &Pace) -> bool {
        let s = self.sample(net, pace).await;
        if s.answer.len() < SAMPLE {
            return false;
        }
        let ports: Vec<u16> = self.mode.ports().collect();
        let mut first = None;
        for ip in s.answer.into_iter().take(3) {
            let here = open_ports(ip, &ports, &BTreeSet::new(), pace, |_, _| {}).await;
            if *first.get_or_insert_with(|| here.clone()) != here {
                return false;
            }
        }
        true
    }
    async fn ask(&self, net: &str, pace: &Pace) -> Option<BTreeSet<u16>> {
        self.pinger.as_ref()?;
        let mut maybe = self.sample(net, pace).await.silent;
        maybe.truncate(3);
        if maybe.len() < 2 {
            return None;
        }
        let mut open: Option<BTreeSet<u16>> = None;
        for ip in maybe {
            let here = open_ports(ip, &self.mode.ports().collect::<Vec<_>>(), &BTreeSet::new(), pace, |_, _| {}).await;
            // On one of them there could be a device that does not answer a ping. Not on all of them.
            open = Some(open.map_or(here.clone(), |o| o.intersection(&here).copied().collect()));
        }
        open
    }
    /// What it found out now: the network, and the ports of the router.
    fn found(&self) -> BTreeMap<String, Vec<u16>> {
        self.nets.lock().unwrap().iter().filter_map(|(n, c)| Some((n.clone(), c.get()?.iter().copied().collect()))).collect()
    }
}
/// "The router itself answers ..." for each network where it does.
fn router_notes(found: &BTreeMap<String, Vec<u16>>) -> Vec<String> {
    let mut alike: BTreeMap<&Vec<u16>, Vec<String>> = BTreeMap::new();
    for (net, ports) in found {
        alike.entry(ports).or_default().push(net.clone());
    }
    alike.into_iter().filter_map(|(ports, nets)| router_note(&list(&nets), ports)).collect()
}
fn router_note(net: &str, ports: &[u16]) -> Option<String> {
    let names: Vec<String> = ports.iter().map(|p| format!("{} on port {p}", Some(services::port_name(*p)).filter(|n| !n.is_empty()).unwrap_or("something"))).collect();
    (!names.is_empty()).then(|| format!("In {net} the router itself answers for every address: {}. So that is not listed for the devices there.", names.join(", ")))
}
const MAIN: &[u16] = &[22, 80, 443, 554];
/// Which of these ports are open, all asked at the pace of the scan. `each`: as soon as one is known, open or not.
/// `known`: they were open before. One of those that keeps silent is asked once more, with more time: a single lost
/// packet must not make a device lose its web page. When nothing at all was heard, open or closed, the main ones are
/// asked once more as well: it answered the scan, so more likely it was busy.
pub async fn open_ports(ip: Ipv4Addr, ports: &[u16], known: &BTreeSet<u16>, pace: &Pace, mut each: impl FnMut(u16, bool)) -> BTreeSet<u16> {
    let mut all = JoinSet::new();
    let (mut open, mut again, mut main, mut heard) = (BTreeSet::new(), vec![], vec![], false);
    let mut take = |r: Result<(u16, Option<bool>), _>| {
        let Ok::<_, tokio::task::JoinError>((p, got)) = r else { return };
        if got.is_none() && known.contains(&p) {
            again.push(p);
            return;
        }
        if got.is_none() && MAIN.contains(&p) {
            main.push(p);
            return;
        }
        heard |= got.is_some();
        if got == Some(true) {
            open.insert(p);
        }
        each(p, got == Some(true));
    };
    for p in ports.iter().copied() {
        pace.turn().await;
        all.spawn(async move { (p, knock(ip, p, Duration::from_millis(1000)).await) });
        while let Some(r) = all.try_join_next() {
            take(r);
        }
    }
    while let Some(r) = all.join_next().await {
        take(r);
    }
    if !heard {
        again.append(&mut main);
    }
    for p in main {
        each(p, false);
    }
    for p in again {
        pace.turn().await;
        let yes = knock(ip, p, Duration::from_millis(2500)).await == Some(true);
        if yes {
            open.insert(p);
        }
        each(p, yes);
    }
    open
}

pub const UNSURE: &str = "Not sure here: whether two devices share one address. Checking that takes administrator rights, and this program does not ask for them.";

const SOURCES: &[(&str, &str)] = &[
    ("ping", "Ping"),
    ("arp", "Neighbours (ARP)"),
    ("ports", "Ports"),
    ("web", "Web pages"),
    ("sddp", "Control4 (SDDP)"),
    ("onvif", "Cameras (ONVIF)"),
    ("hikvision", "Hikvision and Luma"),
    ("ubiquiti", "Ubiquiti"),
    ("upnp", "UPnP"),
    ("mdns", "Bonjour (mDNS)"),
    ("netbios", "Windows names"),
    ("dns", "Names from DNS"),
    ("snmp", "SNMP"),
];

/// Start one. When one runs already that is a question, unless `instead` says that it may be stopped.
pub fn start(e: &Arc<Engine>, plan: Plan, instead: bool) -> AreaResult<()> {
    let pinger = e.pinger();
    let ping_only = plan.mode == Mode::Ping;
    let run = {
        let mut l = e.live.lock().unwrap();
        if l.status.running && !instead {
            let text = format!("A scan of {} is running. Stop it and scan {} instead?", l.status.ranges, plan.ranges);
            return Err(AreaError::new(409, "scan_running", text).with_detail(json!({ "confirm": "instead", "ranges": l.status.ranges })));
        }
        if let Some(t) = l.task.take() {
            t.abort();
        }
        let run = l.run + 1;
        let sources = SOURCES
            .iter()
            .map(|(key, label)| {
                let off = ping_only && !matches!(*key, "ping" | "arp");
                Source { key, label, state: if off { "off" } else { "waiting" }, ..Default::default() }
            })
            .collect();
        *l = Live {
            scope: plan.ips.iter().copied().collect(),
            nics: plan.nics.clone(),
            run,
            status: Status {
                running: true,
                ranges: plan.ranges.clone(),
                mode: plan.mode,
                speed: plan.speed,
                started: now(),
                total: plan.ips.len(),
                sources,
                ..Default::default()
            },
            ..Default::default()
        };
        let far = far(&plan.ranges, &plan.nics);
        if !far.is_empty() {
            l.status.notes.push(away(&far));
        }
        if let Err(why) = &pinger {
            l.status.source("ping", |s| {
                s.state = "failed";
                s.note = format!("This computer does not allow ping ({why}), so a device that keeps quiet may be missing from the list.");
            });
        }
        run
    };
    crate::ports::stop(e);
    e.scan_started();
    let me = e.clone();
    let task = tokio::spawn(async move {
        work(&me, plan, pinger.ok(), run).await;
        finish(&me, run, false);
    });
    e.live.lock().unwrap().task = Some(task.abort_handle());
    // Tell the screens what changed, a few times a second and not for every message.
    let me = e.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            me.publish_devices();
            let l = me.live.lock().unwrap();
            if l.run != run || !l.status.running {
                return;
            }
        }
    });
    Ok(())
}

pub fn stop(e: &Arc<Engine>) -> bool {
    let (run, was) = {
        let mut l = e.live.lock().unwrap();
        if let Some(t) = l.task.take() {
            t.abort();
        }
        (l.run, l.status.running)
    };
    if was {
        finish(e, run, true);
    }
    was
}

fn finish(e: &Arc<Engine>, run: u64, stopped: bool) {
    {
        let mut l = e.live.lock().unwrap();
        if l.run != run || !l.status.running {
            return;
        }
        l.status.running = false;
        l.status.stopped = stopped;
        l.status.ended = now();
        for s in &mut l.status.sources {
            if matches!(s.state, "running" | "waiting") {
                s.state = if stopped { "off" } else { "done" };
                if stopped {
                    s.note = "Stopped before it was done".into();
                }
            }
        }
    }
    e.scan_ended(!stopped);
    e.publish_devices();
}

async fn work(e: &Arc<Engine>, plan: Plan, pinger: Option<Arc<Pinger>>, run: u64) {
    let (tx, mut rx) = mpsc::unbounded_channel::<Hint>();
    let state = |key: &'static str, state: &'static str, note: String| {
        let mut l = e.live.lock().unwrap();
        if l.run == run {
            l.status.source(key, |s| {
                if s.state != "failed" && s.state != "off" {
                    (s.state, s.note) = (state, note)
                }
            });
        }
    };
    let pace = Arc::new(Pace::new(plan.speed));
    let mode = plan.mode;
    let before = sys::neighbours().await;
    let mut jobs = JoinSet::new();

    // Announcements, on every network that is part of the scan.
    if mode != Mode::Ping {
        let time = if mode == Mode::Deep { Duration::from_secs(12) } else { Duration::from_secs(7) };
        let on: Vec<Nic> = plan.nics.iter().filter(|n| plan.ips.iter().any(|ip| target::in_net(*ip, n.ip, n.prefix))).cloned().collect();
        for key in ["sddp", "onvif", "hikvision", "ubiquiti", "upnp", "mdns"] {
            if on.is_empty() {
                state(key, "off", String::new());
                continue;
            }
            state(key, "running", String::new());
            let (on, tx, me) = (on.clone(), tx.clone(), e.clone());
            jobs.spawn(async move {
                let (mut failed, mut note) = (vec![], String::new());
                let mut all = JoinSet::new();
                for n in on {
                    let (tx, me) = (tx.clone(), me.clone());
                    all.spawn(async move {
                        let fine = |r: std::io::Result<()>| r.map(|()| String::new());
                        let r = match key {
                            "sddp" => discover::sddp(&me.ears, &n, time, tx).await,
                            "onvif" => fine(discover::onvif(&n, time, tx).await),
                            "hikvision" => fine(discover::hikvision(&me.ears, &n, time, tx).await),
                            "ubiquiti" => fine(discover::ubiquiti(&n, time, tx).await),
                            "upnp" => fine(discover::ssdp(&n, time, tx).await),
                            _ => fine(discover::mdns(&me.ears, &n, time, tx).await),
                        };
                        (n.name, r)
                    });
                }
                while let Some(r) = all.join_next().await {
                    match r {
                        Ok((nic, Err(err))) => failed.push(format!("{nic}: {err}")),
                        Ok((_, Ok(n))) if !n.is_empty() => note = n,
                        _ => {}
                    }
                }
                let mut l = me.live.lock().unwrap();
                if l.run == run {
                    l.status.source(key, |s| {
                        s.state = if failed.is_empty() { "done" } else { "failed" };
                        s.note = if failed.is_empty() { note } else { format!("Could not listen on {}", failed.join(", ")) };
                    });
                }
            });
        }
    }

    // The wire itself, where that is allowed.
    let arps: Vec<(sys::Nic, Arc<Arp>)> = plan.nics.iter().filter_map(|n| Some((n.clone(), Arc::new(Arp::open(n).ok()?)))).collect();
    let mut listeners = JoinSet::new();
    for (_, a) in &arps {
        let (a, tx) = (a.clone(), tx.clone());
        listeners.spawn(async move {
            while let Some((ip, mac)) = a.heard().await {
                let _ = tx.send(Hint::new(ip, "arp").fact(MAC, mac));
            }
        });
    }
    // Without that right only the neighbour table tells, and it holds one device for each address.
    let near = |n: &&Nic| !n.mac.is_empty() && plan.ips.iter().any(|ip| target::in_net(*ip, n.ip, n.prefix));
    let sure = plan.nics.iter().filter(near).all(|n| arps.iter().any(|(a, _)| (a.ip, &a.system) == (n.ip, &n.system)));
    state("arp", "running", if sure { String::new() } else { UNSURE.into() });
    let (turns, mut changed) = mpsc::unbounded_channel();
    listeners.spawn(sys::watch_neighbours(turns));

    let near_by = {
        let nics = plan.nics.clone();
        move |ip: Ipv4Addr| ip.is_loopback() || nics.iter().any(|n| target::in_net(ip, n.ip, n.prefix))
    };
    let router = Arc::new(Router { pinger: pinger.clone(), scope: plan.ips.clone(), mode, before: e.job.lock().unwrap().router_ports.clone(), nets: Default::default(), samples: Default::default() });

    // The sweep.
    state("ping", "running", String::new());
    let sweep = {
        let (ips, tx, pace, pinger, me) = (plan.ips.clone(), tx.clone(), pace.clone(), pinger.clone(), e.clone());
        let (router, near_by) = (router.clone(), near_by.clone());
        async move {
            let mut out = JoinSet::new();
            for round in 0..2 {
                for (i, ip) in ips.iter().copied().enumerate() {
                    if round == 1 && me.live.lock().unwrap().by_ip.contains_key(&ip) {
                        continue;
                    }
                    pace.turn().await;
                    for (_, a) in arps.iter().filter(|(n, _)| target::in_net(ip, n.ip, n.prefix)) {
                        a.ask(ip);
                    }
                    let (tx, pinger) = (tx.clone(), pinger.clone());
                    // Behind a router nobody hears a neighbour: a device that does not answer a ping only shows by its ports.
                    let knocks = (round == 1 && mode != Mode::Ping && pinger.is_some() && !near_by(ip)).then(|| (router.clone(), pace.clone()));
                    out.spawn(async move {
                        let limit = Duration::from_millis(if round == 0 { 800 } else { 1500 });
                        match pinger {
                            Some(p) => {
                                if let Some(ms) = p.ping(ip, limit).await {
                                    let _ = tx.send(Hint { ms: Some(ms), ..Hint::new(ip, "ping") });
                                } else if let Some((router, pace)) = knocks {
                                    let not = router.speaks(ip, &pace).await;
                                    for port in [443, 80, 22].into_iter().filter(|p| !not.contains(p)) {
                                        pace.turn().await;
                                        if knock(ip, port, Duration::from_millis(900)).await == Some(true) {
                                            let _ = tx.send(Hint { ports: vec![(port, String::new())], ..Hint::new(ip, "ports") });
                                            break;
                                        }
                                    }
                                }
                            }
                            // A closed port answers as well as an open one.
                            None => {
                                if knock(ip, 80, limit).await.is_some() {
                                    let _ = tx.send(Hint::new(ip, "ports"));
                                }
                            }
                        }
                    });
                    if round == 0 {
                        me.live.lock().unwrap().status.done = i + 1;
                    }
                }
                while out.join_next().await.is_some() {}
            }
        }
    };
    let mut sweep = std::pin::pin!(sweep);
    let mut swept = false;

    // Every device that is found is then looked at more closely.
    let looks = Arc::new(Semaphore::new(16));
    let mut looked: BTreeSet<Ipv4Addr> = BTreeSet::new();
    let mut closer: JoinSet<()> = JoinSet::new();
    let mut table = tokio::time::interval(Duration::from_millis(600));
    let dns: Vec<String> = plan.nics.iter().flat_map(|n| n.dns.iter().cloned().chain(n.gateway.map(|g| g.to_string()))).collect::<BTreeSet<_>>().into_iter().collect();
    for k in ["ports", "web", "netbios", "dns", "snmp"] {
        if mode != Mode::Ping {
            state(k, "running", String::new());
        }
    }
    // This computer and its routers are known without asking.
    for n in &plan.nics {
        if plan.ips.contains(&n.ip) {
            let _ = tx.send(Hint::new(n.ip, "arp").fact(MAC, &n.mac).fact(NAME, sys::host_name()).fact("role", "this computer"));
        }
    }
    let open_before: BTreeMap<Ipv4Addr, BTreeSet<u16>> = e.job.lock().unwrap().before.iter().filter_map(|d| Some((d.ip.parse().ok()?, d.ports.keys().copied().collect()))).collect();
    let doors: Vec<Ipv4Addr> = e.job.lock().unwrap().found_doors.iter().filter_map(|d| d.parse().ok()).collect();
    let gateways: BTreeSet<Ipv4Addr> = plan.nics.iter().filter_map(|n| n.gateway).chain(doors).collect();
    let mut last_look: Option<tokio::time::Instant> = None;
    // What is heard from a network behind the router waits until it is clear whether one device answers for all of it.
    // Otherwise the list would fill with 254 devices that do not exist.
    let mut far: BTreeMap<String, Far> = BTreeMap::new();
    let mut verdicts: JoinSet<(String, bool)> = JoinSet::new();
    let mut ready: VecDeque<(Ipv4Addr, Hint)> = VecDeque::new();
    loop {
        tokio::select! {
            _ = &mut sweep, if !swept => {
                swept = true;
                state("ping", "done", String::new());
                for (net, f) in &mut far {
                    ready.extend(f.end(e, run, net, &plan.ips));
                }
            }
            _ = table.tick() => {
                let t = sys::neighbours().await;
                take_neighbours(e, run, &before, &t, &tx);
                // Done: nothing runs any more, and remembered neighbours had the time to prove themselves.
                if swept && closer.is_empty() && verdicts.is_empty() && jobs.is_empty() && rx.is_empty() {
                    match last_look {
                        None => last_look = Some(tokio::time::Instant::now()),
                        Some(t) if t.elapsed() > Duration::from_millis(1500) => break,
                        _ => {}
                    }
                } else { last_look = None }
            }
            Some(n) = changed.recv() => take_neighbours(e, run, &before, &HashMap::from([n]), &tx),
            Some(_) = closer.join_next() => {}
            Some(_) = jobs.join_next() => {}
            Some(h) = rx.recv() => {
                let Some(ip) = h.ip else { continue };
                if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() { continue }
                let h = if gateways.contains(&ip) { h.fact("role", "gateway") } else { h };
                if near_by(ip) || plan.ips.binary_search(&ip).is_err() {
                    ready.push_back((ip, h));
                } else {
                    let net = net_of(ip);
                    let f = far.entry(net.clone()).or_insert_with(|| {
                        let (router, pace) = (router.clone(), pace.clone());
                        verdicts.spawn(async move { let one = router.one_for_all(&net, &pace).await; (net, one) });
                        Far::default()
                    });
                    ready.extend(f.heard(ip, h));
                }
            }
            Some(Ok((net, one))) = verdicts.join_next() => if let Some(f) = far.get_mut(&net) {
                ready.extend(f.verdict(one));
                if swept {
                    ready.extend(f.end(e, run, &net, &plan.ips));
                }
            },
        }
        while let Some((ip, h)) = ready.pop_front() {
            take(e, run, ip, h);
            // Only addresses that were asked for are looked at; the others were only heard.
            if mode != Mode::Ping && plan.ips.binary_search(&ip).is_ok() && looked.insert(ip) {
                let (looks, pace, tx, dns) = (looks.clone(), pace.clone(), tx.clone(), dns.clone());
                let router = (!near_by(ip)).then(|| router.clone());
                let known = open_before.get(&ip).cloned().unwrap_or_default();
                closer.spawn(async move {
                    let not = match router { Some(r) => r.speaks(ip, &pace).await, None => BTreeSet::new() };
                    let _turn = looks.acquire().await;
                    let ports: Vec<u16> = mode.ports().filter(|p| !not.contains(p)).collect();
                    look(ip, &ports, &known, &pace, &tx, &dns).await;
                });
            }
        }
    }
    listeners.abort_all();
    let found = router.found();
    {
        let mut l = e.live.lock().unwrap();
        let mut j = e.job.lock().unwrap();
        if l.run == run {
            for (net, more) in echoes(&l.by_ip, &l.scope) {
                l.status.notes.push(one_note(&net));
                l.by_ip.retain(|ip, _| !more.contains(ip));
                j.before.retain(|d| !d.ip.parse().is_ok_and(|ip| more.contains(&ip)));
            }
        }
    }
    {
        let mut l = e.live.lock().unwrap();
        if l.run == run {
            l.status.notes.extend(router_notes(&found));
        }
    }
    e.job.lock().unwrap().router_ports.extend(found);
    state("arp", "done", if sure { String::new() } else { UNSURE.into() });
}

/// What was heard from one network behind the router.
#[derive(Default)]
struct Far {
    /// One device seems to answer for all of it. Nothing: not known yet.
    one: Option<bool>,
    /// The one that is listed for all.
    shown: Option<Ipv4Addr>,
    held: BTreeMap<Ipv4Addr, Vec<Hint>>,
}
impl Far {
    /// Gives what may be shown now.
    fn heard(&mut self, ip: Ipv4Addr, h: Hint) -> Option<(Ipv4Addr, Hint)> {
        if self.one == Some(false) || self.shown == Some(ip) {
            return Some((ip, h));
        }
        self.held.entry(ip).or_default().push(h);
        None
    }
    fn verdict(&mut self, one: bool) -> Vec<(Ipv4Addr, Hint)> {
        self.one = Some(one);
        if !one {
            return self.all();
        }
        let Some((ip, hints)) = self.held.pop_first() else { return vec![] };
        self.shown = Some(ip);
        hints.into_iter().map(|h| (ip, h)).collect()
    }
    fn all(&mut self) -> Vec<(Ipv4Addr, Hint)> {
        std::mem::take(&mut self.held).into_iter().flat_map(|(ip, hints)| hints.into_iter().map(move |h| (ip, h))).collect()
    }
    /// After the sweep: it was one device indeed, or everything that waited is shown after all.
    fn end(&mut self, e: &Arc<Engine>, run: u64, net: &str, scope: &[Ipv4Addr]) -> Vec<(Ipv4Addr, Hint)> {
        if self.one != Some(true) {
            return vec![];
        }
        let of = scope.iter().filter(|ip| net_of(**ip) == net).count();
        if !nearly_all(self.held.len() + 1, of) {
            return self.verdict(false);
        }
        let mut l = e.live.lock().unwrap();
        if l.run == run {
            l.status.notes.push(one_note(net));
            e.job.lock().unwrap().before.retain(|d| !d.ip.parse().is_ok_and(|ip| self.held.contains_key(&ip)));
        }
        vec![]
    }
}

fn take(e: &Arc<Engine>, run: u64, ip: Ipv4Addr, h: Hint) {
    let mut l = e.live.lock().unwrap();
    if l.run != run {
        return;
    }
    if h.leaving {
        return;
    }
    if h.source == "arp"
        && let Some((_, m)) = h.facts.iter().find(|(k, _)| *k == MAC)
    {
        l.macs.entry(ip).or_default().insert(m.clone());
    }
    // Somebody who only shouts on this cable was not reached at that address.
    let direct = matches!(h.source, "ping" | "ports") || l.nics.iter().any(|n| target::in_net(ip, n.ip, n.prefix));
    let over = if direct && l.by_ip.get(&ip).is_none_or(|d| d.over.is_empty()) { way(&l.nics, ip) } else { String::new() };
    let d = l.by_ip.entry(ip).or_insert_with(|| Device { ip: ip.to_string(), first_seen: now(), ..Default::default() });
    if !over.is_empty() {
        d.over = over;
    }
    let first = !d.via.contains(h.source);
    d.add(&h);
    if first {
        l.status.source(h.source, |s| s.found += 1);
    }
}

/// Two houses can use the same addresses, one of them over a VPN: so say which way was used.
fn way(nics: &[Nic], ip: Ipv4Addr) -> String {
    let card = |n: &Nic| if n.label == n.name || n.label.is_empty() { n.name.clone() } else { format!("{} ({})", n.label, n.name) };
    if let Some(n) = nics.iter().filter(|n| target::in_net(ip, n.ip, n.prefix)).max_by_key(|n| n.prefix) {
        return card(n);
    }
    let Some(from) = sys::source_for(ip) else { return String::new() };
    match nics.iter().find(|n| n.ip == from) {
        Some(n) => format!("{}, through {}", card(n), n.gateway.map_or("a router".into(), |g| format!("the router {g}"))),
        // The list of networks leaves out cards with one address and no neighbours.
        None => format!("A VPN (this computer is {from} there)"),
    }
}

fn take_neighbours(e: &Arc<Engine>, run: u64, before: &HashMap<Ipv4Addr, Neighbour>, t: &HashMap<Ipv4Addr, Neighbour>, tx: &mpsc::UnboundedSender<Hint>) {
    let l = e.live.lock().unwrap();
    if l.run != run {
        return;
    }
    for (ip, n) in t {
        let here = l.by_ip.get(ip);
        // Remembered from earlier and silent now is not proof that it is here.
        let proof = here.is_some() || n.fresh || !before.contains_key(ip) || before[ip].mac != n.mac;
        let known = l.macs.get(ip).is_some_and(|m| m.contains(&n.mac));
        if proof && !known && (l.scope.contains(ip) || here.is_some()) {
            let _ = tx.send(Hint::new(*ip, "arp").fact(MAC, &n.mac));
        }
    }
}

/// Is a port open (`true`), closed (`false`), or silent (`None`)?
pub async fn knock(ip: Ipv4Addr, port: u16, limit: Duration) -> Option<bool> {
    match tokio::time::timeout(limit, tokio::net::TcpStream::connect((ip, port))).await {
        Ok(Ok(_)) => Some(true),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::ConnectionRefused => Some(false),
        _ => None,
    }
}

async fn look(ip: Ipv4Addr, ports: &[u16], known: &BTreeSet<u16>, pace: &Pace, tx: &mpsc::UnboundedSender<Hint>, dns: &[String]) {
    let send = |h: Option<Hint>| {
        if let Some(h) = h {
            let _ = tx.send(h);
        }
    };
    let limit = Duration::from_millis(1200);
    let names = async {
        pace.turn().await;
        send(discover::reverse_name(ip, dns, limit).await);
        pace.turn().await;
        send(discover::netbios(ip, limit).await);
        pace.turn().await;
        send(discover::snmp_there(ip, limit).await);
    };
    let ports = look_at_ports(ip, ports, known, pace, tx, |_, _| {});
    tokio::join!(names, ports);
}
/// The most pages that are read on one device.
const PAGES: usize = 12;
/// Which of these ports are open, and what answers there: greetings and web pages.
pub async fn look_at_ports(ip: Ipv4Addr, ports: &[u16], known: &BTreeSet<u16>, pace: &Pace, tx: &mpsc::UnboundedSender<Hint>, mut each: impl FnMut(u16, bool)) {
    let open = open_ports(ip, ports, known, pace, |p, yes| {
        if yes {
            let _ = tx.send(Hint { ports: vec![(p, String::new())], ..Hint::new(ip, "ports") });
        }
        each(p, yes);
    })
    .await;
    for p in [21, 22].into_iter().filter(|p| open.contains(p)) {
        if let Some(h) = banner(ip, p).await {
            let _ = tx.send(h);
        }
    }
    let mut pages: Vec<u16> = open.into_iter().filter(|p| !services::never_web(*p)).collect();
    // The plain page of a device is the quickest, and says best what it is.
    pages.sort_by_key(|p| (*p != 80, *p != 443, *p));
    let mut named = BTreeSet::new();
    for p in pages.into_iter().take(PAGES) {
        pace.turn().await;
        let Some(mut h) = web(ip, p).await else { continue };
        // The first page that says who it is counts for the device; the others keep their titles to themselves.
        h.facts.retain(|(what, v)| !(*what == TITLE && is_noise(v)) && !named.contains(what));
        named.extend(h.facts.iter().map(|(what, _)| *what));
        let _ = tx.send(h);
    }
}

/// The first line a service says by itself.
async fn banner(ip: Ipv4Addr, port: u16) -> Option<Hint> {
    use tokio::io::AsyncReadExt;
    let go = async {
        let mut s = tokio::net::TcpStream::connect((ip, port)).await.ok()?;
        let mut b = [0u8; 256];
        let n = s.read(&mut b).await.ok()?;
        String::from_utf8_lossy(&b[..n]).lines().next().map(|l| l.chars().filter(|c| !c.is_control()).take(80).collect::<String>())
    };
    let line = tokio::time::timeout(Duration::from_secs(2), go).await.ok()??;
    Some(Hint { ports: vec![(port, line)], ..Hint::new(ip, "banner") })
}

/// The page on this port. Which way it speaks, plain or secure, is tried out where the number does not tell.
async fn web(ip: Ipv4Addr, port: u16) -> Option<Hint> {
    let ask = async |tls: bool| {
        let url = Url { tls, host: ip.to_string(), port, path: "/".into() };
        let limit = Duration::from_secs(if matches!(port, 80 | 443) { 5 } else { 3 });
        Request::get(url).limit(limit).most(64 << 10).send().await.ok()
    };
    let first = services::secure(port);
    // "The plain HTTP request was sent to HTTPS port"
    let wrong_way = |r: &crate::http::Reply| r.tls.is_none() && r.status == 400 && r.text().to_lowercase().contains("https");
    let r = match ask(first).await {
        Some(r) if !first && wrong_way(&r) => ask(true).await.or(Some(r)),
        None if !matches!(port, 80 | 443) => ask(!first).await,
        r => r,
    }?;
    let mut h = read_page(ip, port, &r);
    if wrong_way(&r) {
        // It only opens for whoever asks by its name. A browser gets further, and only the secure way.
        h.pages = vec![(port, Page { tls: true, title: String::new() })];
        h.facts.retain(|f| f.0 != TITLE);
    }
    Some(h)
}
fn read_page(ip: Ipv4Addr, port: u16, r: &crate::http::Reply) -> Hint {
    let mut h = Hint::new(ip, "web");
    let mut page = Page { tls: r.tls.is_some(), title: String::new() };
    if r.status < 400
        && let Some(t) = title(&r.text())
    {
        page.title = t;
    }
    if r.status == 401 {
        h.lock = true;
        // The question for the password often names the device.
        let ask = r.header("www-authenticate").unwrap_or("");
        if let Some((_, rest)) = ask.split_once("realm=\"") {
            page.title = rest.split('"').next().unwrap_or("").into();
        }
    }
    h = h.fact(TITLE, &page.title);
    if is_noise(&page.title) {
        page.title.clear();
    }
    let server = r.header("server").unwrap_or("").chars().take(60).collect::<String>();
    h = h.fact("server", &server);
    if let Some(c) = r.tls.as_ref().and_then(|t| t.chain.first()) {
        h = h.fact(CERTIFICATE, &c.subject);
    }
    h.ports.push((port, server));
    h.pages.push((port, page));
    h
}

/// What was there before this scan.
#[derive(Default)]
pub struct Past {
    /// Addresses that a scan asked before, all the way to its end. Only there somebody can be new.
    pub asked: BTreeSet<Ipv4Addr>,
    /// Such a scan also listened to announcements.
    pub heard: bool,
    /// The last scan was stopped: what it marked as new still is.
    pub stopped: bool,
}
impl Past {
    /// Nobody was there when it was looked for the last time.
    fn new_here(&self, d: &Device, l: &Live) -> bool {
        // An address that nobody asks was only heard now, and could have been heard before.
        d.ip.parse::<Ipv4Addr>().is_ok_and(|ip| self.asked.contains(&ip) || self.heard && !l.scope.contains(&ip))
    }
}

/// What was known of this device and was not asked now stays known. Only what was asked and did not
/// answer is over, and that is only sure when the scan came to its end.
fn remember(d: &mut Device, k: &Device, l: &Live) {
    let done = !l.status.running && !l.status.stopped && l.status.ended > 0;
    let mode = l.status.mode;
    let looked = done && mode != Mode::Ping && d.ip.parse().is_ok_and(|ip| l.scope.contains(&ip));
    let listened = looked && d.via.contains("mdns");
    for (what, said) in &k.facts {
        // Who told a name before and was not heard now still counts. A version or an address of then does not stand
        // beside the one of now.
        let who_it_is = matches!(what.as_str(), NAME | MODEL | MAKER | TYPE | PROXY | "host" | "role");
        match d.facts.get_mut(what) {
            None => drop(d.facts.insert(what.clone(), said.clone())),
            Some(have) if who_it_is => {
                for (who, v) in said {
                    have.entry(who.clone()).or_insert_with(|| v.clone());
                }
            }
            Some(_) => {}
        }
    }
    for (p, says) in &k.ports {
        // What was announced on a port of its own choice is announced again, often on another one.
        let free = services::announced_name(says) && services::port_name(*p).is_empty();
        if let Some(now) = d.ports.get_mut(p) {
            if now.is_empty() {
                *now = says.clone();
            }
        } else if !(looked && mode.asks(*p) || listened && free) {
            d.ports.insert(*p, says.clone());
        }
    }
    for (p, page) in &k.pages {
        if d.ports.contains_key(p) {
            d.pages.entry(*p).or_insert_with(|| page.clone());
        }
    }
    if !listened {
        d.services.extend(k.services.iter().filter(|s| !(looked && *s == "SNMP")).cloned());
    }
    if !looked {
        d.lock |= k.lock;
    }
    if !d.kind_given && !k.kind.is_empty() && !k.kind_given {
        d.kind = k.kind.clone();
    }
}

/// The one list: what was known, with what is heard now.
pub fn rows(l: &Live, known: &[Device], past: &Past, next: &mut i64, ids: &mut HashMap<String, i64>) -> Vec<Device> {
    let mut now_here: Vec<Device> = vec![];
    // Addresses with more than one device. Which of them was heard last is chance.
    let shared = |ip: &str| ip.parse::<Ipv4Addr>().ok().and_then(|ip| l.macs.get(&ip)).filter(|m| m.len() > 1);
    let warn = |m: &BTreeSet<String>| format!("Two devices use this address: {}", m.iter().map(|m| describe(m)).collect::<Vec<_>>().join(" and "));
    // One device with several addresses is one row. More than four is a router that answers for others.
    let mut by_mac: BTreeMap<String, Vec<Device>> = BTreeMap::new();
    for d in l.by_ip.values() {
        let mut d = d.clone();
        d.settle();
        if let Some(m) = shared(&d.ip) {
            d.problems.push(warn(m));
            // The row stays with the one that had this address before.
            if let Some(k) = known.iter().filter(|k| k.ip == d.ip && m.contains(&k.mac)).min_by_key(|k| k.mark == "gone") {
                d.mac = k.mac.clone();
            }
        }
        if d.mac.is_empty() { now_here.push(d) } else { by_mac.entry(d.mac.clone()).or_default().push(d) }
    }
    for (mac, mut all) in by_mac {
        if all.len() == 1 || all.len() > 4 || all.iter().any(|d| !d.problems.is_empty()) {
            now_here.extend(all);
            continue;
        }
        let old = known.iter().find(|k| k.mac == mac).map(|k| k.ip.clone());
        all.sort_by_key(|d| (Some(&d.ip) != old.as_ref(), std::cmp::Reverse(d.ports.len()), d.ip.parse::<Ipv4Addr>().ok()));
        let mut one = all.remove(0);
        for d in all {
            one.ports.extend(d.ports);
            one.services.extend(d.services);
            one.pages.extend(d.pages);
            one.via.extend(d.via);
            for (what, said) in d.facts {
                let have = one.facts.entry(what).or_default();
                for (s, v) in said {
                    have.entry(s).or_insert(v);
                }
            }
            for ip in std::iter::once(d.ip).chain(d.also) {
                if ip != one.ip && !one.also.contains(&ip) {
                    one.also.push(ip);
                }
            }
        }
        one.settle();
        now_here.push(one);
    }

    let mut used = BTreeSet::new();
    for d in &mut now_here {
        let same = |k: &Device| if !d.mac.is_empty() && !k.mac.is_empty() { k.mac == d.mac } else { k.ip == d.ip };
        // A router has many MAC addresses, and tells one of them on one day and another one on the next.
        let says = |a: &Device, mac: &str| a.facts.get(MAC).is_some_and(|m| m.values().any(|v| v == mac));
        let also = |k: &Device| k.ip == d.ip && !d.mac.is_empty() && !k.mac.is_empty() && shared(&d.ip).is_none() && (says(k, &d.mac) || says(d, &k.mac));
        let free = |k: &Device| !used.contains(&k.id);
        let old = known.iter().position(|k| same(k) && free(k)).or_else(|| known.iter().position(|k| also(k) && free(k)));
        // Two devices took turns on one address: the note belongs to neither for sure, so it stays.
        if let Some(i) = old {
            let k = &known[i];
            used.insert(k.id);
            (d.id, d.first_seen, d.given, d.note) = (k.id, k.first_seen, k.given.clone(), k.note.clone());
            if k.kind_given {
                (d.kind, d.kind_given) = (k.kind.clone(), true);
            }
            d.changes = d.differs(k);
            // Matched by one of its MAC addresses: it is the same one.
            d.changes.retain(|c| !c.starts_with("Another device"));
            // Whose model and version were heard is chance, too.
            if shared(&d.ip).is_some() {
                d.changes.retain(|c| c.starts_with("Address was"));
            }
            remember(d, k, l);
            if d.mac.is_empty() {
                d.mac = k.mac.clone();
            }
            d.settle();
            if !d.changes.is_empty() {
                d.mark = "changed".into();
            } else if past.stopped && k.mark == "new" {
                d.mark = "new".into();
            }
        } else {
            // The number of whoever had this address before stays with that one: it is still in the list.
            d.id = match ids.get(&d.ip) {
                Some(id) if !known.iter().any(|k| k.id == *id) => *id,
                _ => {
                    *next += 1;
                    ids.insert(d.ip.clone(), *next);
                    *next
                }
            };
            if past.new_here(d, l) {
                d.mark = "new".into();
                if let Some(k) = known.iter().find(|k| k.ip == d.ip && k.mac != d.mac && !k.mac.is_empty()) {
                    d.changes.push(format!("{} had this address before", k.label()));
                }
            }
        }
        check_address(d, l);
    }
    // It had a row of its own until somebody said that this is one device.
    let part = |k: &Device| k.mac.is_empty() && now_here.iter().any(|d| d.also.contains(&k.ip));
    // Written down twice under two of its MAC addresses. What a person wrote about it is never dropped.
    let says = |a: &Device, mac: &str| a.facts.get(MAC).is_some_and(|m| m.values().any(|v| v == mac));
    let twin = |k: &Device| k.given.is_empty() && k.note.is_empty() && !k.mac.is_empty() && shared(&k.ip).is_none() && now_here.iter().any(|d| d.ip == k.ip && !d.mac.is_empty() && (says(k, &d.mac) || says(d, &k.mac)));
    let rest: Vec<Device> = known.iter().filter(|k| !used.contains(&k.id) && !part(k) && !twin(k)).cloned().collect();
    for mut k in rest {
        k.changes.clear();
        k.problems.clear();
        // How fast it answered some day is not how it answers now.
        k.ms = None;
        // It is here, at an address that another device has as well. That one has the row above.
        let heard = l.macs.iter().filter(|(_, m)| m.len() > 1 && m.contains(&k.mac)).min_by_key(|(ip, _)| ip.to_string() != k.ip);
        if let Some((ip, m)) = heard {
            k.problems.push(warn(m));
            k.mark = String::new();
            if ip.to_string() != k.ip {
                k.changes.push(format!("Address was {}", k.ip));
                (k.ip, k.mark) = (ip.to_string(), "changed".into());
            }
            k.last_seen = l.by_ip.get(ip).map_or(k.last_seen, |d| d.last_seen);
            now_here.push(k);
            continue;
        }
        let asked = l.status.mode.finds(&k) && k.ip.parse().is_ok_and(|ip| l.scope.contains(&ip));
        // Not asked is not gone.
        k.mark = if asked && !l.status.running && !l.status.stopped && l.status.ended > 0 { "gone" } else { "unchecked" }.into();
        now_here.push(k);
    }
    now_here.sort_by_key(|d| d.ip.parse::<Ipv4Addr>().map(u32::from).unwrap_or(u32::MAX));
    now_here
}
fn describe(mac: &str) -> String {
    crate::vendor::maker(mac).map_or(mac.to_string(), |m| format!("{mac} ({m})"))
}

/// Is it on a subnet this computer cannot talk to, or set up with a mask or gateway that does not fit?
fn check_address(d: &mut Device, l: &Live) {
    let Ok(ip) = d.ip.parse::<Ipv4Addr>() else { return };
    let home = l.nics.iter().find(|n| target::in_net(ip, n.ip, n.prefix));
    let heard = ["sddp", "onvif", "hikvision", "ubiquiti", "upnp", "mdns", "arp"].iter().any(|s| d.via.contains(*s));
    if home.is_none()
        && let Some(by) = d.fact(THROUGH)
    {
        // Another network of the same house. Its router passes on what devices say.
        d.over = format!("Another network, heard through the router {by}");
    } else if home.is_none() && !ip.is_loopback() && heard && !l.nics.is_empty() {
        let own: Vec<String> = l.nics.iter().filter(|n| !n.virtual_net || l.nics.len() == 1).map(target::usual).collect();
        d.problems.push(if ip.is_link_local() {
            "It gave itself an address (169.254...), because no router gave it one.".into()
        } else {
            format!("Wrong subnet: it is on this cable, but its address does not belong to {}.", own.join(" or "))
        });
    }
    if let (Some(n), Some(mask)) = (home, d.fact(MASK).and_then(|m| m.parse::<Ipv4Addr>().ok()))
        && u32::from(mask) != target::mask(n.prefix)
    {
        d.problems.push(format!("Its subnet mask is {mask}, this network uses {}.", Ipv4Addr::from(target::mask(n.prefix))));
    }
    if let (Some(n), Some(g)) = (home, d.fact(GATEWAY).and_then(|m| m.parse::<Ipv4Addr>().ok()))
        && n.gateway.is_some_and(|w| w != g)
    {
        d.problems.push(format!("Its gateway is {g}, this network's is {}.", n.gateway.unwrap()));
    }
}

/// What a click on Scan would do, and what has to be confirmed.
pub fn plan(ranges: Option<&str>, mode: Mode, speed: Speed, outside_ok: bool, nics: Vec<Nic>) -> AreaResult<Plan> {
    let ranges = match ranges.map(str::trim).filter(|r| !r.is_empty()) {
        Some(r) => r.to_string(),
        None => {
            let n = nics.iter().find(|n| n.default).or(nics.iter().find(|n| !n.virtual_net)).or(nics.first());
            n.map(target::usual).ok_or_else(|| AreaError::conflict("This computer is not on a network. Plug in a cable or join a Wi-Fi network first."))?
        }
    };
    let ips = target::parse(&ranges)?;
    target::check(&ips, &nics, outside_ok)?;
    Ok(Plan { ranges, ips, nics, mode, speed })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().unwrap()
    }
    fn live(hints: Vec<Hint>) -> Live {
        let mut l = Live { nics: vec![Nic { name: "eth0".into(), ip: ip("10.77.0.1"), prefix: 24, gateway: Some(ip("10.77.0.254")), ..Default::default() }], ..Default::default() };
        l.scope = target::parse("10.77.0.0/24").unwrap().into_iter().collect();
        for h in hints {
            let a = h.ip.unwrap();
            for (k, v) in &h.facts {
                if *k == MAC && h.source == "arp" {
                    l.macs.entry(a).or_default().insert(v.clone());
                }
            }
            l.by_ip.entry(a).or_insert_with(|| Device { ip: a.to_string(), ..Default::default() }).add(&h);
        }
        l.status.ended = 1;
        l
    }
    fn arp(a: &str, mac: &str) -> Hint {
        Hint::new(ip(a), "arp").fact(MAC, mac)
    }
    fn list(l: &Live, known: &[Device], first: bool) -> Vec<Device> {
        let past = if first { Past::default() } else { Past { asked: target::parse("10.77.0.0/24").unwrap().into_iter().collect(), heard: true, stopped: false } };
        rows(l, known, &past, &mut 100, &mut HashMap::new())
    }

    #[test]
    fn a_moved_device_keeps_its_name() {
        let mut known = list(&live(vec![arp("10.77.0.10", "00:0F:FF:00:00:01"), arp("10.77.0.11", "00:0F:FF:00:00:02")]), &[], true);
        assert!(known.iter().all(|d| d.mark.is_empty()), "the first scan marks nothing");
        known[0].given = "Rack controller".into();
        known[1].ms = Some(0.4);
        let r = list(&live(vec![arp("10.77.0.50", "00:0F:FF:00:00:01"), arp("10.77.0.12", "00:0F:FF:00:00:03")]), &known, false);
        let by = |i: &str| r.iter().find(|d| d.ip == i).unwrap();
        assert_eq!((by("10.77.0.50").name.as_str(), by("10.77.0.50").mark.as_str()), ("Rack controller", "changed"));
        assert_eq!(by("10.77.0.50").changes, ["Address was 10.77.0.10"]);
        assert_eq!(by("10.77.0.12").mark, "new");
        assert_eq!((by("10.77.0.11").mark.as_str(), by("10.77.0.11").ms), ("gone", None));
    }

    #[test]
    fn a_replaced_device_gets_its_own_row() {
        // The old one stays in the list as gone, at the same address: two rows, two numbers.
        let known = list(&live(vec![arp("10.77.0.31", "00:0F:FF:00:00:01")]), &[], true);
        let mut ids: HashMap<String, i64> = known.iter().map(|d| (d.ip.clone(), d.id)).collect();
        let l = live(vec![arp("10.77.0.31", "28:FF:3C:00:00:02")]);
        let mut next = 200;
        let r = rows(&l, &known, &Past::default(), &mut next, &mut ids);
        assert_eq!(r.len(), 2);
        assert_ne!(r[0].id, r[1].id);
        let again = rows(&l, &known, &Past::default(), &mut next, &mut ids);
        assert_eq!(r.iter().map(|d| d.id).collect::<Vec<_>>(), again.iter().map(|d| d.id).collect::<Vec<_>>(), "the numbers stay while it scans");
    }

    #[test]
    fn not_asked_is_not_gone() {
        let known = list(&live(vec![arp("10.77.0.10", "00:0F:FF:00:00:01")]), &[], true);
        let mut l = live(vec![]);
        l.scope = target::parse("10.77.0.100-120").unwrap().into_iter().collect();
        assert_eq!(list(&l, &known, false)[0].mark, "unchecked");
        l = live(vec![]);
        l.status.stopped = true;
        assert_eq!(list(&l, &known, false)[0].mark, "unchecked");
    }

    #[test]
    fn address_problems() {
        let r = list(
            &live(vec![
                arp("10.77.0.10", "00:0F:FF:00:00:01"),
                arp("10.77.0.10", "00:0E:58:00:00:02"),
                Hint::new(ip("192.168.1.64"), "hikvision").fact(MAC, "BC:AD:28:00:00:01"),
                Hint::new(ip("10.77.0.20"), "hikvision").fact(MASK, "255.255.0.0").fact(GATEWAY, "10.77.0.1"),
            ]),
            &[],
            true,
        );
        let far = list(&live(vec![Hint::new(ip("10.88.0.24"), "mdns").fact(NAME, "Studio Mac").fact(THROUGH, "10.77.0.254")]), &[], true);
        assert!(far[0].problems.is_empty() && far[0].over.contains("10.77.0.254"), "{far:#?}");
        let p = |i: &str| r.iter().find(|d| d.ip == i).unwrap().problems.join(" ");
        assert!(p("10.77.0.10").contains("Two devices") && p("10.77.0.10").contains("Sonos"));
        assert!(p("192.168.1.64").contains("Wrong subnet"));
        assert!(p("10.77.0.20").contains("mask") && p("10.77.0.20").contains("gateway"));
    }

    #[test]
    fn two_devices_on_one_address_are_neither_new_nor_gone() {
        let (a, b) = ("00:0F:FF:00:00:01", "28:FF:3C:00:00:02");
        let tv = |i: &str, model: &str| Hint::new(ip(i), "upnp").fact(MODEL, model);
        let mut known = list(&live(vec![arp("10.77.0.34", a), arp("10.77.0.34", b), tv("10.77.0.34", "TV")]), &[], true);
        assert_eq!((known.len(), known[0].mac.as_str()), (1, b));
        known[0].given = "Bedroom".into();
        // The other one was heard last this time.
        for turn in [vec![arp("10.77.0.34", b), arp("10.77.0.34", a), tv("10.77.0.34", "Bridge")], vec![arp("10.77.0.34", a), arp("10.77.0.34", b)]] {
            let r = list(&live(turn), &known, false);
            assert_eq!((r.len(), r[0].id, r[0].name.as_str(), r[0].mark.as_str()), (1, known[0].id, "Bedroom", ""), "{r:#?}");
            assert!(r[0].problems[0].contains("Two devices"));
        }
        // Only the other one is there now: that is another device.
        let r = list(&live(vec![arp("10.77.0.34", a)]), &known, false);
        assert_eq!(r.iter().map(|d| (d.mac.as_str(), d.mark.as_str())).collect::<BTreeSet<_>>(), BTreeSet::from([(a, "new"), (b, "gone")]));
    }

    #[test]
    fn somebody_took_the_address_of_another() {
        let (a, b) = ("00:0F:FF:00:00:01", "28:FF:3C:00:00:02");
        let known = list(&live(vec![arp("10.77.0.34", a), arp("10.77.0.35", b)]), &[], true);
        let r = list(&live(vec![arp("10.77.0.34", a), arp("10.77.0.34", b)]), &known, false);
        let by = |m: &str| r.iter().find(|d| d.mac == m).unwrap();
        assert_eq!((r.len(), by(a).mark.as_str(), by(a).id), (2, "", known[0].id));
        // It answered, so it is not gone: it is where the other one is.
        assert_eq!((by(b).ip.as_str(), by(b).mark.as_str(), by(b).id), ("10.77.0.34", "changed", known[1].id));
        assert_eq!(by(b).changes, ["Address was 10.77.0.35"]);
        assert!(r.iter().all(|d| d.problems[0].contains("Two devices")));
        // And so it stays.
        let again = list(&live(vec![arp("10.77.0.34", b), arp("10.77.0.34", a)]), &r, false);
        assert_eq!(again.iter().map(|d| (d.id, d.mark.as_str())).collect::<BTreeSet<_>>(), BTreeSet::from([(known[0].id, ""), (known[1].id, "")]));
    }

    #[test]
    fn says_which_way() {
        let nics = [
            Nic { name: "eth0".into(), label: "Wired".into(), ip: ip("127.0.0.5"), prefix: 24, ..Default::default() },
            Nic { name: "wlan0".into(), label: "Wi-Fi".into(), ip: ip("10.77.0.1"), prefix: 16, ..Default::default() },
            Nic { name: "tap0".into(), label: "Virtual".into(), ip: ip("10.77.5.1"), prefix: 24, ..Default::default() },
        ];
        assert_eq!(way(&nics, ip("10.77.9.9")), "Wi-Fi (wlan0)");
        assert_eq!(way(&nics, ip("10.77.5.9")), "Virtual (tap0)", "the smaller network wins, as in the system");
    }

    #[test]
    fn two_addresses_of_one_device_are_one_row() {
        let r = list(&live(vec![arp("10.77.0.10", "00:0F:FF:00:00:01"), arp("10.77.0.11", "00:0F:FF:00:00:01")]), &[], true);
        assert_eq!((r.len(), r[0].also.len()), (1, 1));
        // The device says it itself, and what was a row before is none any more.
        let l = |also: Vec<Ipv4Addr>| live(vec![Hint { also, ..Hint::new(ip("10.77.0.10"), "mdns") }]);
        let mut known = list(&l(vec![]), &[], true);
        known.push(Device { id: 7, ip: "172.18.0.1".into(), ..Default::default() });
        let r = list(&l(vec![ip("172.18.0.1")]), &known, false);
        assert_eq!((r.len(), r[0].also.clone()), (1, vec!["172.18.0.1".to_string()]));
    }

    fn ports(a: &str, p: &[u16]) -> Hint {
        Hint { ports: p.iter().map(|p| (*p, String::new())).collect(), ..Hint::new(ip(a), "ports") }
    }

    #[test]
    fn a_ping_forgets_nothing() {
        let a = "10.77.0.41";
        let bonjour = Hint { services: vec!["_ipp._tcp".into()], ports: vec![(41000, "Spotify".into())], ..Hint::new(ip(a), "mdns").fact(NAME, "Office LaserJet") };
        let known = list(&live(vec![arp(a, "00:0F:FF:00:00:01"), bonjour, ports(a, &[80, 9000])]), &[], true);
        assert_eq!(known[0].kind, "printer");
        let mut l = live(vec![arp(a, "00:0F:FF:00:00:01"), Hint { ms: Some(1.0), ..Hint::new(ip(a), "ping") }]);
        l.status.mode = Mode::Ping;
        let r = list(&l, &known, false);
        assert_eq!((r[0].kind.as_str(), r[0].name.as_str(), r[0].ports.len(), r[0].answers.len()), ("printer", "Office LaserJet", 3, known[0].answers.len()), "{r:#?}");
        // A normal scan asks port 80 and not 9000: only of 80 it can say that it is closed.
        let r = list(&live(vec![arp(a, "00:0F:FF:00:00:01")]), &known, false);
        assert_eq!((r[0].ports.keys().copied().collect::<Vec<_>>(), r[0].kind.as_str()), (vec![9000, 41000], "printer"));
        // While it runs, and when it was stopped, nothing is over.
        l = live(vec![arp(a, "00:0F:FF:00:00:01")]);
        l.status.stopped = true;
        assert_eq!(list(&l, &known, false)[0].ports.len(), 3);
    }

    #[test]
    fn a_ping_cannot_miss_what_never_answers_one() {
        let known = list(&live(vec![ports("10.88.0.5", &[22]), Hint::new(ip("10.88.0.6"), "ping")]), &[], true);
        let marks = |mode: Mode| {
            let mut l = live(vec![]);
            l.scope = target::parse("10.88.0.0/24").unwrap().into_iter().collect();
            l.status.mode = mode;
            list(&l, &known, false).iter().map(|d| d.mark.clone()).collect::<Vec<_>>()
        };
        assert_eq!(marks(Mode::Ping), ["unchecked", "gone"]);
        assert_eq!(marks(Mode::Normal), ["gone", "gone"]);
    }

    #[test]
    fn new_only_where_a_whole_scan_was_before() {
        // The first scan was stopped after one device. The next one finds the others: they were there all along.
        let known = list(&live(vec![arp("10.77.0.10", "00:0F:FF:00:00:01")]), &[], true);
        let both = || live(vec![arp("10.77.0.10", "00:0F:FF:00:00:01"), arp("10.77.0.11", "00:0F:FF:00:00:02")]);
        let none = Past { stopped: true, ..Default::default() };
        assert!(rows(&both(), &known, &none, &mut 100, &mut HashMap::new()).iter().all(|d| d.mark.is_empty()));
        // After a whole one it is new, and stays that through a stopped one.
        let mut r = list(&both(), &known, false);
        assert_eq!(r[1].mark, "new");
        r[1].id = 7;
        let after = Past { stopped: true, asked: both().scope, heard: true };
        assert_eq!(rows(&both(), &r, &after, &mut 100, &mut HashMap::new())[1].mark, "new");
        assert_eq!(list(&both(), &r, false)[1].mark, "");
        // Another network for the first time: nobody there is new.
        let mut l = live(vec![Hint::new(ip("10.88.0.5"), "ping")]);
        l.scope = target::parse("10.88.0.0/24").unwrap().into_iter().collect();
        assert_eq!(list(&l, &known, false).iter().find(|d| d.ip == "10.88.0.5").unwrap().mark, "");
    }

    #[tokio::test]
    async fn every_port_is_counted_once() {
        // 192.0.2.x leads nowhere: silent or refused, and each port gets exactly one answer.
        let pace = Pace::of(1000.0);
        let mut seen = vec![];
        let ports = [80, 81, 443, 9999];
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = l.local_addr().unwrap().port();
        open_ports(Ipv4Addr::new(192, 0, 2, 77), &ports, &BTreeSet::from([81]), &pace, |p, yes| seen.push((p, yes))).await;
        seen.sort_unstable();
        assert_eq!(seen, ports.map(|p| (p, false)));
        assert_eq!(open_ports(Ipv4Addr::LOCALHOST, &[1, open], &BTreeSet::new(), &pace, |_, _| {}).await, BTreeSet::from([open]));
    }

    #[test]
    fn a_network_waits_until_it_is_clear_who_answers() {
        let ip = |n: u8| Ipv4Addr::new(192, 0, 2, n);
        let hint = |n: u8| Hint::new(ip(n), "ping");
        let shown = |v: Vec<(Ipv4Addr, Hint)>| v.into_iter().map(|x| x.0.octets()[3]).collect::<Vec<_>>();
        let mut f = Far::default();
        assert!(f.heard(ip(7), hint(7)).is_none() && f.heard(ip(3), hint(3)).is_none());
        // Devices of their own: all are shown, and from now on at once.
        assert_eq!(shown(f.verdict(false)), [3, 7]);
        assert!(f.heard(ip(9), hint(9)).is_some());
        // One for all: only that one is shown, the rest is still there if it turns out wrong.
        let mut f = Far::default();
        for n in [7, 3, 5] {
            f.heard(ip(n), hint(n));
        }
        assert_eq!(shown(f.verdict(true)), [3]);
        assert!(f.heard(ip(3), hint(3)).is_some() && f.heard(ip(8), hint(8)).is_none());
        assert_eq!(shown(f.verdict(false)), [5, 7, 8]);
        assert!(nearly_all(250, 254) && !nearly_all(200, 254) && !nearly_all(14, 14));
    }

    /// A computer can hold a whole network for itself. That is one device.
    #[test]
    fn one_that_answers_for_everybody() {
        let scope: BTreeSet<Ipv4Addr> = target::parse("10.88.0.0/24, 10.99.0.0/24").unwrap().into_iter().collect();
        let mut by_ip = BTreeMap::new();
        let mut hear = |ip: Ipv4Addr, port: u16| {
            let mut d = Device { ip: ip.to_string(), ..Default::default() };
            d.add(&Hint { ports: vec![(port, "SSH-2.0-Example".into())], ..Hint::new(ip, "ping") });
            by_ip.insert(ip, d);
        };
        for ip in scope.iter().filter(|ip| ip.octets()[1] == 88 || ip.octets()[3] < 200) {
            hear(*ip, 22);
        }
        let got = echoes(&by_ip, &scope);
        assert_eq!(got.keys().collect::<Vec<_>>(), ["10.88.0.0/24"], "200 of 254 are devices");
        assert!(got["10.88.0.0/24"].len() == 253 && !got["10.88.0.0/24"].contains(&"10.88.0.1".parse().unwrap()));
        // A full network of different devices stays as it is.
        for (i, ip) in scope.iter().enumerate() {
            by_ip.get_mut(ip).into_iter().for_each(|d| drop(d.ports.insert(8000 + i as u16, String::new())));
        }
        assert!(echoes(&by_ip, &scope).is_empty());
    }

    #[test]
    fn a_router_with_many_macs_is_one_row() {
        let (a, b) = ("24:5A:4C:00:00:01", "24:5A:4C:00:00:02");
        let known = list(&live(vec![Hint::new(ip("10.77.0.1"), "ubiquiti").fact(MAC, a)]), &[], true);
        let l = live(vec![Hint::new(ip("10.77.0.1"), "ubiquiti").fact(MAC, a), arp("10.77.0.1", b)]);
        let r = list(&l, &known, false);
        assert_eq!(r.iter().map(|d| (d.id, d.mac.as_str(), d.mark.as_str())).collect::<Vec<_>>(), [(known[0].id, b, "")]);
        // It was in the list twice already.
        let mut twice = r.clone();
        twice.push(Device { id: 7, ..known[0].clone() });
        assert_eq!(list(&l, &twice, false).len(), 1);
        twice[1].note = "Mine".into();
        assert_eq!(list(&l, &twice, false).len(), 2);
    }

    #[test]
    fn says_what_a_router_hides() {
        let nics = [Nic { ip: ip("10.77.0.1"), prefix: 24, ..Default::default() }];
        assert_eq!(far("10.77.0.0/24, 10.88.0.0/24 10.99.0.5-20", &nics), ["10.88.0.0/24", "10.99.0.5-20"]);
        assert!(away(&["10.88.0.0/24".into()]).starts_with("10.88.0.0/24 is behind the router."));
        assert_eq!(router_note("192.0.2.0/24", &[53]).unwrap(), "In 192.0.2.0/24 the router itself answers for every address: Name server (DNS) on port 53. So that is not listed for the devices there.");
        assert_eq!(router_note("192.0.2.0/24", &[]), None);
    }
}
