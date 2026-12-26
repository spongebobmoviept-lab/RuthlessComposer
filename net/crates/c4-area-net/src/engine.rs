//! What the network tools remember while the program runs, and the jobs on disk.
use crate::device::{Device, now};
use crate::icmp::Pinger;
use crate::scan::{self, Live, Mode, Past, Status};
use crate::services;
use crate::vendor;
use c4_ctx::{AreaError, AreaResult, Ctx, Value, json};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

/// Saved scans kept for each job.
const KEEP: usize = 60;

/// What a person wrote about a device.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub name: String,
    pub note: String,
    pub kind: String,
}

/// One line of a list of addresses: from a file, a backup or the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub name: String,
    #[serde(alias = "ip")]
    pub address: String,
    pub mac: String,
    /// The project device and connection it belongs to, when it comes from the project.
    pub device_id: Option<i64>,
    pub binding_id: Option<i64>,
    /// The unique name of a device that announces itself. The project finds it by this name at
    /// whatever address it has.
    pub uuid: String,
    pub model: String,
    pub driver: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub name: String,
    pub created: i64,
    pub ranges: String,
    /// MAC address of the router: two houses can use the same addresses, but not the same router.
    pub site: String,
    /// The list as it stands on screen.
    pub devices: Vec<Device>,
    pub own: BTreeMap<String, Own>,
    pub list: Vec<Entry>,
    pub list_from: String,
    /// The Control4 project this job was compared with.
    pub project: String,
    /// Which device (MAC address) stood behind an address of the project when both agreed:
    /// "device:connection:address". So a device that moved is found again.
    pub known: BTreeMap<String, String>,
    pub scanned: i64,
    /// The ranges that a scan went through to its end.
    pub whole: Vec<String>,
    /// One of them also listened to announcements.
    pub heard: bool,
    /// The last scan was stopped.
    pub stopped: bool,
    /// Networks that a person added to the list, and those of the addresses in the project.
    pub nets: Vec<String>,
    pub project_nets: Vec<String>,
    /// Networks that the router turned out to have, and the ports on which it answers for everybody there.
    pub found_nets: Vec<String>,
    /// The addresses of the own router there.
    pub found_doors: Vec<String>,
    /// What could not be seen in the last scan, and why.
    pub notes: Vec<String>,
    pub router_ports: BTreeMap<String, Vec<u16>>,
    /// Before the running scan.
    #[serde(skip)]
    past: Past,
    #[serde(skip)]
    pub before: Vec<Device>,
    #[serde(skip)]
    ids: HashMap<String, i64>,
    #[serde(skip)]
    next: i64,
    /// Rows that were here in the last scan, while nobody knows yet whether this is still the same house.
    asleep: Vec<i64>,
    /// And those that did not answer in it.
    asleep_gone: Vec<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedScan {
    pub at: i64,
    pub ranges: String,
    pub mode: Mode,
    pub devices: Vec<Device>,
}

#[derive(Default)]
struct Sent {
    seq: u64,
    devices: HashMap<i64, Device>,
    status: Status,
}

pub struct Engine {
    pub ctx: Ctx,
    pub dir: PathBuf,
    pub live: Mutex<Live>,
    pub job: Mutex<Job>,
    sent: Mutex<Sent>,
    pinger: Mutex<Option<Arc<Pinger>>>,
    pub logins: crate::logins::Logins,
    pub sure: crate::logins::Sure,
    pub cameras: crate::camera::Cameras,
    pub watches: crate::watch::Watches,
    pub services: crate::tools::Services,
    pub terminals: crate::terminal::Terminals,
    pub ways: crate::files::Ways,
    pub wifi: crate::wifi::Wifi,
    pub speed: crate::speed::Speed,
    pub announcements: crate::announce::Announcements,
    pub ears: crate::ear::Ears,
    /// One search for more networks at a time.
    pub finding: tokio::sync::Mutex<()>,
    pub check: crate::ports::Check,
    pub way: crate::watch::Way,
    pub unifi: crate::unifi::Unifi,
}

/// The engine that belongs to this program (one per data folder, so tests do not share).
pub fn engine(ctx: &Ctx) -> AreaResult<Arc<Engine>> {
    static ALL: LazyLock<Mutex<HashMap<PathBuf, Arc<Engine>>>> = LazyLock::new(Default::default);
    let dir = ctx.data_dir("net")?;
    let mut all = ALL.lock().unwrap();
    if let Some(e) = all.get(&dir) {
        return Ok(e.clone());
    }
    std::fs::create_dir_all(dir.join("jobs"))?;
    let last = std::fs::read_to_string(dir.join("last-job")).unwrap_or_default();
    let mut job = read_json::<Job>(&job_file(&dir, last.trim())).unwrap_or_else(|| fresh("My network"));
    job.wake();
    let mut live = Live::default();
    live.status.notes = job.notes.clone();
    let e = Arc::new(Engine {
        ctx: ctx.clone(),
        dir: dir.clone(),
        live: Mutex::new(live),
        job: Mutex::new(job),
        sent: Mutex::default(),
        pinger: Mutex::default(),
        logins: Default::default(),
        sure: Default::default(),
        cameras: Default::default(),
        watches: Default::default(),
        services: Default::default(),
        terminals: Default::default(),
        ways: Default::default(),
        wifi: Default::default(),
        speed: Default::default(),
        announcements: Default::default(),
        ears: Default::default(),
        finding: Default::default(),
        check: Default::default(),
        way: Default::default(),
        unifi: Default::default(),
    });
    all.insert(dir, e.clone());
    Ok(e)
}

