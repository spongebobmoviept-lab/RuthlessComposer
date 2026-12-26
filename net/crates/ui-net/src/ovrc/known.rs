//! A device of OvrC beside the same one in the open project and in the scan of the network. The MAC address of the scan says for sure which one it is.
//! Without a scan the address decides, and then it says so. Only for the house of the open project: other houses have the same addresses.
use super::same_mac;
use super::shapes::Row;
use area::{Cx, Msg, json};
use egui::Ui;
use kit::{Icon, controls, states};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Seen { ip: String, mac: Option<String> }
#[derive(Default, Deserialize)]
#[serde(default)]
struct Scan { devices: Vec<Seen> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Entry { device_id: i64, device_name: String, room: Option<String>, network: String, address_type: i64, address: String, uuid: String, ip: Option<String> }
#[derive(Default, Deserialize)]
#[serde(default)]
struct Entries { rows: Vec<Entry> }
#[derive(Default, Deserialize)]
#[serde(default)]
struct Heard { devices: Vec<Name> }
#[derive(Default, Deserialize)]
#[serde(default)]
struct Name { uuid: String, address: String }

/// What is known about one of them besides OvrC.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Known {
    /// Its id and name in the project. The name with its room.
    pub item: Option<(i64, String)>,
    /// Only the address says that it is this one.
    pub by_address: bool,
    /// The project looks for it somewhere else.
    pub old: String,
    /// It is in the list of the Network page, at this address.
    pub scanned: String,
}
/// The project and the scan, once both were read. Ids of OvrC's devices.
#[derive(Default)]
pub struct Beside { pub of: HashMap<String, Known>, pub ready: bool }

