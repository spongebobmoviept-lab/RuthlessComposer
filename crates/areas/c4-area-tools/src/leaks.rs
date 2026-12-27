//! Which driver uses too much memory, and which one never gives it back (row 107).
//!
//! The controller itself writes the memory of every driver into `log/driver_memory.log` each hour, for weeks, also across
//! restarts. So a leak can be judged at once. Found on a real EA-1 on 2026-12-25: 0.5 MB grew to 91 MB in 14 days, and the
//! house went slow; of its 89 drivers 70 grew less than 5 KB a day and the largest healthy one used 8 MB.

use crate::setup::snapshot_bytes;
use c4_ctx::{AreaResult, Args, Ctx, Value};
use chrono::{DateTime, FixedOffset};
use serde_json::json;
use std::collections::BTreeMap;
use std::io::Read;

const MB: f64 = 1_048_576.0;
/// Above this a driver is far from normal, whatever it does.
const BIG: f64 = 20.0 * MB;
/// Growth in a day that fills an EA-1 within months, and the one that only deserves a look.
const FAST: f64 = MB;
const SLOW: f64 = 100.0 * 1024.0;
/// Shorter than this says nothing: a driver fills its tables when it starts.
const DAYS: f64 = 3.0;

fn mb(b: f64) -> String { if b >= 10.0 * MB { format!("{:.0} MB", b / MB) } else { format!("{:.1} MB", b / MB) } }

/// The mark for what a driver uses right now: nothing for a normal one.
pub fn mark(usage: f64) -> Option<(&'static str, String)> {
    (usage >= BIG).then(|| ("bad", format!("{} is far too much: a normal driver uses under 2 MB. It probably never gives memory back.", mb(usage))))
}

/// One driver in one run of the Director.
#[derive(Debug, PartialEq)]
pub struct Grown { pub id: i64, pub name: String, pub from: f64, pub to: f64, pub days: f64, pub until: DateTime<FixedOffset>, pub steady: bool }
impl Grown {
    fn per_day(&self) -> f64 { (self.to - self.from) / self.days }
    /// `bad`, `look` or nothing. Up and down again is healthy, so only growth that held through every part of the time counts.
    pub fn level(&self) -> Option<&'static str> {
        let doubled = self.to >= self.from * 2.0;
        if self.steady && doubled && self.per_day() >= FAST { Some("bad") } else if self.steady && doubled && self.per_day() >= SLOW { Some("look") } else { None }
    }
    fn says(&self) -> String {
        let line = format!("{} grew from {} to {} in {:.0} days and never gave it back", self.name, mb(self.from), mb(self.to), self.days);
        match self.level() { Some("bad") => format!("{line}. This driver is leaking: sooner or later it makes the whole house slow."), Some(_) => format!("{line}. Slow, but worth a look."), None => String::new() }
    }
}

/// `2026-12-25 19:30:48.454 -0500 name [3558] DEBUG: |memory|224256|Living-->Plex|498`: when, run, bytes, name, id.
fn line(l: &str) -> Option<(DateTime<FixedOffset>, u32, f64, &str, i64)> {
    let (head, rest) = l.split_once("|memory|")?;
    let (bytes, rest) = rest.split_once('|')?;
    let (name, id) = rest.trim_end().rsplit_once('|')?;
    let at = DateTime::parse_from_str(head.get(..29)?, "%Y-%m-%d %H:%M:%S%.3f %z").ok()?;
    let run = head.rsplit_once('[')?.1.split_once(']')?.0.parse().ok()?;
    Some((at, run, bytes.parse().ok()?, name.split_once("-->").map_or(name, |n| n.1), id.parse().ok()?))
}

