//! The stand-in behind a whole run of the program, for walking through the windows by hand. **For testing only**: it is
//! there only with the feature `testing` (`cargo build --features ovrc-stand-in` of the app), which no build that people get has, and
//! a program built that way has no way out to the real OvrC at all.
//!
//! `C4_OVRC_STAND_IN` names a folder of its own for the run:
//!
//! * `world.json`, written by whoever tests: what is different in the made-up world, see [`set`]. It is read again
//!   whenever it changes, also while the program runs.
//! * `asked.log`: every request that would have gone to OvrC, one line of JSON each.
//! * `story.jsonl`: what happened so far. The next run begins where the last one ended.
//! * `kept`: the made-up sign-in, kept as the program keeps a real one.

use super::*;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "C4_OVRC_STAND_IN";

pub struct Run {
    stand: Arc<Stand>,
    dir: PathBuf,
    /// `world.json` as it was read last.
    told: Mutex<String>,
    pretend: Mutex<Pretend>,
}

/// The engine of a program that was started with the stand-in, if it was.
pub(crate) fn engine() -> Option<Engine> {
    let dir = PathBuf::from(std::env::var_os(FOLDER)?);
    Some(engine_in(&dir))
}

/// The same, for the test of it.
pub(crate) fn engine_in(dir: &Path) -> Engine {
    std::fs::create_dir_all(dir).expect("a folder for the stand-in");
    let run = Arc::new(Run { stand: Arc::default(), dir: dir.into(), told: Mutex::default(), pretend: Mutex::default() });
    let new = !dir.join("story.jsonl").exists();
    run.replay();
    let vault = store::Files::in_dir(dir.join("kept"));
    let world = run.look();
    if new && world["signed_in"] == true {
        for (entry, what) in signed_in() {
            vault.set(entry, &what).expect("a folder for the stand-in");
        }
    }
    let mut e = Engine::new(Way::over(run.clone()), Store::over(Arc::new(vault)));
    e.run = Some(run);
    e
}

impl Run {
    fn write(&self, file: &str, v: &Value) {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join(file)) {
            let _ = writeln!(f, "{v}");
        }
    }

    /// `world.json`, when it changed.
    fn look(&self) -> Value {
        let text = std::fs::read_to_string(self.dir.join("world.json")).unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let mut told = self.told.lock().unwrap();
        // Half written: it is looked at again with the next request.
        if v.is_object() && *told != text {
            *told = text;
            self.write("story.jsonl", &json!({ "world": v }));
            self.apply(&v);
        }
        v
    }

    fn apply(&self, v: &Value) {
        for (k, x) in v.as_object().into_iter().flatten() {
            match k.as_str() {
                // The controller that is connected in the program: its common name, project and counts.
                "here" => {
                    self.pretend.lock().unwrap().here = x["common_name"].as_str().map(|c| Here {
                        common_name: c.into(),
                        project: x["project"].as_str().unwrap_or("").into(),
                        devices: x["devices"].as_u64().unwrap_or(0) as usize,
                        rooms: x["rooms"].as_u64().unwrap_or(0) as usize,
                        agents: x["agents"].as_u64().unwrap_or(0) as usize,
                        remote: x["remote"] == true,
                    })
                }
                "backup_minutes" => {
                    self.pretend.lock().unwrap().backups = Some(x.as_i64().map(|m| {
                        let made = (chrono::Local::now() - chrono::Duration::minutes(m)).format("%Y-%m-%dT%H:%M:%S").to_string();
                        json!({ "name": "example", "made": made, "origin": "this", "complete": true, "partial": false })
                    }).into_iter().collect());
                }
                "signed_in" => {}
                // A camera that answers, a recorder and a bridge.
                "cameras" => if x == true { self.stand.cameras() },
                // Amplifiers, a MoIP system, a TV, a Lynk speaker and a Lutron bridge.
                "entertainment" => if x == true { self.stand.entertainment() },
                // The controller has Control4 OS 4.
                "os_four" => if x == true { self.stand.os_four() },
                k => self.stand.change(|w| {
                    if !set(w, k, x) {
                        eprintln!("the stand-in for OvrC does not know \"{k}\" in world.json");
                    }
                }),
            }
        }
    }

    /// Everything that happened before, once more, without a word of it getting out.
    fn replay(&self) {
        let story = std::fs::read_to_string(self.dir.join("story.jsonl")).unwrap_or_default();
        let mut last = Value::Null;
        for v in story.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
            if v["world"].is_object() {
                self.apply(&v["world"]);
                last = v["world"].clone();
                continue;
            }
            let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
            let headers = v["headers"].as_array().into_iter().flatten().map(|h| (h[0].as_str().unwrap_or("").to_string(), h[1].as_str().unwrap_or("").to_string())).collect();
            self.stand.answer(&Request { method: text("method"), path: text("path"), host: String::new(), headers, body: None }, &v["body"]);
        }
        // The same file does not count as changed again.
        let text = std::fs::read_to_string(self.dir.join("world.json")).unwrap_or_default();
        if serde_json::from_str::<Value>(&text).is_ok_and(|v| v == last) {
            *self.told.lock().unwrap() = text;
        }
    }

    pub(crate) fn here(&self) -> Option<Here> {
        self.look();
        self.pretend.lock().unwrap().here.clone()
    }
    pub(crate) fn backups(&self) -> Option<Vec<Value>> {
        self.look();
        self.pretend.lock().unwrap().backups.clone()
    }
}

