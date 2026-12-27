//! System Health: one controller on one page with a plain verdict, and the Inspector report as a text to keep.
//!
//! Everything here is put together from lines that are read already (`sysline.rs`: `procpoll`, `net`, `status`, `log`).
//! The disk is not among them. The controller's own check looks at it (`scripts.rs`, job `health`), so the page leads there.
//! **The limits are ours.** Control4 does not publish any.
use crate::diag::status_rows;
use crate::scripts::Checked;
use crate::sysline::{self, Log, Spot};
use c4_ctx::c4_core::redact;
use c4_ctx::{json, AreaResult, Args, Ctx, Value};

/// Programs the house stands still without.
const HEART: &[&str] = &["director", "broker", "nginx", "ioserver", "mosquitto"];
/// Programs that are off on many a healthy controller.
const OFTEN_OFF: &[&str] = &["openvpn", "stunserver", "redis-server", "sshd", "zwaved", "zserver", "smbd", "nmbd"];

/// One line of the page. `state`: ok, look, bad, or unknown.
struct Part { key: &'static str, name: &'static str, state: &'static str, says: String, todo: String }
fn part(key: &'static str, name: &'static str, state: &'static str, says: impl Into<String>, todo: impl Into<String>) -> Part { Part { key, name, state, says: says.into(), todo: todo.into() } }
fn unknown(key: &'static str, name: &'static str, why: &str) -> Part { part(key, name, "unknown", "Not known", why) }
fn size(b: f64) -> String { if b >= 1e9 { format!("{:.1} GB", b / 1e9) } else { format!("{:.0} MB", b / 1e6) } }
fn list(n: &[String]) -> String { if n.len() > 6 { format!("{} and {} more", n[..5].join(", "), n.len() - 5) } else { n.join(", ") } }

/// Percent in use of all processes together, from where on a high load is work and not waiting.
const BUSY: f64 = 80.0;
fn processor(v: &Value) -> Part {
    let load: Vec<f64> = v["load"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
    let now = v["cpu_percent"].as_f64().unwrap_or(0.0);
    let [_, _, long] = load[..] else { return unknown("processor", "Processor", "The controller did not tell its load.") };
    let mut top: Vec<(f64, &str)> = v["processes"].as_array().into_iter().flatten().filter_map(|p| Some((p["cpu_percent"].as_f64()?, p["name"].as_str()?))).filter(|p| p.0 >= 5.0).collect();
    top.sort_by(|a, b| b.0.total_cmp(&a.0));
    let who = top.iter().take(3).map(|(c, n)| format!("{n} {c:.0}%")).collect::<Vec<_>>().join(", ");
    let says = format!("{now:.0}% in use now, load {long:.2} over 15 minutes{}", if who.is_empty() { String::new() } else { format!(". Most: {who}") });
    // How many cores it has is not told, so this is never more than a reason to look. The load alone says little: it also counts
    // what only waits (a controller with a load of 5 and 30% in use is well), so the processor has to be busy too.
    if long >= 4.0 && now >= BUSY { part("processor", "Processor", "look", says, "It has had more work than it can do for a quarter of an hour. Look which process takes it. If it does not end, restart that part.") } else { part("processor", "Processor", "ok", says, "") }
}
fn memory(v: &Value) -> Part {
    let (Some(used), Some(total)) = (v["memory_used"].as_f64(), v["memory_total"].as_f64().filter(|t| *t > 0.0)) else { return unknown("memory", "Memory", "The controller did not tell its memory.") };
    let Some((state, free)) = sysline::left(v) else { return unknown("memory", "Memory", "The controller did not tell its memory.") };
    let swap = v["swap_free"].as_f64().filter(|f| state == "bad" && *f < 1e8 && v["swap_total"].as_f64().is_some_and(|t| t > 0.0)).map_or("", |_| ", and its reserve on the disk is used up too");
    let says = format!("{} of {} in use, {:.0}% free{swap}", size(used), size(total), free * 100.0);
    match state {
        "bad" => part("memory", "Memory", "bad", says, "Almost none is left: programs can stop by themselves. Look which driver or process grows, and reboot when it suits the house."),
        "look" => part("memory", "Memory", "look", says, "Little is left. Look in Controller Performance which driver grows."),
        _ => part("memory", "Memory", "ok", says, ""),
    }
}
fn network(iface: &str, names: &str) -> Part {
    let (i, n) = (sysline::pairs(iface), sysline::pairs(names));
    let get = |m: &std::collections::HashMap<String, String>, k: &str| m.get(k).cloned().unwrap_or_default();
    let (address, port) = (get(&i, "address"), get(&i, "name"));
    if address.is_empty() && port.is_empty() { return unknown("network", "Network", "The controller did not tell its network settings.") }
    let how = match get(&i, "type").as_str() { "static" => ", a fixed address", "dhcp" => ", given by the router", _ => "" };
    let dns: Vec<String> = (1..=3).map(|x| get(&n, &format!("nameserver{x}"))).filter(|s| !s.is_empty()).collect();
    let says = format!("{address}{how}{}", if dns.is_empty() { ", no DNS server".into() } else { format!(", DNS {}", dns.join(" and ")) });
    // Only the first network port is asked for. It can be off where the controller is on Wi-Fi.
    if get(&i, "enabled") == "0" || get(&i, "up") == "0" { return part("network", "Network", "look", says, "The network port has no cable, or it is switched off. On Wi-Fi that is right.") }
    if address.is_empty() || address == "0.0.0.0" { return part("network", "Network", "bad", says, "The controller has no address. Check the router.") }
    if dns.is_empty() { return part("network", "Network", "bad", says, "Without a DNS server it finds nothing on the internet: no app away from home, no music services, no updates.") }
    part("network", "Network", "ok", says, "")
}
fn services(rows: &Value) -> Part {
    let all: Vec<&Value> = rows.as_array().into_iter().flatten().collect();
    if all.is_empty() { return unknown("services", "Services", "The controller did not list its services.") }
    let off: Vec<&str> = all.iter().filter(|r| r["state"] != "enabled").filter_map(|r| r["name"].as_str()).collect();
    let called = |n: &&str| crate::services::find(n).map_or(n.to_string(), |s| s.title.to_string());
    let (heart, rest): (Vec<&str>, Vec<&str>) = off.iter().partition(|n| HEART.contains(n));
    let odd: Vec<&str> = rest.iter().copied().filter(|n| !OFTEN_OFF.contains(n)).collect();
    let says = format!("{} of {} run", all.len() - off.len(), all.len());
    if !heart.is_empty() { return part("services", "Services", "bad", format!("{says}. Stopped: {}", list(&heart.iter().chain(&odd).map(called).collect::<Vec<_>>())), "The house does not work without it. Select it in Services and press Start.") }
    if !odd.is_empty() { return part("services", "Services", "look", format!("{says}. Stopped: {}", list(&odd.iter().map(called).collect::<Vec<_>>())), "Services says what each one is for. Start it if the house needs it.") }
    part("services", "Services", "ok", if rest.is_empty() { says } else { format!("{says}. The others are off on many controllers: {}", list(&rest.iter().map(called).collect::<Vec<_>>())) }, "")
}
fn logs(all: &[Log]) -> Part {
    let n = all.iter().filter(|l| l.kind == "program").count();
    if n == 0 { return unknown("logs", "Logs", "The controller did not list its logs.") }
    let loud = sysline::chatty(all);
    // One or two write at debug from the factory.
    if loud.len() * 4 > n { return part("logs", "Logs", "look", format!("{} of {n} write at debug", loud.len()), "That makes the controller work harder. When you are done looking: Maintenance > Back to Normal.") }
    part("logs", "Logs", "ok", if loud.is_empty() { format!("{n} logs, none at debug") } else { format!("{n} logs, {} at debug: {}", loud.len(), list(&loud)) }, "")
}
/// From the controller's own check, which takes some 20 seconds and is run by a person.
fn disk(last: Option<&Checked>) -> Part {
    let Some(Checked { at, disks: all, .. }) = last.filter(|c| !c.disks.is_empty()) else { return unknown("disk", "Disk", "The controller tells it in its own check: press Controller's Own Check.") };
    // The biggest places. The small ones (/tmp and its like) are memory; they count when they are full.
    let says = all.iter().filter(|d| d.0 == "/" || d.0 == "/mnt/internal" || matches!(d.3, "bad" | "look")).map(|d| format!("{} {}% used, {} free", if d.0 == "/" { "System" } else { d.0.as_str() }, d.2, d.1)).collect::<Vec<_>>().join("; ");
    let state = if all.iter().any(|d| d.3 == "bad") { "bad" } else if all.iter().any(|d| d.3 == "look") { "look" } else { "ok" };
    part("disk", "Disk", state, format!("{says} (its own check at {at})"), if state == "ok" { "" } else { "Little room is left. Old logs, backups and unused driver files take the most." })
}
/// What the controller itself marked. Not every red line is a fault, so this asks for a look and no more.
fn own(c: &Checked) -> Part {
    if c.red + c.yellow == 0 { return part("own", "Own check", "ok", format!("The controller found nothing wrong at {}", c.at), "") }
    part("own", "Own check", "look", format!("{} red and {} yellow lines at {}", c.red, c.yellow, c.at), "The controller marked them itself. Not every one has to be a fault: read them.")
}
/// All parts together: the worst one counts. What is not known never makes it good or bad, but it is said.
fn verdict(parts: &[Part]) -> (&'static str, String) {
    let of = |s: &str| parts.iter().filter(|p| p.state == s).map(|p| p.name).collect::<Vec<_>>();
    let (bad, look, unknown) = (of("bad"), of("look"), parts.iter().filter(|p| p.state == "unknown" && p.key != "disk").count());
    if !bad.is_empty() { return ("bad", format!("Something is wrong: {}", bad.iter().chain(&look).copied().collect::<Vec<_>>().join(", "))) }
    if !look.is_empty() { return ("look", format!("It works, but look at this: {}", look.join(", "))) }
    if unknown > 0 { return ("unknown", "No verdict: the controller did not answer everything".into()) }
    ("ok", "This controller is fine, as far as it can be seen from here".into())
}
fn judge(a: &[Result<String, String>], last: Option<&Checked>) -> Vec<Part> {
    let get = |i: usize| a.get(i).map_or(Err("Not asked."), |r| r.as_deref().map_err(String::as_str));
    let mut out = match get(0).map(sysline::load) {
        Ok(Some(v)) => vec![processor(&v), memory(&v)],
        Ok(None) => vec![unknown("processor", "Processor", "Its answer could not be read."), unknown("memory", "Memory", "Its answer could not be read.")],
        Err(e) => vec![unknown("processor", "Processor", e), unknown("memory", "Memory", e)],
    };
    out.push(match (get(1), get(2)) { (Ok(i), Ok(n)) => network(i, n), (Err(e), _) | (_, Err(e)) => unknown("network", "Network", e) });
    out.push(match get(3) { Ok(t) => services(&status_rows(t)), Err(e) => unknown("services", "Services", e) });
    out.push(match get(4) { Ok(t) => logs(&sysline::logs(t)), Err(e) => unknown("logs", "Logs", e) });
    out.push(disk(last));
    out.extend(last.map(own));
    out
}
const LINES: [&str; 5] = ["procpoll", sysline::NET[0], sysline::NET[1], "status", "log"];

/// `controller_health`
pub async fn health(ctx: &Ctx, a: &Args) -> AreaResult {
    let at = sysline::spot(ctx, a).await?;
    let parts = judge(&sysline::each(&at, &LINES).await?, crate::scripts::checked(&at).as_ref());
    let (state, says) = verdict(&parts);
    Ok(json!({
        "id": at.id, "name": at.name, "state": state, "says": says,
        "parts": parts.iter().map(|p| json!({ "key": p.key, "name": p.name, "state": p.state, "says": p.says, "todo": p.todo })).collect::<Vec<_>>(),
        "note": "The limits are set by this program. Control4 does not publish any.",
    }))
}

// ------------------------------------------------------------------ Inspector report

fn heading(t: &mut String, h: &str) { *t += &format!("\n{h}\n{}\n", "-".repeat(h.chars().count())) }
fn line(t: &mut String, k: &str, v: &str) { if !v.trim().is_empty() { *t += &format!("{k}: {}\n", v.trim()) } }
fn s(v: &Value) -> String { match v { Value::Null => String::new(), Value::String(s) => s.clone(), v => v.to_string() } }
/// The part of the report that the System Manager of a controller answers.
fn from_lines(t: &mut String, a: &[Result<String, String>], last: Option<&Checked>) {
    let mut parts = judge(a, last);
    // Who reads the file has no button to press.
    if let Some(p) = parts.iter_mut().find(|p| p.key == "disk" && p.state == "unknown") { p.todo = "The controller's own check, which looks at it, was not run before this report was made.".into() }
    heading(t, "Health");
    *t += &format!("{}.\n", verdict(&parts).1);
    for p in &parts { line(t, p.name, &if p.todo.is_empty() { p.says.clone() } else { format!("{}. {}", p.says, p.todo) }) }
    let missing = |t: &mut String, e: &str| *t += &format!("Not answered: {e}\n");
    heading(t, "Software of the controller");
    match a.get(5) { Some(Ok(v)) => *t += &format!("{}\n", v.trim()), Some(Err(e)) => missing(t, e), None => {} }
    heading(t, "Network of the controller");
    match (&a[1], &a[2]) { (Ok(i), Ok(n)) => for r in sysline::net(i, n)["rows"].as_array().into_iter().flatten() { line(t, &s(&r["name"]), &s(&r["value"])) }, (Err(e), _) | (_, Err(e)) => missing(t, e) }
    heading(t, "Services");
    match &a[3] {
        Ok(v) => for r in status_rows(v).as_array().into_iter().flatten() {
            let name = s(&r["name"]);
            line(t, &crate::services::find(&name).map_or(name.clone(), |x| format!("{} ({name})", x.title)), match s(&r["state"]).as_str() { "enabled" => "running", "disabled" => "stopped", o => o });
        },
        Err(e) => missing(t, e),
    }
    heading(t, "Processes, the biggest first");
    match a[0].as_deref().map(sysline::load) {
        Ok(Some(v)) => {
            let mut p: Vec<&Value> = v["processes"].as_array().into_iter().flatten().collect();
            let mem = |p: &Value| p["memory_bytes"].as_f64().unwrap_or(0.0);
            p.sort_by(|a, b| mem(b).total_cmp(&mem(a)));
            for p in p.iter().filter(|p| mem(p) > 0.0) { line(t, &s(&p["name"]), &format!("{:.0} KB{}", mem(p) / 1000.0, p["cpu_percent"].as_f64().map(|c| format!(", {c:.0}% of the processor")).unwrap_or_default())) }
        }
        Ok(None) => missing(t, "its answer could not be read"),
        Err(e) => missing(t, e),
    }
    heading(t, "Log levels");
    match &a[4] { Ok(v) => for l in sysline::logs(v).iter().filter(|l| l.kind == "program") { line(t, &l.name, &l.level) }, Err(e) => missing(t, e) }
}
/// The part that Director answers: only for the controller this session is on.
async fn from_director(ctx: &Ctx, t: &mut String) -> String {
    let mut name = String::new();
    match crate::diag::overview(ctx).await {
        Ok(v) => {
            let mut group = String::new();
            for f in v["fields"].as_array().into_iter().flatten() {
                let g = s(&f["group"]);
                if g != group { heading(t, &g); group = g }
                line(t, &s(&f["label"]), &f["error"].as_str().map_or_else(|| s(&f["display"]), |e| format!("not answered ({e})")));
            }
            name = v["fields"].as_array().into_iter().flatten().find(|f| f["key"] == "common_name").map(|f| s(&f["display"])).unwrap_or_default();
            heading(t, "Versions");
            for x in v["versions"].as_array().into_iter().flatten() { line(t, &s(&x["name"]), &s(&x["version"])) }
            heading(t, "In this project");
            for x in v["item_counts"].as_array().into_iter().flatten() { if let Some(w) = crate::diag::count_words(x["name"].as_str().unwrap_or("")) { line(t, w, &s(&x["count"])) } }
        }
        Err(e) => { heading(t, "Director"); *t += &format!("Not answered: {}\n", e.message) }
    }
    heading(t, "Update Manager");
    match crate::update::state(ctx, &Args::new(json!({}))).await {
        Ok(v) if v["answered"] == true => {
            line(t, "State", &s(&v["state_text"]));
            for d in v["devices"].as_array().into_iter().flatten() { line(t, &format!("{} ({})", s(&d["name"]), s(&d["room"])), &format!("{}, version {}{}", if d["online"] == false { "OFFLINE" } else { "online" }, s(&d["version"]), if s(&d["address"]).is_empty() { String::new() } else { format!(", {}", s(&d["address"])) })) }
        }
        Ok(v) => *t += &format!("{}\n", s(&v["note"])),
        Err(e) => *t += &format!("Not answered: {}\n", e.message),
    }
    name
}
/// The report as text, and what the controller is called.
pub async fn inspect(ctx: &Ctx, at: Option<&Spot>, why: &str) -> (String, String) {
    let mut t = String::new();
    let mut name = String::new();
    if at.is_none_or(|a| a.id.is_none()) { name = from_director(ctx, &mut t).await }
    if let Some(at) = at { if at.id.is_some() { name = at.name.clone() } }
    let answers = match at { Some(at) => sysline::each(at, &[LINES[0], LINES[1], LINES[2], LINES[3], LINES[4], "version"]).await.map_err(|e| e.message), None => Err(why.to_string()) };
    match answers { Ok(a) => from_lines(&mut t, &a, at.and_then(crate::scripts::checked).as_ref()), Err(e) => { heading(&mut t, "Processor, memory, services, logs"); t += &format!("{e}\n") } }
    if name.is_empty() { name = "Controller".into() }
    let head = format!("Inspector report: {name}\nMade {} by this program. Reading it changed nothing. It holds addresses and names of the house, no password and no key.\n", chrono::Local::now().format("%Y-%m-%d %H:%M"));
    (redact::text(&format!("{head}{t}")), name)
}
/// `controller_report`: the Inspector report; `save` writes it into the downloads folder.
pub async fn report(ctx: &Ctx, a: &Args) -> AreaResult {
    ctx.target().ok_or_else(|| c4_ctx::AreaError::not_connected("Connect to a system first."))?;
    // Through a remote connection Director still answers.
    let (at, why) = match sysline::spot(ctx, a).await { Ok(s) => (Some(s), String::new()), Err(e) if a.has("id") => return Err(e), Err(e) => (None, e.message) };
    let (text, name) = inspect(ctx, at.as_ref(), &why).await;
    let mut out = json!({ "title": format!("Inspector report: {name}"), "text": text, "lines": text.lines().count() });
    if a.bool_or("save", false)? { out["file"] = crate::report::save_new(&format!("{name} inspector report.txt"), &text)?["file"].clone() }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn poll(load: f64, free: u32) -> String { format!("<procpoll>\n<load>1 1 {load} 1/253 1</load>\n<memory>MemTotal: 1000000 kB\nMemAvailable: {free} kB</memory>\n<procs>PID COMMAND RSS\n7 director 2000\n8 zap 300</procs>\n<cpu>PID COMMAND %CPU\n7 director 40\n8 zap 1</cpu>\n</procpoll>") }
    fn answers(poll: String, status: &str, log: &str) -> Vec<Result<String, String>> {
        vec![Ok(poll), Ok("name=eth0\nenabled=1\ntype=dhcp\naddress=192.0.2.7\nup=1".into()), Ok("hostname=house\nnameserver1=192.0.2.1".into()), Ok(format!("NAME STATE\n{status}")), Ok(log.into())]
    }
    const RUNS: &str = "director enabled\nbroker enabled\nnginx enabled\nopenvpn disabled\n";
    const QUIET: &str = "Logger Type Level Status\nappled program debug set\ndirector program info set\nbroker program info set\nnginx program info set\nzap program info set\n";
    fn state<'a>(p: &'a [Part], key: &str) -> &'a Part { p.iter().find(|p| p.key == key).unwrap() }

    #[test]
    fn a_healthy_controller_is_called_fine_and_the_disk_is_said_to_be_unknown() {
        let p = judge(&answers(poll(0.8, 600_000), RUNS, QUIET), None);
        assert_eq!(verdict(&p).0, "ok", "{}", verdict(&p).1);
        assert_eq!(state(&p, "processor").says, "41% in use now, load 0.80 over 15 minutes. Most: director 40%");
        assert_eq!(state(&p, "memory").says, "410 MB of 1.0 GB in use, 60% free");
        assert_eq!(state(&p, "network").says, "192.0.2.7, given by the router, DNS 192.0.2.1");
        assert!(state(&p, "services").says.contains("3 of 4 run") && state(&p, "services").says.contains("Remote access (old)"));
        assert_eq!(state(&p, "disk").state, "unknown");
    }
    #[test]
    fn a_high_load_counts_only_with_a_busy_processor() {
        // 41% in use: whatever makes the load, it is not work.
        let p = judge(&answers(poll(5.6, 600_000), RUNS, QUIET), None);
        assert_eq!((state(&p, "processor").state, state(&p, "processor").says.contains("load 5.60")), ("ok", true));
        assert_eq!(verdict(&p).0, "ok", "{}", verdict(&p).1);
        let p = judge(&answers(poll(5.6, 600_000).replace("director 40", "director 140"), RUNS, QUIET), None);
        assert_eq!(state(&p, "processor").state, "look");
        let p = judge(&answers(poll(1.6, 600_000).replace("director 40", "director 140"), RUNS, QUIET), None);
        assert_eq!(state(&p, "processor").state, "ok", "busy for a moment");
    }
    #[test]
    fn what_is_wrong_is_named_and_the_worst_counts() {
        let p = judge(&answers(poll(6.0, 100_000).replace("director 40", "director 95"), RUNS, QUIET), None);
        assert_eq!(verdict(&p), ("look", "It works, but look at this: Processor, Memory".into()));
        let p = judge(&answers(poll(0.1, 20_000), &RUNS.replace("broker enabled", "broker disabled"), &QUIET.replace("info", "debug")), None);
        assert_eq!(verdict(&p), ("bad", "Something is wrong: Memory, Services, Logs".into()));
        assert!(state(&p, "services").says.contains("Stopped: App connection"));
        // A service the house does without only asks for a look.
        assert_eq!(state(&judge(&answers(poll(0.1, 600_000), "director enabled\nfreeswitch disabled", QUIET), None), "services").state, "look");
    }
    #[test]
    fn the_disk_as_the_controller_told_it() {
        let told = |used, tone, red| Checked { at: "09:45".into(), disks: vec![("/".into(), "3.47 GB".into(), used, tone), ("/tmp".into(), "30 MB".into(), 1, "ok")], red, yellow: 0 };
        let d = |used, tone| disk(Some(&told(used, tone, 0)));
        assert_eq!((d(37, "ok").state, d(37, "ok").says.as_str()), ("ok", "System 37% used, 3.47 GB free (its own check at 09:45)"));
        assert_eq!((d(97, "bad").state, disk(None).state), ("bad", "unknown"));
        // Seen by the checker: "fine" in green while the controller had just marked 24 lines red.
        let a = answers(poll(0.8, 600_000), RUNS, QUIET);
        assert_eq!(verdict(&judge(&a, Some(&told(37, "ok", 24)))), ("look", "It works, but look at this: Own check".into()));
        assert_eq!(verdict(&judge(&a, Some(&told(37, "ok", 0)))).0, "ok");
    }
    #[test]
    fn what_did_not_answer_gives_no_verdict() {
        let mut a = answers(poll(0.1, 600_000), RUNS, QUIET);
        a[3] = Err("no whole answer in time".into());
        let p = judge(&a, None);
        assert_eq!((state(&p, "services").state, verdict(&p).0), ("unknown", "unknown"));
        assert_eq!(verdict(&judge(&[], None)).0, "unknown");
    }
    #[test]
    fn the_report_has_every_part_and_says_what_is_missing() {
        let mut a = answers(poll(0.8, 600_000), RUNS, QUIET);
        a[4] = Err("no whole answer in time".into());
        a.push(Ok("core 3.4.2.1000".into()));
        let mut t = String::new();
        from_lines(&mut t, &a, None);
        assert!(t.contains("was not run before") && !t.contains("press Controller"));
        for want in ["Health\n------", "core 3.4.2.1000", "IP Address: 192.0.2.7", "Director (director): running", "Remote access (old) (openvpn): stopped", "director: 2048 KB, 40% of the processor", "Log levels\n----------\nNot answered: no whole answer in time"] { assert!(t.contains(want), "{want} is missing in\n{t}") }
    }
}