/// Whose it is: `rows` are the devices of the house of the open project.
fn work_out(rows: &[Row], scan: &[Seen], project: &[Entry], heard: &[Name]) -> HashMap<String, Known> {
    // A device that announces itself is where it was heard.
    let at = |e: &Entry| if e.address_type != 1 { e.address.clone() } else { e.ip.clone().filter(|i| !i.is_empty()).or_else(|| heard.iter().find(|h| !e.uuid.is_empty() && h.uuid.eq_ignore_ascii_case(&e.uuid)).map(|h| h.address.clone())).unwrap_or_default() };
    let all: Vec<(String, &Entry)> = project.iter().filter(|e| e.network == "ip").map(|e| (at(e), e)).filter(|x| !x.0.is_empty()).collect();
    let by = |ip: &str| all.iter().find(|x| !ip.is_empty() && x.0 == ip).map(|x| x.1);
    rows.iter().map(|d| {
        let seen = scan.iter().find(|s| s.mac.as_deref().is_some_and(|m| same_mac(m, &d.mac)));
        let taken = |ip: &str| scan.iter().any(|s| s.ip == ip && s.mac.as_deref().is_some_and(|m| !d.mac.is_empty() && !same_mac(m, &d.mac)));
        let mut k = Known { scanned: seen.map(|s| s.ip.clone()).unwrap_or_default(), ..Default::default() };
        let named = |e: &Entry| (e.device_id, match &e.room { Some(r) if !r.is_empty() => format!("{r} › {}", e.device_name), _ => e.device_name.clone() });
        if let Some(e) = seen.and_then(|s| by(&s.ip)) { k.item = Some(named(e)) }
        // Its address in OvrC, unless the scan found somebody else there.
        else if let Some(e) = by(&d.address).filter(|_| !taken(&d.address)) {
            k.item = Some(named(e));
            k.by_address = seen.is_none();
            if let Some(s) = seen { k.old = d.address.clone(); k.scanned = s.ip.clone() }
        }
        (d.id.clone(), k)
    }).collect()
}
/// Read both. Nothing goes out for it: the project is there, and the list of the scan, too.
pub fn read(cx: &Cx, rows: &[Row]) -> Beside {
    if !cx.ops.is_connected() || rows.is_empty() { return Beside::default() }
    let project = cx.ops.read::<Entries>("connections", "network", json!({}));
    let heard = cx.ops.read::<Heard>("connections", "available", json!({}));
    let scan = cx.ops.read::<Scan>("net", "devices", json!({}));
    let Some(p) = project.value else { return Beside::default() };
    Beside { of: work_out(rows, scan.value.as_deref().map_or(&[], |s| &s.devices), &p.rows, heard.value.as_deref().map_or(&[], |h| &h.devices)), ready: true }
}
/// The lines in the details, with the ways to it.
pub fn part(ui: &mut Ui, cx: &mut Cx, d: &Row, k: &Known) {
    ui.add_space(6.0);
    controls::heading(ui, "In the open project");
    match &k.item {
        Some((id, name)) => {
            controls::row(ui, "It is", |ui| controls::value(ui, name));
            if k.by_address { controls::hint(ui, "Known by its address alone. Scan the network once, then the MAC address says for sure."); }
            if !k.old.is_empty() { states::note(ui, Icon::Warning, &format!("The project looks for it at {}, and it is at {} now.", k.old, k.scanned)) }
            ui.horizontal_wrapped(|ui| {
                if controls::button(ui, Icon::Project, "Show in System Design").clicked() { cx.publish(Msg::Show("system")); cx.publish(Msg::OpenItem { area: "system", id: *id }) }
                if !k.old.is_empty() && controls::button(ui, Icon::Edit, "Change the address there...").clicked() { cx.publish(Msg::Show("connections")); cx.publish(Msg::Other { to: "connections", what: "network", data: json!({ "id": id }) }) }
            });
        }
        None => { controls::hint(ui, if d.is("CONTROL4") { "A controller has no address of its own there." } else { "Not there, or without an address." }); }
    }
    let at = if k.scanned.is_empty() { &d.address } else { &k.scanned };
    if at.is_empty() { return }
    let tip = if k.scanned.is_empty() { "The last scan did not have it. There you can scan again" } else { "What the scan found out about it, its web page, and how to put it into the project" };
    if controls::button(ui, Icon::Network, "Show in Network").on_hover_text(tip).clicked() { cx.publish(Msg::Show("net")); cx.publish(Msg::Other { to: "net", what: "device", data: json!({ "address": at }) }) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: &str, ip: &str, mac: &str) -> Row { Row { id: id.into(), address: ip.into(), mac: mac.into(), ..Default::default() } }
    fn seen(ip: &str, mac: &str) -> Seen { Seen { ip: ip.into(), mac: Some(mac.into()) } }
    fn entry(id: i64, ip: &str) -> Entry { Entry { device_id: id, device_name: format!("D{id}"), network: "ip".into(), address: ip.into(), ..Default::default() } }
    #[test]
    fn the_mac_address_decides_and_not_the_address() {
        let rows = [row("switch", "192.0.2.9", "D4:6A:91:00:00:01"), row("camera", "192.0.2.5", "D4:6A:91:00:00:02"), row("far", "192.0.2.7", "D4:6A:91:00:00:03"), row("gone", "192.0.2.8", "D4:6A:91:00:00:04")];
        // The switch has a new address, which OvrC does not know yet. At the old one of the camera stands something else now.
        let scan = [seen("192.0.2.2", "d46a91000001"), seen("192.0.2.5", "00:00:00:00:00:99")];
        let project = [entry(1, "192.0.2.2"), entry(2, "192.0.2.5"), entry(3, "192.0.2.7"), Entry { address_type: 1, uuid: "Speaker".into(), address: "speaker".into(), ..entry(4, "") }];
        let k = work_out(&rows, &scan, &project, &[Name { uuid: "speaker".into(), address: "192.0.2.8".into() }]);
        assert_eq!((k["switch"].item.as_ref().unwrap().0, k["switch"].by_address, k["switch"].scanned.as_str()), (1, false, "192.0.2.2"));
        assert_eq!(k["camera"].item, None, "the scan says that somebody else is there");
        assert_eq!((k["far"].item.as_ref().unwrap().0, k["far"].by_address), (3, true));
        assert_eq!(k["gone"].item.as_ref().unwrap().0, 4, "where it was heard");
        // The project still has the old address: it says so.
        let k = work_out(&rows[..1], &scan, &[entry(1, "192.0.2.9")], &[]);
        assert_eq!((k["switch"].item.as_ref().unwrap().0, k["switch"].old.as_str()), (1, "192.0.2.9"));
    }
}
