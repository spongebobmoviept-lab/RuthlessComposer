//! The devices of the house that could get a driver: the ones that announced themselves to the controller, the ones the
//! network scan found and the ones OvrC knows. One list, each marked with who saw it, and a device once.
use crate::Want;
use crate::data::{Found, FoundList, Named, Project, facts, kind_name};
use crate::dialogs::room_items;
use crate::manage::short;
use area::{Cx, Value, json};
use egui::Ui;
use kit::controls::Tone;
use kit::pickers::pick;
use kit::{About, Column, Icon, Table, colors, controls, menu, states, tree};
use std::collections::{BTreeSet, HashMap};

/// Devices that were added from this list and that the controller could not tie to what announced itself (their driver has
/// no network connection): the controller goes on calling them new. By what announced itself: the project item.
pub type Given = HashMap<String, (i64, String)>;

pub const SCAN: &str = "network scan";
pub const CLOUD: &str = "OvrC";
const ABOUT: About = About {
    icon: Icon::Network, title: "Discovered", what: "Devices in the house that could get a driver, whoever found them.",
    when: "When something is installed and is not in the project yet, or is in it without its address.",
    example: "A new TV announces itself. Choose its room and press Add: driver, name and address are filled in.",
    get: "The controller lists what announces itself (SDDP). The network scan and OvrC add what stays silent. \"Look from this computer too\" lets this computer listen as well: that helps when the controller is in another part of the network, or has not been told to look yet.",
};

#[derive(Clone, Copy, PartialEq, Default)]
enum By { #[default] All, Said, Scan, Cloud }
#[derive(Default)]
pub struct Discovered { pub table: Table, here: bool, by: By, pub room: Option<i64>, pub given: Given }

fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("").trim() }
fn list<'a>(v: Option<&'a Value>, k: &str) -> &'a [Value] { v.and_then(|v| v[k].as_array()).map_or(&[], |a| a) }

/// What the other finders know, beside the ones that announced themselves.
#[derive(Default)]
pub struct Others { pub more: Vec<Found>, /** They have it, and so has the project. */ pub known: usize, /** The best name of an address: the one a person gave, OvrC's, the device's own. */ names: HashMap<String, String> }
impl Others {
    /// `rows`: the network addresses of the project.
    pub fn of(said: &[Found], project: Option<&Project>, rows: Option<&Value>, scan: Option<&Value>, cloud: Option<&Value>) -> Others {
        let mut out = Others::default();
        let mut used: BTreeSet<&str> = said.iter().map(|f| f.ip.as_str()).collect();
        let theirs: BTreeSet<&str> = list(rows, "rows").iter().map(|r| s(r, "ip")).filter(|i| !i.is_empty()).collect();
        // A device of the project without an address may be the one that was found.
        let without: BTreeSet<i64> = list(rows, "rows").iter().filter(|r| r["identified"] == false).filter_map(|r| r["device_id"].as_i64()).collect();
        let clouds = || list(cloud, "devices").iter().chain(list(cloud, "seen"));
        for d in list(scan, "devices") { let n = [s(d, "given"), s(d, "name")].into_iter().find(|n| !n.is_empty()).unwrap_or(""); if !n.is_empty() { out.names.insert(s(d, "ip").into(), n.into()); } }
        for d in clouds().filter(|d| !s(d, "name").is_empty()) { if list(scan, "devices").iter().all(|x| s(x, "ip") != s(d, "address") || s(x, "given").is_empty()) { out.names.insert(s(d, "address").into(), s(d, "name").into()); } }
        let scanned = list(scan, "devices").iter().filter(|d| s(d, "mark") != "gone").map(|d| (s(d, "ip"), s(d, "maker"), s(d, "model"), s(d, "kind"), SCAN));
        for (ip, maker, model, kind, by) in scanned.chain(clouds().map(|d| (s(d, "address"), s(d, "brand"), s(d, "model"), s(d, "kind"), CLOUD))) {
            // What nobody controls from a house, and what tells nothing of itself, would only hide the rest.
            if ip.is_empty() || matches!(kind, "phone" | "computer" | "printer") || maker.is_empty() && model.is_empty() && kind.is_empty() || !used.insert(ip) { continue }
            if theirs.contains(ip) { out.known += 1; continue }
            let same = project.iter().flat_map(|p| &p.drivers).filter(|u| !u.agent && !model.is_empty() && u.model.eq_ignore_ascii_case(model)).flat_map(|u| &u.used_by).filter(|b| without.contains(&b.id)).map(|b| Named { id: b.id, name: b.name.clone() }).collect();
            out.more.push(Found { manufacturer: maker.into(), model: model.into(), proxy: kind.into(), ip: ip.into(), host: if model.is_empty() && maker.is_empty() { kind_name(kind) } else { maker.into() }, seen_by: by.into(), same_driver: same, ..Default::default() });
        }
        out
    }
    fn name(&self, f: &Found) -> String { self.names.get(&f.ip).filter(|n| !f.ip.is_empty() && !n.eq_ignore_ascii_case(&f.host)).cloned().unwrap_or_default() }
}