fn fresh(name: &str) -> Job {
    Job { name: name.into(), created: now(), ..Default::default() }
}
/// A file name that every system accepts, and that two names never share.
pub fn slug(name: &str) -> String {
    let s: String = name.trim().to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).take(60).collect();
    let sum = name.trim().to_lowercase().bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    format!("{}-{:04x}", s.trim_matches('-'), sum & 0xFFFF)
}
fn job_file(dir: &Path, name: &str) -> PathBuf {
    dir.join("jobs").join(format!("{}.json", slug(name)))
}
pub fn read_json<T: DeserializeOwned>(p: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}
/// Written next to the old file first, so a crash never leaves half a file. Only for this user.
pub fn write_json(p: &Path, v: &impl Serialize) -> std::io::Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let part = p.with_extension("part");
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        std::io::Write::write_all(&mut o.open(&part)?, &serde_json::to_vec(v)?)?;
    }
    std::fs::rename(part, p)
}

impl Job {
    /// After reading it from disk.
    fn wake(&mut self) {
        self.next = self.devices.iter().map(|d| d.id).max().unwrap_or(0);
        // The screens know a row by its number: two with one number would be one that never goes away.
        let mut seen = std::collections::BTreeSet::new();
        for d in &mut self.devices {
            if !seen.insert(d.id) {
                self.next += 1;
                d.id = self.next;
            }
        }
        let here = self.devices.iter().filter(|d| !matches!(d.mark.as_str(), "gone" | "unchecked")).map(|d| d.id);
        self.asleep.extend(here);
        self.asleep_gone.extend(self.devices.iter().filter(|d| d.mark == "gone").map(|d| d.id));
        // Saved by an older program, which did not write down whether the scan was a whole one.
        if self.whole.is_empty() && !self.stopped && self.scanned > 0 && !self.ranges.is_empty() {
            (self.whole, self.heard) = (vec![self.ranges.clone()], true);
        }
        for d in &mut self.devices {
            // A newer program may read more out of what was heard then.
            d.settle();
            d.mark = "unchecked".into();
            d.changes.clear();
            d.problems.clear();
        }
    }
    fn dress(&mut self, devices: &mut [Device]) {
        for d in devices {
            let key = if self.own.contains_key(&d.mac) { &d.mac } else { &d.ip };
            let Some(o) = self.own.get(key).filter(|_| !key.is_empty()).cloned() else { continue };
            // Written down before its MAC address was known: from now on it follows the device.
            if key != &d.mac && !d.mac.is_empty() {
                self.own.remove(&d.ip);
                self.own.insert(d.mac.clone(), o.clone());
            }
            (d.given, d.note) = (o.name, o.note);
            if !o.kind.is_empty() {
                (d.kind, d.kind_given) = (o.kind, true);
            }
            d.settle();
        }
    }
}

impl Engine {
    pub fn pinger(&self) -> std::io::Result<Arc<Pinger>> {
        let mut p = self.pinger.lock().unwrap();
        if let Some(p) = p.as_ref() {
            return Ok(p.clone());
        }
        let new = Arc::new(Pinger::open()?);
        *p = Some(new.clone());
        Ok(new)
    }

    pub fn scan_started(&self) {
        let ranges = self.live_status().ranges;
        let mut j = self.job.lock().unwrap();
        j.before = j.devices.clone();
        // The numbers of the rows stay the same from one scan to the next.
        j.ids = j.devices.iter().map(|d| (d.ip.clone(), d.id)).collect();
        j.ranges = ranges;
        let asked = j.whole.iter().filter_map(|r| crate::target::parse(r).ok()).flatten().collect();
        j.past = Past { asked, heard: j.heard, stopped: j.stopped };
    }
    pub fn scan_ended(&self, whole: bool) {
        self.refresh_rows();
        let status = self.live_status();
        let mut j = self.job.lock().unwrap();
        j.scanned = status.ended;
        j.asleep.clear();
        j.asleep_gone.clear();
        j.stopped = !whole;
        j.notes = status.notes.clone();
        if whole {
            j.heard |= status.mode != Mode::Ping;
            if !j.whole.contains(&status.ranges) {
                j.whole.push(status.ranges.clone());
            }
        }
        let here: Vec<Device> = j.devices.iter().filter(|d| !matches!(d.mark.as_str(), "gone" | "unchecked")).cloned().collect();
        if whole {
            let dir = self.dir.join("scans").join(slug(&j.name));
            let _ = write_json(&dir.join(format!("{}.json", status.started)), &SavedScan { at: status.started, ranges: status.ranges, mode: status.mode, devices: here });
            let mut old = scan_times(&dir);
            while old.len() > KEEP {
                let _ = std::fs::remove_file(dir.join(format!("{}.json", old.remove(0))));
            }
        }
        self.save(&j);
    }
    fn live_status(&self) -> Status {
        // Never call this while the job is locked: the order is always live first, then the job.
        self.live.lock().unwrap().status.clone()
    }
    pub fn save(&self, j: &Job) {
        if let Err(e) = write_json(&job_file(&self.dir, &j.name), j) {
            tracing::warn!(target: "c4::net", "the job could not be saved: {e}");
        }
        let _ = std::fs::write(self.dir.join("last-job"), &j.name);
    }

