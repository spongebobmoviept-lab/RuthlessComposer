//! Clock and address of a controller, and its snapshot: Composer's System Manager, pages Time and Network, and Take Snapshot.
use crate::back::{Back, Moves};
use crate::oops::{self, Tell};
use crate::toolbox::Who;
use crate::{Page, text, title};
use area::{Call, Cx, Jobs, Msg, Value, json};
use egui::Ui;
use kit::{Ask, Icon, controls, controls::Tone, states, theme};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, PartialEq, Debug)]
enum Todo { Clock, Source, Address(Value), Reboot, Snapshot }
/// What stands in the boxes. Filled from the controller, and again after something was changed.
#[derive(Clone, PartialEq, Default)]
struct Form { date: String, time: String, source: String, server: String, automatic: bool, address: String, netmask: String, gateway: String, dns: String, domain: String }
#[derive(Default)]
pub struct Setup {
    pub who: Who,
    form: Option<Form>,
    /// What the boxes were filled from.
    was: Form,
    ask: Option<Ask<Todo>>,
    jobs: Jobs<Todo>,
    /// The address the connected controller has after its reboot.
    moves: Option<Moves>,
}
/// The time where the controller stands, by its zone. `None`: the zone is not one this program knows.
fn there(zone: &str) -> Option<chrono::NaiveDateTime> { Some(chrono::Utc::now().with_timezone(&zone.trim().parse::<chrono_tz::Tz>().ok()?).naive_local()) }
/// Zones that do not agree, in one sentence. Empty: they do, or only one is known.
fn zones(all: &[(&str, String)]) -> String {
    let known: Vec<&(&str, String)> = all.iter().filter(|z| !z.1.trim().is_empty()).collect();
    let same = |a: &str, b: &str| a.trim().replace(' ', "_").eq_ignore_ascii_case(&b.trim().replace(' ', "_"));
    if known.len() < 2 || known.iter().all(|z| same(&z.1, &known[0].1)) { return String::new() }
    format!("The time zones do not agree: {}. Schedules run by the controller's.", known.iter().map(|(who, z)| format!("{who} {}", z.trim().replace('_', " "))).collect::<Vec<_>>().join(", "))
}
/// What the last scan found at an address, if it is not the controller itself.
fn taken(found: Option<&Value>, address: &str, own_mac: &str) -> Option<String> {
    let hex = |t: &str| t.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_lowercase();
    let d = found?["devices"].as_array()?.iter().find(|d| d["ip"] == address.trim() || d["also"].as_array().is_some_and(|a| a.iter().any(|x| x == address.trim())))?;
    if !own_mac.is_empty() && hex(&text(&d["mac"])) == hex(own_mac) { return None }
    let name = [&d["given"], &d["name"], &d["model"], &d["maker"], &d["mac"]].into_iter().map(text).find(|t| !t.trim().is_empty() && t != address.trim());
    Some(name.unwrap_or_else(|| "a device without a name".into()))
}
fn list(t: &str) -> Vec<String> { t.split([',', ' ', ';']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect() }
impl Form {
    fn from(v: &Value) -> Form {
        let s = &v["stored"];
        let dns: Vec<String> = s["dns"].as_array().into_iter().flatten().map(text).collect();
        Form { date: String::new(), time: String::new(), source: text(&v["source"]), server: text(&v["server"]), automatic: s["automatic"] == true, address: text(&s["address"]), netmask: text(&s["netmask"]), gateway: text(&s["gateway"]), dns: dns.join(", "), domain: text(&s["domain"]) }
    }
    /// Only what is different from what is stored: the rest stays.
    fn address(&self, was: &Form) -> Value {
        let mut a = json!({});
        if self.automatic != was.automatic { a["automatic"] = json!(self.automatic) }
        if !self.automatic { for (k, new, old) in [("address", &self.address, &was.address), ("netmask", &self.netmask, &was.netmask), ("gateway", &self.gateway, &was.gateway)] { if new.trim() != old || was.automatic { a[k] = json!(new.trim()) } } }
        if list(&self.dns) != list(&was.dns) || !self.automatic && was.automatic { a["dns"] = json!(list(&self.dns)) }
        if self.domain.trim() != was.domain { a["domain"] = json!(self.domain.trim()) }
        a
    }
}
/// How far the clock is off, in words.
fn off_by(s: i64) -> String {
    let n = s.abs();
    let t = match n { 0..=119 => format!("{n} seconds"), 120..=7199 => format!("{} minutes", n / 60), 7200..=172_799 => format!("{} hours", n / 3600), _ => format!("{} days", n / 86_400) };
    if n <= 5 { "The same as this computer.".into() } else { format!("{t} {} this computer.", if s > 0 { "ahead of" } else { "behind" }) }
}

impl Setup {
    fn again(&mut self, cx: &mut Cx) { self.form = None; cx.ops.refresh("tools/controller_setup"); cx.ops.refresh("tools/controller_network") }
    pub fn dialogs(&mut self, ctx: &egui::Context, cx: &mut Cx, back: &mut Back) {
        for (t, r) in self.jobs.done() {
            let v = match r { Ok(v) => v, Err(e) => { oops::error(cx, &e); if matches!(t, Todo::Address(_)) { cx.ops.refresh("tools/controller_setup") } continue } };
            match t {
                Todo::Clock => { self.again(cx); cx.ok(text(&v["note"])) }
                Todo::Source => {
                    self.again(cx);
                    cx.ok(match text(&v["source"]).as_str() { "internet" => "The controller gets the time from the internet now.".to_string(), "own" => "The controller goes by its own clock now.".into(), _ => format!("The controller asks {} for the time now.", text(&v["server"])) });
                    let call = |k: &str| v[k].get(0).map(|c| Call::new("tools", "controller_time_source", c["args"].clone()));
                    if let (Some(back), Some(again)) = (call("undo"), call("redo")) { cx.did("change where the time comes from", back, again) }
                }
                Todo::Address(_) => {
                    self.again(cx);
                    let note = text(&v["note"]);
                    let (to, from) = (text(&v["address"]), cx.ops.status()["host"].as_str().unwrap_or("").to_string());
                    self.moves = (self.who.one() == Who::Here && !to.is_empty() && !from.is_empty() && to != from).then_some(Moves { to, from });
                    if v["needs_reboot"] == true { self.ask = Some(Ask::danger("Reboot the controller now?", format!("{note} Everything the controller does stops for some minutes."), "Reboot", Todo::Reboot)) } else { cx.ok(note) }
                }
                Todo::Reboot => {
                    cx.ok(text(&v["note"]));
                    match &self.who { Who::Other(id, name) => back.follow(name, true, Some(*id), None), _ => back.follow("The controller", true, None, self.moves.take()) }
                }
                Todo::Snapshot => cx.ok(format!("Snapshot saved as {}", text(&v["file"]))),
            }
        }
        let Some((t, _)) = Ask::show(&mut self.ask, ctx) else { return };
        let who = self.who.clone();
        let (op, args) = match &t { Todo::Address(a) => { let mut a = a.clone(); a["confirm"] = json!(true); ("controller_address", a) } _ => ("controller_reboot", json!({ "confirm": true })) };
        self.jobs.start(t, cx.run("tools", op, who.with(args)));
    }

    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx) -> Option<Page> {
        title(ui, Page::Setup, |ui| if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { self.again(cx) });
        ui.horizontal(|ui| { ui.add_space(theme::sizes().pad); if self.who.choose(ui, cx, false) { self.form = None } });
        let answer = cx.read("tools", "controller_setup", self.who.with(json!({})));
        if answer.value.is_none() && let Some(e) = &answer.error {
            return states::offer(ui, Icon::Controller, "The clock and the address of this controller cannot be read", &oops::plain(e).0, &[(Icon::Controller, "System Info")]).map(|_| Page::Controller);
        }
        let v: Arc<Value> = answer.tell(ui, cx.ops, "tools/controller_setup", "Asking the controller for its clock and its address...")?;
        if self.form.is_none() { self.was = Form::from(&v); self.form = Some(self.was.clone()) }
        let mut f = self.form.take()?;
        kit::scroll(ui, "setup", |ui| controls::padded(ui, |ui| {
            self.clock(ui, cx, &v, &mut f);
            self.source(ui, cx, &mut f);
            self.address(ui, cx, &v, &mut f);
            self.snapshot(ui, cx);
        }));
        // Something was done meanwhile that fills them anew.
        if self.form.is_none() { self.form = Some(f) }
        None
    }
    fn busy(&self) -> bool { self.jobs.running(|t| *t != Todo::Snapshot) }
    fn clock(&mut self, ui: &mut Ui, cx: &mut Cx, v: &Value, f: &mut Form) {
        let c = &v["clock"];
        let (same, zone) = (c["same_zone"] == true, text(&c["zone"]));
        controls::heading(ui, "Clock");
        let ahead = c["ahead_seconds"].as_i64();
        controls::row(ui, "Controller", |ui| {
            // It goes on while the page is open.
            let now = ahead.map(|s| kit::when::secs(chrono::Utc::now().timestamp() + s)).map(|t| format!("{}, {}", t.date(), t.exact())).unwrap_or_else(|| format!("{}, {}", kit::when::written(&text(&c["date"])), text(&c["time"])));
            controls::value(ui, &if zone.is_empty() { now } else { format!("{now} ({zone})") });
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        });
        match ahead {
            Some(s) if s.abs() > 60 => states::note(ui, Icon::Warning, &format!("{} Schedules run at the time of the controller.", off_by(s))),
            Some(s) => { controls::row(ui, "Difference", |ui| controls::value(ui, &off_by(s))); }
            None if !same => states::note(ui, Icon::Info, &format!("This computer is in another time zone ({}). {}", text(&c["computer_zone"]), if there(&zone).is_some() { "The Right Time There sets the clock for where the controller stands." } else { "Write the date and the time that is right where the controller stands." })),
            None => {}
        }
        // What the project and OvrC believe. Only for the connected one: the others follow it.
        if self.who.one() == Who::Here {
            let project = cx.read("system", "project", json!({})).value.map(|p| text(&p["data"]["timezone"])).unwrap_or_default();
            let ovrc = if cx.ops.has("ovrc") { cx.read("ovrc", "house", json!({})).value.map(|h| text(&h["place"]["timezone"])).unwrap_or_default() } else { String::new() };
            let differ = zones(&[("the controller has", zone.clone()), ("the project", project), ("OvrC", ovrc.clone())]);
            if !differ.is_empty() {
                states::note(ui, Icon::Warning, &differ);
                ui.horizontal(|ui| {
                    if controls::button(ui, Icon::Edit, "Open the Project's Time Zone").on_hover_text("Project Properties. A new time zone restarts the controller, and it asks first.").clicked() { cx.publish(Msg::Show("system")); cx.publish(Msg::Other { to: "system", what: "tab", data: json!({ "tab": "information", "field": "timezone" }) }) }
                    if !ovrc.is_empty() && controls::button(ui, Icon::Cloud, "Open in OvrC").clicked() { cx.publish(Msg::Show("ovrc")); cx.publish(Msg::Other { to: "ovrc", what: "control", data: Value::Null }) }
                });
            }
        }
        let busy = self.busy();
        let mut go = None;
        controls::row(ui, "Set to", |ui| {
            if same && controls::button_with(ui, Icon::None, "This Computer's Time", Tone::Normal, !busy, "One moment").clicked() { go = Some(json!({})) }
            if !same && there(&zone).is_some() && controls::button_with(ui, Icon::None, "The Right Time There", Tone::Normal, !busy, "One moment").on_hover_text(format!("Now it is {} there ({zone})", there(&zone).map(|t| t.format("%H:%M").to_string()).unwrap_or_default())).clicked() && let Some(t) = there(&zone) { go = Some(json!({ "date": t.format("%Y-%m-%d").to_string(), "time": t.format("%H:%M:%S").to_string() })) }
            controls::named(controls::field(ui, &mut f.date, "2026-12-25", 110.0), "Date");
            controls::named(controls::field(ui, &mut f.time, "17:30", 80.0), "Time");
            let ready = !f.date.trim().is_empty() && !f.time.trim().is_empty();
            if controls::named(controls::button_with(ui, Icon::None, "Set", Tone::Normal, ready && !busy, if busy { "One moment" } else { "Write a date and a time" }), "Set the clock").clicked() { go = Some(json!({ "date": f.date.trim(), "time": f.time.trim() })) }
        });
        if let Some(a) = go { self.jobs.start(Todo::Clock, cx.run("tools", "controller_clock_set", self.who.with(a))) }
    }
    fn source(&mut self, ui: &mut Ui, cx: &mut Cx, f: &mut Form) {
        controls::row(ui, "Gets the time from", |ui| {
            controls::segments(ui, &mut f.source, &[("internet".to_string(), "The Internet"), ("own".into(), "Its Own Clock"), ("server".into(), "A Time Server")]);
            if f.source == "server" { controls::named(controls::field(ui, &mut f.server, "pool.ntp.org", 180.0), "Time server"); }
        });
        controls::hint(ui, match f.source.as_str() { "own" => "For a house without internet. Its clock drifts, so look at it now and then.", "server" => "A computer that tells the time, by name or address.", _ => "As it comes. The controller also gives the time to the other devices." });
        let same = f.source == self.was.source && (f.source != "server" || f.server.trim() == self.was.server);
        let off = if same { "Nothing was changed" } else if self.busy() { "One moment" } else if f.source == "server" && f.server.trim().is_empty() { "Write the time server" } else { "" };
        if !same && controls::button_with(ui, Icon::Save, "Save Time Source", Tone::Primary, off.is_empty(), off).clicked() {
            self.jobs.start(Todo::Source, cx.run("tools", "controller_time_source", self.who.with(json!({ "source": f.source, "server": if f.source == "server" { f.server.trim() } else { "" } }))));
        }
    }
    fn address(&mut self, ui: &mut Ui, cx: &mut Cx, v: &Value, f: &mut Form) {
        controls::heading(ui, "Network Address");
        let (stored, used) = (&v["stored"], &v["in_use"]);
        if stored["address"] != used["address"] && stored["automatic"] != true {
            states::note(ui, Icon::Warning, &format!("The controller still uses {}. {} is stored and counts after a reboot.", text(&used["address"]), text(&stored["address"])));
            if controls::button_with(ui, Icon::Restart, "Reboot...", Tone::Danger, !self.busy(), "One moment").clicked() {
                let (to, from) = (text(&stored["address"]), cx.ops.status()["host"].as_str().unwrap_or("").to_string());
                self.moves = (self.who.one() == Who::Here && !to.is_empty() && !from.is_empty() && to != from).then_some(Moves { to, from });
                self.ask = Some(Ask::danger(format!("Reboot the controller{}?", self.who.on()), format!("It comes back at {} in a few minutes. Until then nothing in the house works.", text(&stored["address"])), "Reboot", Todo::Reboot))
            }
        }
        controls::row(ui, "Address", |ui| {
            // Fixed for the first time: what it uses now is the best thing to begin with.
            if controls::segments(ui, &mut f.automatic, &[(false, "Fixed"), (true, "From the Router")]) && !f.automatic {
                for (at, k) in [(&mut f.address, "address"), (&mut f.netmask, "netmask"), (&mut f.gateway, "gateway")] { if at.trim().is_empty() { *at = text(&used[k]) } }
                if f.dns.trim().is_empty() { f.dns = used["dns"].as_array().into_iter().flatten().map(text).collect::<Vec<_>>().join(", ") }
            }
        });
        if f.automatic {
            controls::row(ui, "In use now", |ui| controls::value(ui, &text(&used["address"])));
            controls::hint(ui, "The router can give another address after a restart. Apps and drivers find the controller more surely with one that stays. The router can also always give it the same one:");
            if controls::button(ui, Icon::Lock, "Always Give It This Address").on_hover_text("Opens Network > Fixed addresses, where the router is told. The controller itself is not changed.").clicked() { cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what: "open", data: json!("net.leases") }) }
        } else {
            // A scan of the network knows whether somebody lives there already.
            let other = if f.address.trim() != text(&used["address"]) && cx.ops.has("net") { taken(cx.read("net", "devices", json!({})).value.as_deref(), &f.address, &text(&used["mac"])) } else { None };
            if let Some(name) = other { states::note(ui, Icon::Warning, &format!("At {} the last network scan found {name}. Two devices with one address both stop working: choose another one.", f.address.trim())) }
            for (label, value, hint) in [("IP Address", &mut f.address, "192.168.1.10"), ("Subnet mask", &mut f.netmask, "255.255.255.0"), ("Gateway", &mut f.gateway, "192.168.1.1")] { controls::row(ui, label, |ui| controls::named(controls::field(ui, value, hint, 180.0), label)); }
        }
        controls::row(ui, "DNS servers", |ui| controls::named(controls::field(ui, &mut f.dns, if f.automatic { "From the router" } else { "192.168.1.1, 8.8.8.8" }, 280.0), "DNS servers"));
        controls::row(ui, "Domain", |ui| controls::named(controls::field(ui, &mut f.domain, "localdomain", 180.0), "Domain"));
        controls::row(ui, "MAC Address", |ui| controls::value(ui, &text(&used["mac"])));
        let new = f.address(&self.was);
        let same = new.as_object().is_none_or(|o| o.is_empty());
        let off = if same { "Nothing was changed" } else if self.busy() { "One moment" } else { "" };
        ui.horizontal(|ui| {
            if controls::button_with(ui, Icon::Save, "Change the Network...", Tone::Primary, off.is_empty(), off).clicked() {
                let moves = !f.automatic && f.address.trim() != text(&used["address"]) || f.automatic != self.was.automatic;
                let t = if moves { format!("{} It counts after a reboot, which is asked for next. After that you, the apps and every driver that knows the old address have to use the new one. If it is wrong, the controller cannot be reached any more over the network.", if f.automatic { "The controller will ask the router for its address.".to_string() } else { format!("The controller will move to {}.", f.address.trim()) }) }
                    else { "Its network starts again at once, so apps and touch screens can lose it for a moment. The address stays the same.".to_string() };
                self.ask = Some(Ask::danger(format!("Change the network of the controller{}?", self.who.on()), t, "Change", Todo::Address(new)));
            }
            if !same && controls::button(ui, Icon::Undo, "Put Back").on_hover_text("What is stored, into the boxes").clicked() { let w = self.was.clone(); (f.automatic, f.address, f.netmask, f.gateway, f.dns, f.domain) = (w.automatic, w.address, w.netmask, w.gateway, w.dns, w.domain) }
            if self.jobs.running(|t| matches!(t, Todo::Address(_))) { states::busy(ui); controls::hint(ui, "The controller changes its network..."); }
        });
    }
    fn snapshot(&mut self, ui: &mut Ui, cx: &mut Cx) {
        controls::heading(ui, "Snapshot");
        controls::hint(ui, "Every log and the state of the system in one zip, made by the controller, into your downloads folder. Control4's support asks for it. It can hold names and addresses of the house.");
        let busy = self.jobs.running(|t| *t == Todo::Snapshot);
        ui.horizontal(|ui| {
            if controls::button_with(ui, Icon::Download, "Take Snapshot", Tone::Normal, !busy, "The controller is making one").clicked() { self.jobs.start(Todo::Snapshot, cx.run("tools", "controller_snapshot", self.who.with(json!({})))) }
            if busy { states::busy(ui); controls::hint(ui, "This takes half a minute to some minutes. You can go on working."); }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_was_changed_is_sent() {
        let v = json!({ "source": "internet", "server": "", "stored": { "automatic": false, "address": "10.0.0.5", "netmask": "255.255.255.0", "gateway": "10.0.0.1", "dns": ["10.0.0.1"], "domain": "localdomain" } });
        let was = Form::from(&v);
        assert_eq!(was.address(&was), json!({}));
        assert_eq!(Form { dns: "10.0.0.1 8.8.8.8".into(), ..was.clone() }.address(&was), json!({ "dns": ["10.0.0.1", "8.8.8.8"] }));
        assert_eq!(Form { automatic: true, ..was.clone() }.address(&was), json!({ "automatic": true }));
        let auto = Form { automatic: true, dns: String::new(), ..was.clone() };
        assert_eq!(was.address(&auto), json!({ "automatic": false, "address": "10.0.0.5", "netmask": "255.255.255.0", "gateway": "10.0.0.1", "dns": ["10.0.0.1"] }));
    }
    #[test]
    fn zones_that_do_not_agree_are_said_in_one_line() {
        assert_eq!(zones(&[("the controller has", "America/New_York".into()), ("the project", "America/New York".into()), ("OvrC", String::new())]), "");
        assert_eq!(zones(&[("the controller has", "America/New_York".into()), ("the project", "America/New_York".into()), ("OvrC", "America/Denver".into())]), "The time zones do not agree: the controller has America/New York, the project America/New York, OvrC America/Denver. Schedules run by the controller's.");
        assert!(there("America/Denver").is_some() && there("Somewhere").is_none());
    }
    #[test]
    fn an_address_that_somebody_has_is_told() {
        let found = json!({ "devices": [{ "ip": "192.0.2.9", "also": ["192.0.2.10"], "mac": "00:0F:FF:01:02:03", "name": "Kitchen TV", "given": "" }, { "ip": "192.0.2.11", "mac": "AA:BB:CC:00:00:01", "name": "" }] });
        assert_eq!(taken(Some(&found), " 192.0.2.10 ", "aa").as_deref(), Some("Kitchen TV"));
        assert_eq!(taken(Some(&found), "192.0.2.9", "000fff010203"), None, "the controller itself");
        assert_eq!(taken(Some(&found), "192.0.2.11", "").as_deref(), Some("AA:BB:CC:00:00:01"));
        assert!(taken(Some(&found), "192.0.2.12", "").is_none() && taken(None, "192.0.2.9", "").is_none());
    }
    #[test]
    fn the_difference_is_said_in_words() { assert_eq!([off_by(-2), off_by(-86_400 * 3), off_by(130)], ["The same as this computer.", "3 days behind this computer.", "2 minutes ahead of this computer."]) }
}