impl Discovered {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, busy: bool) -> Option<Want> {
        const COLS: &[Column] = &[Column::new("model", "Device", 170.0).grow(), Column::new("maker", "Manufacturer", 130.0), Column::new("kind", "Device Type", 130.0), Column::new("ip", "Address", 110.0), Column::new("driver", "Driver", 170.0).grow(), Column::new("item", "In the project as", 190.0).grow(), Column::new("by", "Found by", 110.0)];
        let mut want = None;
        ABOUT.line(ui);
        let r = cx.ops.read::<FoundList>("drivers", "discovered", json!({ "here": self.here }));
        let project = cx.ops.read::<Project>("drivers", "in_project", json!({}));
        let rooms = room_items(project.value.as_deref());
        let said = r.value.clone();
        // The other finders are asked for what they have already. None of them starts anything for this.
        let get = |area: &str, op: &str| if cx.ops.has(area) { cx.ops.read::<Value>(area, op, json!({})).value } else { None };
        let (rows, scan, cloud) = (get("connections", "network"), get("net", "devices"), get("ovrc", "house"));
        let heard: &[Found] = said.as_ref().map_or(&[], |l| &l.devices);
        let others = Others::of(heard, project.value.as_deref(), rows.as_deref(), scan.as_deref(), cloud.as_deref());
        // One that was added a moment ago without its address is in the project, whatever the controller calls it, as long as it is there.
        let there = |id: i64| project.value.as_ref().is_none_or(|p| p.drivers.iter().flat_map(|d| &d.used_by).any(|b| b.id == id));
        let all: Vec<(Found, bool)> = heard.iter().chain(&others.more).map(|f| {
            let given = self.given.get(&f.key()).filter(|(id, _)| f.item.is_none() && there(*id));
            let mut f = Found { name: others.name(f), ..f.clone() };
            if let Some((id, name)) = given { f.item = Some(Named { id: *id, name: name.clone() }) }
            (f, given.is_some())
        }).collect();
        let by = |f: &Found| match f.seen_by.as_str() { SCAN => By::Scan, CLOUD => By::Cloud, _ => By::Said };
        let n = |b: By| all.iter().filter(|(f, _)| by(f) == b).count();
        let counts = [all.len(), n(By::Said), n(By::Scan), n(By::Cloud)];
        let devices: Vec<(Found, bool)> = all.into_iter().filter(|(f, _)| self.by == By::All || by(f) == self.by).collect();
        let id = |f: &Found| tree::key(&(&f.host, &f.ip, &f.kind));
        let in_room = |s: &Self| rooms.iter().find(|r| Some(r.id) == s.room).map(|r| r.label.clone());
        // Several get a window, where each has its name and can have a room of its own.
        let add = |s: &Self, new: Vec<Found>| match s.room.filter(|r| rooms.iter().any(|i| i.id == *r)) { Some(room) if new.len() == 1 => Want::AddFound(new, room), room => Want::AskRoom(new, room) };
        controls::toolbar(ui, |ui| {
            pick(ui, "room", &mut self.room, &rooms, "Choose the room", (ui.available_width() * 0.3).clamp(110.0, 210.0));
            let one: Vec<&Found> = devices.iter().filter(|(f, _)| self.table.selected.contains(&id(f)) && f.item.is_none()).map(|(f, _)| f).collect();
            let n = one.len();
            let label = match (n > 1, in_room(self)) { (false, None) => "Add...".to_string(), (true, _) => format!("Add {n}..."), (false, Some(r)) => format!("Add to {}", short(&r)) };
            if controls::button_with(ui, Icon::Add, &label, Tone::Primary, n > 0 && !busy, if busy { "Working on it" } else { "Select a device that is not in the project yet" }).clicked() { want = Some(add(self, one.iter().map(|f| (*f).clone()).collect())) }
            // The same driver is in the project: often that is this very device, and it only needs its address.
            if let [f] = one[..] && let [x] = &f.same_driver[..] && controls::button_with(ui, Icon::Target, &format!("This is {}", short(&x.name)), Tone::Normal, !busy, "Working on it").on_hover_text("Nothing is added: the device of the project gets this address.").clicked() { want = Some(Want::ThisIs(f.clone(), x.clone())) }
            if r.busy { states::busy(ui) } else if controls::icon_button(ui, Icon::Refresh, "Refresh").clicked() { for a in ["drivers/discovered", "net/devices", "ovrc/house", "connections/network"] { cx.ops.refresh(a) } }
            controls::switch(ui, &mut self.here, "Look from this computer too").on_hover_text("Also asks on the network this computer is on. Useful at the house, with nothing added yet.");
        });
        if let Some(n) = said.as_ref().and_then(|l| l.note.as_ref()) { states::note(ui, Icon::Info, n) }
        if said.is_none() && others.more.is_empty() { r.show(ui, cx.ops, "Asking the controller which devices announced themselves..."); return want }
        let tools = cx.ops.has("net") && cx.shared.pages.iter().any(|p| p.key == "net");
        let no_scan = scan.as_ref().is_none_or(|v| list(Some(v), "devices").is_empty());
        if counts[0] == 0 {
            let mut ways = vec![(Icon::Refresh, "Refresh"), (Icon::Search, "Find a Driver")];
            if tools { ways.push((Icon::Network, "Scan the network")) }
            match states::offer(ui, Icon::Network, "No device has announced itself", "It must be on the controller's network, and it can take a minute after it starts. Some devices never announce themselves: a network scan finds those, or add them from Find a Driver.", &ways) { Some(0) => cx.ops.refresh("drivers/discovered"), Some(1) => want = Some(Want::Run("drivers.find")), Some(_) => cx.publish(area::Msg::Show("net")), None => {} }
            return want
        }
        controls::toolbar(ui, |ui| {
            let t: Vec<String> = [("All", counts[0]), ("Announced themselves", counts[1]), ("Network scan", counts[2]), ("OvrC", counts[3])].iter().map(|(t, n)| format!("{t} ({n})")).collect();
            let l = [(By::All, t[0].as_str()), (By::Said, &t[1]), (By::Scan, &t[2]), (By::Cloud, &t[3])];
            let narrow = ui.available_width() < 640.0;
            if narrow { controls::choice(ui, "Found by", &mut self.by, &l, 170.0); } else { controls::segments(ui, &mut self.by, &l); }
            if others.known > 0 { controls::hint(ui, &format!("{} more {} in the project already.", others.known, if others.known == 1 { "is" } else { "are" })); }
            if tools && no_scan { controls::hint(ui, "No network scan of this house yet."); if controls::link(ui, "Scan the network").clicked() { cx.publish(area::Msg::Show("net")) } }
        });
        let place = |f: &Found, loose: bool| match (&f.item, f.same_driver.as_slice()) { (Some(i), _) if loose => format!("{}, without its address", i.name), (Some(i), _) => i.name.clone(), (None, [a, ..]) => format!("New. Same driver as {}", a.name), _ => "New".into() };
        let c = colors();
        let wide = ui.available_width();
        let show: &[usize] = if wide < 620.0 { &[0, 3, 5] } else if wide < 860.0 { &[0, 1, 3, 5] } else { &[0, 1, 2, 3, 6, 4, 5] };
        let cols: Vec<Column> = show.iter().map(|&i| COLS[i]).collect();
        let who = |f: &Found| match f.seen_by.as_str() { SCAN => "Network scan", CLOUD => "OvrC", "controller" => "Controller", "" => "", _ => "This computer" };
        let out = self.table.view(&cols, devices.len(), |i| id(&devices[i].0)).icon(|i| { let f = &devices[i].0; kit::Kind::named(&f.proxy).unwrap_or_else(|| kit::Kind::of(&facts(&f.proxy, "", &f.model, &f.driver, false))).look() })
            .mark(|i| devices[i].0.item.is_some().then_some((Icon::Ok, "In the project")))
            .tone(|i| devices[i].0.item.is_some().then_some(c.muted))
            .text(|i, col| { let (f, loose) = &devices[i]; match show[col] {
                0 => { let m = if f.model.is_empty() { f.host.as_str() } else { &f.model }; if f.name.is_empty() { m.into() } else { format!("{m} ({})", f.name).into() } }
                1 => f.manufacturer.as_str().into(), 2 => kit::Kind::named(&f.proxy).map_or_else(|| kind_name(&f.proxy), |k| k.name.into()).into(), 3 => f.ip.as_str().into(), 4 => if f.driver.is_empty() { "Will be looked up".into() } else { f.driver.as_str().into() }, 6 => who(f).into(), _ => place(f, *loose).into() } })
            .empty("None of them was found this way.").show(ui);
        if let Some((f, _)) = out.activated.and_then(|k| devices.iter().find(|(f, _)| id(f) == k)) { want = Some(match &f.item { Some(i) => Want::Item(i.id, false), None => add(self, vec![f.clone()]) }) }
        // Composer's own two: the same add with the device's address, and what the device says of itself.
        out.menu(|ui, k| if let Some((f, _)) = devices.iter().find(|(f, _)| id(f) == k) {
            if menu::item_with(ui, Icon::Add, &in_room(self).map_or("Add...".into(), |r| format!("Add to {r}")), "", None, if f.item.is_some() { "It is in the project already" } else { "" }).clicked() { want = Some(add(self, vec![f.clone()])) }
            if f.item.is_none() { for x in f.same_driver.iter().take(12) { if menu::item(ui, Icon::Target, &format!("This is {}", x.name), "").on_hover_text("Nothing is added: the device of the project gets this address.").clicked() { want = Some(Want::ThisIs(f.clone(), x.clone())) } } }
            if menu::item_with(ui, Icon::Jump, "Show it in the project", "", None, if f.item.is_none() { "It is not in the project yet" } else { "" }).clicked() && let Some(i) = &f.item { want = Some(Want::Item(i.id, false)) }
            if menu::item_with(ui, Icon::Search, "Find its driver", "", None, if f.driver.is_empty() && f.model.is_empty() { "It tells nothing about itself" } else { "" }).clicked() { want = Some(Want::Look(if f.model.is_empty() { f.driver.clone() } else { format!("{} {}", f.manufacturer, f.model) })) }
        });
        want
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{By as Used1, Used};
    #[test]
    fn each_device_stands_there_once_with_who_saw_it() {
        let said = [Found { ip: "192.0.2.1".into(), model: "TV".into(), host: "tv-1".into(), ..Default::default() }];
        let scan = json!({ "devices": [
            { "ip": "192.0.2.1", "name": "tv-1.local", "maker": "Acme" }, { "ip": "192.0.2.2", "maker": "Acme", "model": "AVR-900", "kind": "receiver", "name": "avr" },
            { "ip": "192.0.2.3", "maker": "Pear", "model": "Phone 9", "kind": "phone" }, { "ip": "192.0.2.4", "maker": "Acme", "model": "Old", "mark": "gone" }, { "ip": "192.0.2.5" }, { "ip": "192.0.2.9", "maker": "Acme", "model": "Hub" }] });
        let cloud = json!({ "devices": [{ "address": "192.0.2.2", "name": "Den Receiver", "brand": "Acme" }, { "address": "192.0.2.6", "name": "Rack Power", "brand": "Watt", "model": "W-8", "kind": "power" }], "seen": [{ "address": "192.0.2.1", "name": "Living TV" }] });
        let rows = json!({ "rows": [{ "device_id": 9, "ip": "192.0.2.9", "identified": true }, { "device_id": 44, "ip": "", "identified": false }] });
        let p = Project { drivers: vec![Used { file: "avr.c4z".into(), model: "avr-900".into(), used_by: vec![Used1 { id: 44, name: "Receiver".into(), ..Default::default() }, Used1 { id: 45, name: "Has one".into(), ..Default::default() }], ..Default::default() }], ..Default::default() };
        let o = Others::of(&said, Some(&p), Some(&rows), Some(&scan), Some(&cloud));
        assert_eq!(o.more.iter().map(|f| (f.ip.as_str(), f.seen_by.as_str())).collect::<Vec<_>>(), [("192.0.2.2", SCAN), ("192.0.2.6", CLOUD)]);
        assert_eq!((o.known, o.more[0].same_driver.iter().map(|n| n.id).collect::<Vec<_>>()), (1, vec![44]), "only the one without an address can be it");
        // The name OvrC has is proposed, also for one that announced itself.
        assert_eq!((o.name(&said[0]), o.name(&o.more[0]), o.name(&o.more[1])), ("Living TV".into(), "Den Receiver".into(), "Rack Power".into()));
        assert_eq!((o.more[0].at(), o.more[0].tie()), (Some("192.0.2.2"), None));
    }
}