    /// Make the rows again from what was heard.
    fn refresh_rows(&self) {
        let l = self.live.lock().unwrap();
        let mut j = self.job.lock().unwrap();
        // Nothing was scanned since this job was opened: the rows stay as they were saved.
        if l.status.started == 0 {
            return;
        }
        let Job { before, ids, next, past, .. } = &mut *j;
        let mut r = scan::rows(&l, before, past, next, ids);
        j.dress(&mut r);
        j.devices = r;
    }
    /// Tell the screens which rows are different from what they were told last.
    pub fn publish_devices(&self) {
        self.refresh_rows();
        let status = self.live_status();
        let rows = self.job.lock().unwrap().devices.clone();
        let mut s = self.sent.lock().unwrap();
        // The time it was last heard moves all the time; it is not worth a message by itself.
        let same = |a: &Device, b: &Device| *a == Device { last_seen: a.last_seen, ..b.clone() };
        let changed: Vec<&Device> = rows.iter().filter(|d| s.devices.get(&d.id).is_none_or(|o| !same(d, o))).collect();
        let gone: Vec<i64> = s.devices.keys().filter(|id| !rows.iter().any(|d| d.id == **id)).copied().collect();
        if changed.is_empty() && gone.is_empty() && status == s.status {
            return;
        }
        s.seq += 1;
        self.ctx.emit("net", "devices", json!({ "seq": s.seq, "changed": changed, "removed": gone, "status": status }));
        s.devices = rows.iter().map(|d| (d.id, d.clone())).collect();
        s.status = status;
    }

    /// Opened again on the same day in the same house (the same router answers): then the last scan still counts.
    pub async fn same_house(&self) {
        let site = {
            let j = self.job.lock().unwrap();
            if j.asleep.is_empty() || j.site.is_empty() || crate::device::now() - j.scanned > 12 * 3_600_000 {
                return;
            }
            j.site.clone()
        };
        let routers: Vec<_> = crate::sys::nics().into_iter().filter_map(|n| n.gateway).collect();
        let around = crate::sys::neighbours().await;
        if routers.iter().any(|r| around.get(r).is_some_and(|n| n.mac == site)) {
            let mut j = self.job.lock().unwrap();
            let (ids, gone) = (std::mem::take(&mut j.asleep), std::mem::take(&mut j.asleep_gone));
            for d in j.devices.iter_mut().filter(|d| d.mark == "unchecked") {
                if ids.contains(&d.id) {
                    d.mark.clear();
                } else if gone.contains(&d.id) {
                    d.mark = "gone".into();
                }
            }
        }
    }

    /// The whole list, with the number of the last message about it.
    pub fn devices(&self) -> Value {
        let status = self.live_status();
        let j = self.job.lock().unwrap();
        let s = self.sent.lock().unwrap();
        json!({ "seq": s.seq, "job": j.name, "site": j.site, "ranges": j.ranges, "scanned": j.scanned, "status": status, "devices": j.devices, "list": j.list.len(), "list_from": j.list_from, "check": self.check.status() })
    }
    pub fn device(&self, id: Option<i64>, address: Option<&str>) -> AreaResult<Device> {
        let j = self.job.lock().unwrap();
        j.devices
            .iter()
            .find(|d| id == Some(d.id) || address.is_some_and(|a| d.ip == a || d.also.iter().any(|x| x == a) || !d.mac.is_empty() && vendor::tidy_mac(a).as_ref() == Some(&d.mac)))
            .cloned()
            .ok_or_else(|| AreaError::not_found("That device is not in the list."))
    }
    pub fn set_own(&self, id: i64, name: Option<&str>, note: Option<&str>, kind: Option<&str>) -> AreaResult<Device> {
        let d = {
            let mut guard = self.job.lock().unwrap();
            let j = &mut *guard;
            let at = j.devices.iter().position(|d| d.id == id).ok_or_else(|| AreaError::not_found("That device is not in the list any more."))?;
            let key = j.devices[at].key.clone();
            let o = j.own.entry(key).or_default();
            for (to, from) in [(&mut o.name, name), (&mut o.note, note), (&mut o.kind, kind)] {
                if let Some(v) = from {
                    *to = v.trim().chars().take(400).collect();
                }
            }
            let o = o.clone();
            for d in j.devices.iter_mut().chain(j.before.iter_mut()).filter(|d| d.id == id) {
                (d.given, d.note, d.kind_given) = (o.name.clone(), o.note.clone(), !o.kind.is_empty());
                d.kind = o.kind.clone();
                d.settle();
            }
            self.save(j);
            j.devices[at].clone()
        };
        self.publish_devices();
        Ok(d)
    }
    /// Something was found out about one device outside of a scan. `closed`: these ports did not answer.
    pub fn learn(&self, ip: Ipv4Addr, hints: &[crate::device::Hint], closed: &std::collections::BTreeSet<u16>) {
        {
            let mut l = self.live.lock().unwrap();
            let mut guard = self.job.lock().unwrap();
            let j = &mut *guard;
            let at = ip.to_string();
            let all = l.by_ip.get_mut(&ip).into_iter().chain(j.devices.iter_mut().chain(j.before.iter_mut()).filter(|d| d.ip == at && d.mark != "gone"));
            for d in all {
                hints.iter().for_each(|h| d.add(h));
                d.ports.retain(|p, _| !closed.contains(p));
                d.pages.retain(|p, _| !closed.contains(p));
                d.settle();
            }
        }
        self.publish_devices();
    }
    /// Write the list down as it is now.
    pub fn keep(&self) {
        self.save(&self.job.lock().unwrap());
    }
    /// Take a device off the list (it comes back when it is found again).
    pub fn forget(&self, id: i64) -> AreaResult<()> {
        let mut l = self.live.lock().unwrap();
        let mut j = self.job.lock().unwrap();
        let d = j.devices.iter().find(|d| d.id == id).cloned().ok_or_else(|| AreaError::not_found("That device is not in the list any more."))?;
        l.by_ip.retain(|ip, _| ip.to_string() != d.ip);
        j.devices.retain(|d| d.id != id);
        j.before.retain(|d| d.id != id);
        self.save(&j);
        drop((l, j));
        self.publish_devices();
        Ok(())
    }

    // ---------------------------------------------------------------- jobs