/// Judge every driver over the newest run of the Director that is long enough. Biggest growth first.
pub fn judge(log: &str) -> Vec<Grown> {
    type Points<'a> = Vec<(DateTime<FixedOffset>, f64, &'a str)>;
    let mut all: BTreeMap<i64, BTreeMap<(DateTime<FixedOffset>, u32), Points>> = BTreeMap::new();
    let mut begun: BTreeMap<u32, DateTime<FixedOffset>> = BTreeMap::new();
    let (mut last, mut key) = (None, None);
    for (at, run, bytes, name, id) in log.lines().filter_map(line) {
        // A process number can come again after a restart: a run is its number and when it began.
        if last != Some(run) { begun.insert(run, at); last = Some(run); key = Some((at, run)); }
        all.entry(id).or_default().entry(key.unwrap_or((at, run))).or_default().push((at, bytes, name));
    }
    let mut out: Vec<Grown> = all.into_iter().filter_map(|(id, runs)| {
        let p = runs.into_values().rev().find(|p| days(p[0].0, p[p.len() - 1].0) >= DAYS)?;
        let (first, end) = (p[0].0, p[p.len() - 1].0);
        // The lowest value of each quarter: what is left after the driver has tidied up.
        let part = |n: i32| p.iter().filter(|x| ((days(first, x.0) / days(first, end) * 4.0) as i32).min(3) == n).map(|x| x.1).fold(f64::INFINITY, f64::min);
        let low: Vec<f64> = (0..4).map(part).filter(|v| v.is_finite()).collect();
        let steady = low.len() == 4 && low.windows(2).all(|w| w[1] > w[0]);
        Some(Grown { id, name: p[p.len() - 1].2.to_string(), from: p[0].1.min(low[0]), to: p[p.len() - 1].1, days: days(first, end), until: end, steady })
    }).collect();
    out.sort_by(|a, b| b.per_day().total_cmp(&a.per_day()));
    out
}
fn days(a: DateTime<FixedOffset>, b: DateTime<FixedOffset>) -> f64 { (b - a).num_seconds() as f64 / 86_400.0 }

/// The log out of a snapshot, oldest first: `driver_memory.log.3.gz` .. `.1.gz`, then the open one.
fn history(zip: &[u8]) -> AreaResult<String> {
    let bad = |_| c4_ctx::AreaError::bad_request("What the controller sent is not a whole zip. Try it again.");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(bad)?;
    let mut names: Vec<(u32, String)> = z.file_names().filter_map(|n| {
        let n = n.ok()?;
        let tail = n.rsplit('/').next()?.strip_prefix("driver_memory.log")?;
        Some((if tail.is_empty() { 0 } else { tail.trim_start_matches('.').split('.').next()?.parse().ok()? }, n.to_string()))
    }).collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.0));
    let mut out = String::new();
    for (_, n) in names {
        let mut raw = Vec::new();
        z.by_name(&n).map_err(bad)?.read_to_end(&mut raw)?;
        if n.ends_with(".gz") { let mut t = Vec::new(); flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut t)?; raw = t }
        out.push_str(&String::from_utf8_lossy(&raw));
        if !out.ends_with('\n') { out.push('\n') }
    }
    Ok(out)
}