/// In such a run: say so when a window sends something that the op does not know. It would only be ignored.
pub(crate) fn takes(op: &str, args: &Value) {
    if std::env::var_os(FOLDER).is_none() {
        return;
    }
    let Some(o) = crate::OPS.iter().find(|o| o.name == op) else { return };
    for k in args.as_object().into_iter().flat_map(|m| m.keys()) {
        if !o.args.contains(&format!("{k}:")) && !o.args.contains(&format!("{k}?:")) {
            eprintln!("does not fit: {op} does not take {k}");
        }
    }
}

/// What `world.json` can say of the made-up world. The names are those of [`World`].
fn set(w: &mut World, k: &str, x: &Value) -> bool {
    let (yes, n) = (x == true, x.as_u64().unwrap_or(0) as usize);
    match k {
        "button" => w.button = yes,
        "already" => w.already = yes,
        "registers" => w.registers = yes,
        "plugged_in" => w.plugged_in = yes,
        "lands_alone" => w.lands_alone = yes,
        "can_enable" => w.can_enable = yes,
        // The search moves the gear by itself; the house comes under a new number.
        "old_way" => w.old_way = yes,
        "new_number" => w.new_number = yes,
        // What OvrC has of the dealer: {"dCode": "MADEUP1"} is the code by itself.
        "dealer" => w.dealer = x.clone(),
        "states" => w.states = x.as_object().into_iter().flatten().map(|(l, s)| (l.clone(), s.clone())).collect(),
        // Customers that belong to another dealer, by their numbers.
        "shared" => {
            for c in w.customers.as_array_mut().into_iter().flatten() {
                c["isSharedIn"] = json!(x.as_array().is_some_and(|a| a.contains(&c["customerId"])));
            }
        }
        "knows_device" => w.knows_device = yes,
        "codes" => w.codes = n,
        "starts" => w.starts = n,
        // null: a search that never ends.
        "search_takes" => {
            w.search_takes = x.as_u64().map_or(usize::MAX, |n| n as usize);
            if w.search.is_some() {
                w.search = Some(w.search_takes);
            }
        }
        "slow_ms" => w.slow = Duration::from_millis(n as u64),
        "scanning" => w.scanning = x.clone(),
        "hub_online" => w.hub_online = x.clone(),
        "company" => w.company = x.clone(),
        "mappings" => w.mappings = x.clone(),
        "director" => w.director["director"] = x.clone(),
        "registered" => {
            w.controller["registered"] = x.clone();
            w.account["hasRegisteredController"] = x.clone();
            w.account["commonName"] = if yes { json!(EA1_NAME) } else { Value::Null };
            // The free "Lake House" is the one it is registered to.
            for a in w.accounts["data"].as_array_mut().into_iter().flatten().filter(|a| a["csAccountId"] == 7001) {
                a["commonName"] = if yes { json!(EA1_NAME) } else { Value::Null };
            }
        }
        "invite" => w.hand_off["inviteStatus"] = x.clone(),
        "needs" => w.needs = x.as_object().into_iter().flatten().map(|(l, n)| (l.clone(), n.clone())).collect(),
        // "usual", "few", "nothing", or the answer itself.
        "found" => {
            w.found = match x.as_str() {
                Some("few") => json!({ "locations": [house(FEW, "Pool House", 3, json!(20))], "deviceTotal": 3 }),
                Some("nothing") => json!({ "locations": [], "deviceTotal": 0 }),
                Some(_) => world().found,
                None => x.clone(),
            }
        }
        // The sign-in ran out: only another one helps.
        "over" if yes => w.token = "NONE-IS-GOOD".into(),
        "over" => {}
        _ => return false,
    }
    true
}

impl Transport for Run {
    fn send<'a>(&'a self, host: &'a str, r: Request) -> Sent<'a> {
        Box::pin(async move {
            self.look();
            let mut body = r.body.as_ref().and_then(|b| serde_json::from_slice::<Value>(b).ok()).unwrap_or(Value::Null);
            // Whatever somebody typed there by mistake: only the made-up password is written down.
            if body.get("password").is_some_and(|p| p != PASSWORD) {
                body["password"] = json!("(another one)");
            }
            let story = json!({ "method": r.method, "path": r.path, "headers": r.headers, "body": body });
            let (method, path) = (r.method.clone(), r.path.clone());
            let got = self.stand.send(host, r).await;
            if host != crate::wire::APP {
                self.write("story.jsonl", &story);
            }
            self.write("asked.log", &json!({ "at": chrono::Local::now().format("%H:%M:%S").to_string(), "call": format!("{method} {host}/{}", path.trim_start_matches('/')), "body": body, "status": got.as_ref().map_or(0, |g| g.status) }));
            got
        })
    }
}