    pub fn jobs(&self) -> Value {
        let now_name = self.job.lock().unwrap().name.clone();
        let mut all: Vec<Value> = std::fs::read_dir(self.dir.join("jobs"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.path().extension().is_some_and(|e| e == "json"))
            .filter_map(|f| read_json::<Job>(&f.path()))
            .map(|j| json!({ "name": j.name, "devices": j.devices.len(), "scanned": j.scanned, "ranges": j.ranges, "open": j.name == now_name }))
            .collect();
        if !all.iter().any(|j| j["open"] == true) {
            all.push(json!({ "name": now_name, "devices": 0, "scanned": 0, "ranges": "", "open": true }));
        }
        all.sort_by_key(|j| std::cmp::Reverse(j["scanned"].as_i64()));
        json!({ "open": now_name, "jobs": all })
    }
    /// Open a job by its name, or start it when there is none of that name.
    pub fn job_open(&self, name: &str) -> AreaResult<Value> {
        let name = name.trim();
        if name.is_empty() || name.len() > 100 {
            return Err(AreaError::bad_request("Give the job a name."));
        }
        // Another house has other devices at the same addresses.
        crate::ports::stop(self);
        {
            let mut l = self.live.lock().unwrap();
            if l.status.running {
                return Err(AreaError::conflict("Stop the scan before you open another job."));
            }
            let mut j = self.job.lock().unwrap();
            if j.scanned > 0 || !j.devices.is_empty() {
                self.save(&j);
            }
            let run = l.run;
            *l = Live { run, ..Default::default() };
            *j = read_json::<Job>(&job_file(&self.dir, name)).unwrap_or_else(|| fresh(name));
            j.wake();
            // What was said about its last scan still counts.
            l.status.notes = j.notes.clone();
            self.save(&j);
        }
        self.cameras.0.lock().unwrap().clear();
        self.publish_devices();
        Ok(self.devices())
    }
    pub fn job_delete(&self, name: &str) -> AreaResult<()> {
        if self.job.lock().unwrap().name == name {
            return Err(AreaError::conflict("Open another job first, then delete this one."));
        }
        std::fs::remove_file(job_file(&self.dir, name)).map_err(|_| AreaError::not_found(format!("There is no job \"{name}\".")))?;
        let _ = std::fs::remove_dir_all(self.dir.join("scans").join(slug(name)));
        Ok(())
    }
    /// Is this the same house as last time? Returns the MAC address of the router here.
    pub fn check_site(&self, router: Option<String>, same_ok: bool) -> AreaResult<()> {
        let Some(router) = router else { return Ok(()) };
        let mut j = self.job.lock().unwrap();
        if j.site.is_empty() || same_ok {
            j.site = router;
            return Ok(());
        }
        if j.site == router {
            return Ok(());
        }
        let other = std::fs::read_dir(self.dir.join("jobs")).into_iter().flatten().flatten().filter_map(|f| read_json::<Job>(&f.path())).find(|o| o.site == router && o.name != j.name);
        let text = match &other {
            Some(o) => format!("This is not the network of \"{}\". The router here belongs to \"{}\".", j.name, o.name),
            None => format!("This is not the network of \"{}\": there is another router here. Start a new job for it?", j.name),
        };
        Err(AreaError::new(409, "other_site", text).with_detail(json!({ "job": other.map(|o| o.name), "confirm": "same_site" })))
    }

    // ---------------------------------------------------------------- saved scans

    pub fn scans(&self) -> Value {
        let dir = self.scan_dir();
        let all: Vec<Value> = scan_times(&dir)
            .into_iter()
            .rev()
            .filter_map(|t| read_json::<SavedScan>(&dir.join(format!("{t}.json"))))
            .map(|s| json!({ "at": s.at, "ranges": s.ranges, "mode": s.mode, "devices": s.devices.len() }))
            .collect();
        json!({ "scans": all })
    }
    fn scan_dir(&self) -> PathBuf {
        self.dir.join("scans").join(slug(&self.job.lock().unwrap().name))
    }
    pub fn scan(&self, at: i64) -> AreaResult<SavedScan> {
        let mut s: SavedScan = read_json(&self.scan_dir().join(format!("{at}.json"))).ok_or_else(|| AreaError::not_found("That scan is not saved any more."))?;
        // Saved by an older program: it had no words for the services yet.
        s.devices.iter_mut().filter(|d| d.answers.is_empty()).for_each(Device::settle);
        Ok(s)
    }
    /// What is different between an older and a newer scan.
    pub fn compare(&self, older: i64, newer: i64) -> AreaResult<Value> {
        Ok(compare(&self.scan(older)?, &self.scan(newer)?))
    }

    // ---------------------------------------------------------------- a list of addresses

    pub fn set_list(&self, list: Vec<Entry>, from: &str) {
        let mut j = self.job.lock().unwrap();
        (j.list, j.list_from) = (list, from.into());
        self.save(&j);
    }
    /// Every line of the list against what was found.
    pub fn check_list(&self, list: Option<Vec<Entry>>) -> Value {
        let asked = self.asked();
        let j = self.job.lock().unwrap();
        let from = if list.is_some() { "list" } else { &j.list_from };
        check(list.as_ref().unwrap_or(&j.list), &j.devices, &asked, from)
    }
    /// What the last scan asked, when it was not stopped. Empty after a new start: that was
    /// another day, and maybe another place.
    fn asked(&self) -> Asked {
        let l = self.live.lock().unwrap();
        if l.status.running || l.status.stopped || l.status.ended == 0 { Asked::new() } else { l.scope.clone() }
    }
    /// The addresses of the open project against what was found. `anyway`: also when this job was
    /// compared with another project before.
    pub fn check_project(&self, project: &str, list: Vec<Entry>, anyway: bool) -> AreaResult<Value> {
        let asked = self.asked();
        let mut j = self.job.lock().unwrap();
        if !j.project.is_empty() && !project.is_empty() && j.project != project && !anyway {
            // Two houses can use the same addresses: the answer would look right and be wrong.
            return Err(AreaError::conflict(format!("The device list is of the job \"{}\", which belongs to the project \"{}\". The open project is \"{project}\".", j.name, j.project)).with_detail(json!({ "confirm": "anyway", "job": j.name, "project": j.project })));
        }
        let mut nets: Vec<String> = list.iter().filter_map(|e| e.address.parse().ok()).filter(|ip| crate::nets::worth(*ip)).map(scan::net_of).collect();
        nets.sort();
        nets.dedup();
        let other_nets = std::mem::replace(&mut j.project_nets, nets.clone()) != nets;
        let (mut v, learned) = check_project(&list, &j.devices, &asked, &j.known);
        let same = v["count"]["same"].as_u64().unwrap_or(0) > 0;
        let name = same && !project.is_empty() && j.project != project;
        if !learned.is_empty() || name || other_nets {
            if name {
                j.project = project.into();
            }
            j.known.extend(learned);
            self.save(&j);
        }
        v["project"] = json!(project);
        v["job"] = json!(j.name);
        v["scanned"] = json!(j.scanned);
        Ok(v)
    }
    /// A device was replaced: what answers at the address of the project now is the right one.
    pub fn accept(&self, device_id: i64, binding_id: i64, address: &str) {
        let mut j = self.job.lock().unwrap();
        if j.known.remove(&known_key(device_id, binding_id, address)).is_some() {
            self.save(&j);
        }
    }
}

fn scan_times(dir: &Path) -> Vec<i64> {
    let mut v: Vec<i64> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|f| f.path().file_stem()?.to_str()?.parse().ok()).collect();
    v.sort_unstable();
    v
}