/// The controller writes one line an hour, and takes half a minute to hand them out (it packs all of its logs for that). A
/// page that is read again after every change must not ask for them each time.
const KEPT: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// `driver_memory`: every driver's growth over weeks, the bad ones first and in plain words. Kept for half an hour;
/// `fresh`: read now.
pub async fn driver_memory(ctx: &Ctx, a: &Args) -> AreaResult {
    let key = format!("tools:driver_memory:{}", a.opt_i64("id")?.unwrap_or(0));
    if a.bool_or("fresh", false)? { ctx.invalidate(&key) }
    Ok((*ctx.cached(&key, KEPT, || read_memory(ctx, a)).await?).clone())
}
async fn read_memory(ctx: &Ctx, a: &Args) -> AreaResult {
    let zip = snapshot_bytes(ctx, a).await?;
    let all = tokio::task::spawn_blocking(move || history(&zip).map(|t| judge(&t))).await.map_err(|e| c4_ctx::AreaError::bad_request(e.to_string()))??;
    let count = |l| all.iter().filter(|g| g.level() == Some(l)).count();
    Ok(json!({
        "bad": count("bad"), "look": count("look"), "judged": all.len(),
        "says": match (all.is_empty(), count("bad")) {
            (true, _) => "The controller has not run long enough to judge: it takes three days.".to_string(),
            (_, 0) => "No driver is leaking memory.".into(),
            (_, 1) => "One driver is leaking memory.".into(),
            (_, n) => format!("{n} drivers are leaking memory."),
        },
        "drivers": all.iter().map(|g| json!({ "id": g.id, "name": g.name, "from": g.from, "to": g.to, "days": (g.days * 10.0).round() / 10.0,
            "per_day": g.per_day().round(), "until": g.until.to_rfc3339(), "level": g.level(), "says": g.says() })).collect::<Vec<Value>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    /// Hourly lines of one driver: `f(hour)` is what it uses, in KB.
    fn hours(day: u32, n: u32, run: u32, id: i64, name: &str, f: impl Fn(u32) -> f64) -> String {
        (0..n).map(|h| { let t = chrono::NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(0, 30, 0).unwrap() + chrono::Duration::hours(h.into());
            format!("{}.454 -0500 ea1 [{run}] DEBUG: |memory|{:.0}|Living-->{name}|{id}\n", t.format("%Y-%m-%d %H:%M:%S"), f(h) * 1024.0) }).collect()
    }
    fn find(all: &[Grown], id: i64) -> &Grown { all.iter().find(|g| g.id == id).unwrap() }

    #[test]
    fn a_driver_that_only_grows_is_named_and_one_that_goes_up_and_down_is_not() {
        // As in his house: Kasa 5.8 MB a day; one that goes to 7 MB with a picture and back; one that never moves.
        let log = hours(1, 336, 10, 396, "Kasa Plug (Local)", |h| 540.0 + 242.0 * h as f64) + &hours(1, 336, 10, 348, "Doorbell", |h| if h % 9 == 0 { 7000.0 } else { 900.0 })
            + &hours(1, 336, 10, 498, "Plex", |_| 219.0) + &hours(1, 336, 10, 207, "Hue Bridge", |h| 349.0 + 4.6 * h as f64);
        let all = judge(&log);
        assert_eq!((all[0].id, all[0].level(), all[0].name.as_str()), (396, Some("bad"), "Kasa Plug (Local)"));
        assert!(all[0].says().contains("0.5 MB to 80 MB in 14 days") && all[0].says().contains("leaking"), "{}", all[0].says());
        assert_eq!((find(&all, 348).level(), find(&all, 498).level(), find(&all, 207).level()), (None, None, Some("look")));
    }
    #[test]
    fn after_a_restart_the_run_before_still_tells_who_it_was() {
        let log = hours(1, 200, 10, 396, "Kasa", |h| 540.0 + 242.0 * h as f64) + &hours(9, 5, 11, 396, "Kasa", |_| 540.0);
        let all = judge(&log);
        assert_eq!((all[0].level(), all[0].until.format("%d").to_string()), (Some("bad"), "09".to_string()));
        assert!(judge(&hours(9, 5, 11, 396, "Kasa", |h| 540.0 + 2000.0 * h as f64)).is_empty(), "five hours say nothing");
    }
    #[test]
    fn a_process_number_that_comes_again_is_another_run() {
        let log = hours(1, 100, 10, 1, "A", |_| 5000.0) + &hours(6, 100, 11, 1, "A", |_| 500.0) + &hours(11, 100, 10, 1, "A", |_| 500.0);
        assert_eq!((judge(&log)[0].from, judge(&log)[0].level()), (500.0 * 1024.0, None));
    }
    #[test]
    fn the_old_logs_come_first_and_other_files_are_left() {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let mut put = |n: &str, b: &[u8]| { z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap(); z.write_all(b).unwrap() };
        let gz = |t: &str| { let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()); e.write_all(t.as_bytes()).unwrap(); e.finish().unwrap() };
        put("log/driver_memory.log", b"now\n"); put("log/driver_memory.log.1.gz", &gz("before\n")); put("log/driver_memory.log.2.gz", &gz("oldest")); put("log/driver_debug.log", b"no\n");
        assert_eq!(history(&z.finish().unwrap().into_inner()).unwrap(), "oldest\nbefore\nnow\n");
        assert!(history(b"half").is_err());
    }
    #[test]
    fn only_far_too_much_is_marked() {
        assert!(mark(8.0 * MB).is_none());
        let (level, says) = mark(91.0 * MB).unwrap();
        assert_eq!((level, says.starts_with("91 MB is far too much")), ("bad", true));
    }
    /// The real log of the house, when it is on this computer.
    #[test]
    #[ignore = "needs the snapshot of 2026-12-25"]
    fn his_house() {
        let all = judge(&history(&std::fs::read("/mnt/macvm/composer-build/leak/snapshot.zip").unwrap()).unwrap());
        for g in all.iter().filter(|g| g.level().is_some()) { println!("{:?} {}", g.level(), g.says()) }
        assert_eq!(all.iter().filter(|g| g.level() == Some("bad")).map(|g| g.id).collect::<Vec<_>>(), [396, 418, 336]);
    }
}