fn same_device(a: &Device, b: &Device) -> bool {
    if a.mac.is_empty() || b.mac.is_empty() { a.ip == b.ip } else { a.mac == b.mac }
}
fn compare(old: &SavedScan, new: &SavedScan) -> Value {
    let short = |d: &Device| json!({ "ip": d.ip, "mac": d.mac, "name": d.name, "maker": d.maker, "model": d.model, "kind": d.kind });
    // A scan of other addresses says nothing about these.
    let covers = |s: &SavedScan, d: &Device| crate::target::parse(&s.ranges).is_ok_and(|r| d.ip.parse::<Ipv4Addr>().is_ok_and(|ip| r.binary_search(&ip).is_ok()));
    let added: Vec<_> = new.devices.iter().filter(|d| !old.devices.iter().any(|o| same_device(o, d))).collect();
    let (gone, unknown): (Vec<_>, Vec<_>) = old.devices.iter().filter(|d| !new.devices.iter().any(|n| same_device(n, d))).partition(|d| new.mode.finds(d) && covers(new, d));
    let changed: Vec<Value> = new
        .devices
        .iter()
        .filter_map(|n| {
            let o = old.devices.iter().find(|o| same_device(o, n))?;
            let mut c = n.differs(o);
            c.extend(ports_differ(o, n, &|p| old.mode.asks(p) && new.mode.asks(p) && covers(old, o) && covers(new, n)));
            (!c.is_empty()).then(|| json!({ "device": short(n), "changes": c }))
        })
        .collect();
    let list = |v: Vec<&Device>| v.into_iter().map(short).collect::<Vec<_>>();
    json!({ "older": old.at, "newer": new.at, "added": list(added), "gone": list(gone), "not_asked": list(unknown), "changed": changed })
}

/// What opened and what closed, of the ports that were asked both times: "Telnet (23) answers now".
fn ports_differ(old: &Device, new: &Device, asked: &dyn Fn(u16) -> bool) -> Vec<String> {
    let only = |a: &Device, b: &Device| {
        let gone: Vec<_> = a.answers.iter().filter(|s| s.port.is_some_and(|p| asked(p) && !b.ports.contains_key(&p))).cloned().collect();
        services::long(&gone)
    };
    [("Answers now", only(new, old)), ("Does not answer any more", only(old, new))].into_iter().filter(|(_, l)| !l.is_empty()).map(|(what, l)| format!("{what}: {l}")).collect()
}

/// Names, addresses and MAC addresses out of any text: a table from Excel, a CSV file, notes.
pub fn read_list(text: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![];
    for line in text.lines() {
        let cells: Vec<&str> = line.split(['\t', ',', ';', '|']).map(|c| c.trim().trim_matches('"').trim()).collect();
        let mut e = Entry::default();
        let mut words = vec![];
        for c in cells {
            // "Kitchen TV 192.168.1.20" in one cell: take the address out, keep the words.
            for w in c.split_whitespace() {
                let bare = w.trim_matches(['(', ')', '[', ']', ':', '=']);
                if let Ok(ip) = bare.parse::<Ipv4Addr>() {
                    if e.address.is_empty() && !u32::from(ip).leading_ones().ge(&8) {
                        e.address = ip.to_string();
                    }
                } else if let Some(m) = vendor::tidy_mac(bare).filter(|_| bare.len() >= 11) {
                    e.mac = m;
                } else {
                    words.push(w);
                }
            }
            if !words.is_empty() && e.name.is_empty() {
                e.name = std::mem::take(&mut words).join(" ").trim_matches(['-', ' ', ':']).to_string();
            }
            words.clear();
        }
        if !e.address.is_empty() && !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

fn is_here(d: &Device) -> bool {
    !matches!(d.mark.as_str(), "gone" | "unchecked")
}
/// An address can have two rows: who had it and left, and who has it now. The one that answers counts.
fn who_is_at<'a>(devices: &'a [Device], address: &str) -> Option<&'a Device> {
    let all = || devices.iter().filter(|d| !address.is_empty() && (d.ip == address || d.also.iter().any(|a| a == address)));
    all().find(|d| is_here(d)).or_else(|| all().next())
}
/// Asked in the last scan, and the scan went through to its end. Then no answer is a fact.
type Asked = std::collections::BTreeSet<Ipv4Addr>;
fn was_asked(asked: &Asked, address: &str) -> bool {
    address.parse().is_ok_and(|ip| asked.contains(&ip))
}
fn check(list: &[Entry], devices: &[Device], asked: &Asked, from: &str) -> Value {
    let here = |d: &&Device| is_here(d);
    let mut used = std::collections::BTreeSet::new();
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    let lines: Vec<Value> = list
        .iter()
        .map(|e| {
            let mac = vendor::tidy_mac(&e.mac).unwrap_or_default();
            let at = who_is_at(devices, &e.address);
            let by_mac = devices.iter().find(|d| !mac.is_empty() && d.mac == mac);
            let same_name = |d: &&Device| !e.name.is_empty() && (d.name.eq_ignore_ascii_case(&e.name));
            let by_name = devices.iter().filter(here).find(same_name);
            // The MAC address decides. Without one only a clear answer counts.
            let (result, d, why) = match (by_mac, at) {
                (Some(m), _) if here(&m) && (m.ip == e.address || m.also.contains(&e.address)) => ("same", Some(m), String::new()),
                (Some(m), _) if here(&m) => ("moved", Some(m), format!("It is at {} now", m.ip)),
                (None, Some(a)) if here(&a) && (mac.is_empty() || a.mac.is_empty()) => ("same", Some(a), String::new()),
                (_, Some(a)) if here(&a) => ("other", Some(a), format!("Another device answers there: {}", a.label())),
                (None, None) if by_name.is_some() => ("moved", by_name, format!("A device with this name is at {}", by_name.unwrap().ip)),
                (Some(x), _) | (_, Some(x)) if x.mark == "gone" => ("missing", Some(x), "It did not answer".into()),
                (Some(x), _) | (_, Some(x)) => ("unknown", Some(x), "It was not asked in the last scan".into()),
                _ if was_asked(asked, &e.address) => ("missing", None, "It did not answer".into()),
                _ => ("unknown", None, "Nothing is known about this address yet".into()),
            };
            if let Some(d) = d {
                used.insert(d.id);
            }
            *count.entry(result).or_default() += 1;
            json!({ "name": e.name, "address": e.address, "mac": mac, "device_id": e.device_id, "binding_id": e.binding_id, "result": result, "why": why, "now": d.map(|d| d.ip.clone()), "row": d.map(|d| d.id) })
        })
        .collect();
    let extra: Vec<i64> = devices.iter().filter(here).filter(|d| !used.contains(&d.id)).map(|d| d.id).collect();
    json!({ "from": from, "lines": lines, "count": count, "extra": extra })
}

fn known_key(device: i64, binding: i64, address: &str) -> String {
    format!("{device}:{binding}:{address}")
}
/// Twelve hex digits in a row that are the MAC address of a known maker: most Control4 devices
/// have it in their unique name.
fn mac_in(name: &str) -> Option<String> {
    name.split(|c: char| !c.is_ascii_hexdigit()).filter(|p| p.len() == 12).filter_map(vendor::tidy_mac).find(|m| vendor::maker(m).is_some())
}
/// Letters and digits only, so that "TV-65" and "tv 65" are the same model.
fn bare(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
/// How well a found device fits an entry of the project: driver, model or name.
fn fits(e: &Entry, d: &Device) -> u32 {
    let (em, dm) = (bare(&e.model), bare(&d.model));
    let model = if em.len() < 3 || dm.len() < 3 { 0 } else if em == dm { 4 } else if em.contains(&dm) || dm.contains(&em) { 3 } else { 0 };
    let driver = if !e.driver.is_empty() && e.driver.eq_ignore_ascii_case(&d.driver) { 4 } else { 0 };
    // "Primary Bedroom › Bedroom TV": people often give the device itself the same name.
    let own = bare(e.name.rsplit('›').next().unwrap_or(""));
    let name = if own.len() > 2 && own == bare(&d.name) { 3 } else { 0 };
    model + driver + name
}

/// The project against the list, and what was learned: which MAC address stands behind an
/// address of the project.
fn check_project(list: &[Entry], devices: &[Device], asked: &Asked, known: &BTreeMap<String, String>) -> (Value, Vec<(String, String)>) {
    let here = is_here;
    let mut used = std::collections::BTreeSet::new();
    let mut learned = vec![];
    let mut lines = vec![];
    for e in list {
        let follows = !e.uuid.is_empty();
        let key = known_key(e.device_id.unwrap_or(0), e.binding_id.unwrap_or(0), &e.address);
        let mac = vendor::tidy_mac(&e.mac).or_else(|| mac_in(&e.uuid)).or_else(|| known.get(&key).cloned()).unwrap_or_default();
        let at = who_is_at(devices, &e.address);
        // Its MAC address, or the name it announces: "c4:control4_ea3-ea3-000fff100010".
        let it = devices.iter().find(|d| !mac.is_empty() && d.mac == mac).or_else(|| devices.iter().find(|d| follows && d.facts.get(crate::device::NAME).and_then(|m| m.get("sddp")).is_some_and(|h| !h.is_empty() && e.uuid.to_lowercase().ends_with(&h.to_lowercase()))));
        let (result, d, why): (&str, Option<&Device>, String) = match (it, at) {
            (Some(d), _) if here(d) && (e.address.is_empty() || d.ip == e.address || d.also.contains(&e.address)) => ("same", Some(d), String::new()),
            (Some(d), _) if here(d) && follows => ("same", Some(d), format!("It is at {} now. The project finds it by its name.", d.ip)),
            (Some(d), _) if here(d) => ("moved", Some(d), format!("It is at {} now", d.ip)),
            (None, Some(a)) if here(a) && !mac.is_empty() && !a.mac.is_empty() => ("other", Some(a), format!("Another device answers there: {}", a.label())),
            (Some(_), Some(a)) if here(a) => ("other", Some(a), format!("Another device answers there: {}", a.label())),
            (None, Some(a)) if here(a) => ("same", Some(a), String::new()),
            (Some(x), _) | (_, Some(x)) if x.mark == "gone" => ("missing", Some(x), "It did not answer the last scan".into()),
            (Some(x), _) | (_, Some(x)) => ("unknown", Some(x), "It was not asked in the last scan".into()),
            _ if e.address.is_empty() && !follows => ("none", None, "The project has no address for it yet".into()),
            _ if e.address.is_empty() => ("unknown", None, "The project knows its name, but not where it is".into()),
            _ if was_asked(asked, &e.address) => ("missing", None, "It did not answer the last scan".into()),
            _ => ("unknown", None, "It was not asked in the last scan".into()),
        };
        if let Some(d) = d.filter(|_| result != "other") {
            used.insert(d.id);
            if result == "same" && mac.is_empty() && !d.mac.is_empty() {
                learned.push((key, d.mac.clone()));
            }
        }
        lines.push((e, result, d, why, follows));
    }
    // What the project does not have yet: it may be one of the lines that found nothing.
    let free: Vec<&Device> = devices.iter().filter(|d| here(d) && !used.contains(&d.id)).collect();
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    let lines: Vec<Value> = lines
        .into_iter()
        .map(|(e, result, d, why, follows)| {
            *count.entry(result).or_default() += 1;
            let mut maybe: Vec<(u32, i64)> = if matches!(result, "same" | "moved") { vec![] } else { free.iter().map(|d| (fits(e, d), d.id)).filter(|m| m.0 >= 3).collect() };
            maybe.sort_by_key(|m| std::cmp::Reverse(m.0));
            json!({ "name": e.name, "address": e.address, "device_id": e.device_id, "binding_id": e.binding_id, "follows": follows, "result": result, "why": why,
                "now": d.filter(|_| result != "other").map(|d| d.ip.clone()), "row": d.map(|d| d.id), "maybe": maybe.iter().take(5).map(|m| m.1).collect::<Vec<_>>() })
        })
        .collect();
    (json!({ "lines": lines, "count": count, "extra": free.iter().map(|d| d.id).collect::<Vec<_>>() }), learned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(id: i64, ip: &str, mac: &str, name: &str, mark: &str) -> Device {
        Device { id, ip: ip.into(), mac: mac.into(), name: name.into(), mark: mark.into(), ..Default::default() }
    }

    #[test]
    fn reads_any_list() {
        let l = read_list("Name,IP,MAC\n\"Kitchen TV\",10.77.0.20,000fff010203\nRack switch 10.77.0.2\n10.77.0.5\tNVR\t255.255.255.0\nno address here\n");
        assert_eq!(l.len(), 3);
        assert_eq!((l[0].name.as_str(), l[0].mac.as_str()), ("Kitchen TV", "00:0F:FF:01:02:03"));
        assert_eq!((l[1].name.as_str(), l[1].address.as_str()), ("Rack switch", "10.77.0.2"));
        assert_eq!((l[2].name.as_str(), l[2].address.as_str()), ("NVR", "10.77.0.5"));
    }

    #[test]
    fn checks_a_list() {
        let d = [dev(1, "10.77.0.30", "00:0F:FF:01:02:03", "", ""), dev(2, "10.77.0.2", "", "Rack switch", ""), dev(3, "10.77.0.5", "", "", "gone"), dev(4, "10.77.0.6", "", "", "unchecked"), dev(5, "10.77.0.77", "", "", "")];
        let l = read_list("Kitchen TV,10.77.0.20,000fff010203\nRack switch,10.77.0.2\nNVR,10.77.0.5\nGate,10.77.0.6\nPump,10.77.0.7");
        let r = check(&l, &d, &Asked::new(), "file");
        let got: Vec<&str> = r["lines"].as_array().unwrap().iter().map(|l| l["result"].as_str().unwrap()).collect();
        assert_eq!(got, ["moved", "same", "missing", "unknown", "unknown"], "never asked is unknown, not missing");
        assert_eq!(r["lines"][0]["now"], "10.77.0.30");
        assert_eq!(r["extra"], json!([5]));
        // Asked, and nobody was there: that is known.
        let asked = Asked::from(["10.77.0.7".parse().unwrap()]);
        let r = check(&l, &d, &asked, "file");
        assert_eq!(r["lines"][4]["result"], "missing");
        // The one on the list left, and another one has its address now.
        let d = [dev(1, "10.77.0.20", "00:0F:FF:01:02:03", "Kitchen TV", "gone"), dev(2, "10.77.0.20", "28:FF:3C:00:00:02", "Player", "")];
        assert_eq!(check(&l, &d, &asked, "file")["lines"][0]["result"], "other");
    }

    fn entry(id: i64, address: &str) -> Entry {
        Entry { name: format!("Room › Device {id}"), address: address.into(), device_id: Some(id), binding_id: Some(6001), ..Default::default() }
    }

    #[test]
    fn a_project_device_is_found_again() {
        let list = [entry(20, "10.77.0.32")];
        let tv = dev(1, "10.77.0.32", "10:59:32:10:00:32", "Family Room Roku", "");
        // The first time both agree: that is written down.
        let (v, learned) = check_project(&list, std::slice::from_ref(&tv), &Asked::new(), &BTreeMap::new());
        assert_eq!((v["lines"][0]["result"].as_str(), learned.len()), (Some("same"), 1));
        let known: BTreeMap<String, String> = learned.into_iter().collect();
        // It got another address, and something else took the old one.
        let moved = Device { ip: "10.77.0.77".into(), ..tv.clone() };
        let other = dev(2, "10.77.0.32", "30:CD:A7:10:00:41", "Office LaserJet", "");
        let (v, learned) = check_project(&list, &[moved.clone(), other.clone()], &Asked::new(), &known);
        assert_eq!((v["lines"][0]["result"].as_str(), v["lines"][0]["now"].as_str()), (Some("moved"), Some("10.77.0.77")));
        assert!(learned.is_empty(), "a wrong device is not written down");
        assert_eq!(v["extra"], json!([2]), "the printer is not the TV of the project");
        // Only the other one answers.
        let gone = Device { mark: "gone".into(), ..tv.clone() };
        let (v, _) = check_project(&list, &[gone, other], &Asked::new(), &known);
        assert_eq!(v["lines"][0]["result"], "other");
        // Nothing known is said as unknown, and no address as no address.
        let (v, _) = check_project(&[entry(21, "10.77.0.200"), entry(22, "")], &[tv], &Asked::new(), &known);
        assert_eq!((v["lines"][0]["result"].as_str(), v["lines"][1]["result"].as_str()), (Some("unknown"), Some("none")));
    }

    #[test]
    fn finds_devices_by_their_announced_name() {
        let mut d = dev(1, "10.77.0.10", "", "", "");
        d.facts.entry("name".into()).or_default().insert("sddp".into(), "ea3-000FFF100010".into());
        let mut e = entry(10, "10.77.0.99");
        e.uuid = "c4:control4_ea3-ea3-000FFF100010".into();
        let (v, _) = check_project(&[e.clone()], &[d], &Asked::new(), &BTreeMap::new());
        assert_eq!((v["lines"][0]["result"].as_str(), v["lines"][0]["follows"].as_bool()), (Some("same"), Some(true)), "{v:#}");
        // The MAC address in the name is enough, too.
        let (v, _) = check_project(&[e], &[dev(2, "10.77.0.12", "00:0F:FF:10:00:10", "", "")], &Asked::new(), &BTreeMap::new());
        assert_eq!(v["lines"][0]["row"], 2);
    }

    #[test]
    fn proposes_what_fits() {
        let mut found = dev(1, "10.77.0.58", "FC:F1:52:10:00:34", "Bedroom TV", "");
        found.model = "TV 43".into();
        let mut e = entry(22, "");
        (e.name, e.model) = ("Primary Bedroom › Bedroom TV".into(), "Example TV-43".into());
        let printer = dev(2, "10.77.0.41", "30:CD:A7:10:00:41", "Office LaserJet", "");
        let (v, _) = check_project(&[e], &[printer, found], &Asked::new(), &BTreeMap::new());
        assert_eq!(v["lines"][0]["maybe"], json!([1]));
    }

    #[test]
    fn compares_scans() {
        let s = |ranges: &str, devices: Vec<Device>| SavedScan { ranges: ranges.into(), devices, ..Default::default() };
        let old = s("10.77.0.0/24", vec![dev(1, "10.77.0.10", "00:0F:FF:00:00:01", "", ""), dev(2, "10.77.0.11", "", "", ""), dev(3, "10.77.0.200", "", "", "")]);
        let new = s("10.77.0.1-100", vec![dev(1, "10.77.0.12", "00:0F:FF:00:00:01", "", ""), dev(4, "10.77.0.13", "", "", "")]);
        let c = compare(&old, &new);
        assert_eq!((c["added"][0]["ip"].as_str(), c["gone"][0]["ip"].as_str(), c["not_asked"][0]["ip"].as_str()), (Some("10.77.0.13"), Some("10.77.0.11"), Some("10.77.0.200")));
        assert_eq!(c["changed"][0]["changes"][0], "Address was 10.77.0.10");
    }

    #[test]
    fn compares_only_ports_that_both_asked() {
        let d = |ports: &[u16]| { let mut d = Device { ip: "10.77.0.10".into(), ports: ports.iter().map(|p| (*p, String::new())).collect(), ..Default::default() }; d.settle(); d };
        let s = |mode: Mode, ports: &[u16]| SavedScan { ranges: "10.77.0.0/24".into(), mode, devices: vec![d(ports)], ..Default::default() };
        let changes = |a: &SavedScan, b: &SavedScan| compare(a, b)["changed"][0]["changes"].clone();
        let old = s(Mode::Normal, &[80, 40000]);
        assert_eq!(changes(&old, &s(Mode::Normal, &[23, 40001])), json!(["Answers now: Telnet (23)", "Does not answer any more: Web page (80)"]));
        // 3000 is only asked by a deep scan, and a ping asks no port at all.
        assert_eq!(changes(&old, &s(Mode::Deep, &[80, 3000])), Value::Null);
        assert_eq!(changes(&old, &s(Mode::Ping, &[])), Value::Null);
    }

    #[test]
    fn a_job_that_was_saved_asleep_still_wakes() {
        let mut j = fresh("House");
        j.devices = vec![dev(1, "10.77.0.10", "", "A", ""), dev(2, "10.77.0.11", "", "B", "gone")];
        j.wake();
        // Saved before anybody looked, and opened again.
        let mut j: Job = serde_json::from_value(json!(j)).unwrap();
        j.wake();
        assert_eq!((j.asleep.as_slice(), j.devices[0].mark.as_str()), (&[1][..], "unchecked"));
        assert_eq!(j.asleep_gone, [2]);
        j.devices.push(j.devices[0].clone());
        j.wake();
        assert_eq!(j.devices.iter().map(|d| d.id).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn job_files_do_not_collide() {
        assert_ne!(slug("Lake House"), slug("Lake-House"));
        assert_eq!(slug("Lake House"), slug(" lake house "));
        assert!(!slug("../../etc").contains(['/', '.']));
    }
}
