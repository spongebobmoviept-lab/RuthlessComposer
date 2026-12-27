//! Communication, the intercom of OS 3: who is in it, groups that ring together, how long a call rings,
//! door stations and phones of other makers, and what a communication server can say to programming.
//!
//! Tried on 3.4.2; OS 4 has no such agent. What the agent does not say: a device a group cannot have is
//! left out, a group may take a name that is in use, renaming `All` changes nothing, and a missing
//! password deletes the old one. The devices of a group and its way of ringing go by its name.

use crate::extra::{changed, find, first, lost, named, send, text, try_send};
use crate::state::{child_i64, driver_base, truthy, Names};
use c4_ctx::c4_core::item_type;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

async fn agent(ctx: &Ctx) -> AreaResult<i64> { find(ctx, "agent_videointercom", "Communication").await }

#[derive(Debug, Clone, PartialEq)]
struct Group { id: i64, name: String, in_turn: bool, members: Vec<i64> }
async fn groups(ctx: &Ctx, agent: i64) -> AreaResult<Vec<Group>> {
    let r = send(ctx, agent, "GET_GROUPS", &[]).await?;
    let list = r.iter("group").map(|g| Group { id: child_i64(g, "groupId").unwrap_or(-1), name: text(g, "name"), in_turn: text(g, "ringType") == "HUNT", members: g.find_all("devices/device").iter().filter_map(|d| child_i64(d, "deviceId")).collect() }).collect();
    Ok(list)
}

/// A door station, phone or gate of another maker, reached by a SIP address.
#[derive(Debug, Clone, PartialEq)]
struct Other { id: i64, name: String, address: String, password: String, email: String, camera: (bool, String, i64, i64), door: bool, phone: bool, buttons: [(bool, String); 2], hidden: bool }
impl Other {
    fn read(e: &Element) -> Other {
        let (t, n, on) = (|k: &str| text(e, k), |k: &str| child_i64(e, k).unwrap_or(0), |k: &str| truthy(&text(e, k)));
        Other {
            id: n("deviceId"), name: t("callerId"), address: t("sipAOR"), password: t("password"), email: t("email"), camera: (on("useAltCamera"), t("altCameraName"), n("altCameraDevId"), n("altCameraProxyId")),
            door: on("isDoorStation"), phone: on("isMobileUser"), buttons: [(on("useCustomButton1"), t("customButton1Label")), (on("useCustomButton2"), t("customButton2Label"))], hidden: on("excludeFromNav"),
        }
    }
    fn json(&self, names: &Names) -> Value {
        let camera = self.camera.0.then_some(self.camera.3);
        json!({
            "id": self.id, "name": self.name, "address": self.address, "has_password": !self.password.is_empty(), "door_station": self.door, "phone": self.phone, "camera_id": camera, "camera": camera.map(|c| names.label(c)),
            "button_1": if self.buttons[0].0 { &self.buttons[0].1 } else { "" }, "button_2": if self.buttons[1].0 { &self.buttons[1].1 } else { "" }, "hidden": self.hidden,
        })
    }
    fn params(&self) -> Vec<(&'static str, String)> {
        let b = |v: bool| if v { "True" } else { "False" }.to_string();
        vec![
            ("deviceId", self.id.to_string()), ("callerId", self.name.clone()), ("sipAOR", self.address.clone()), ("password", self.password.clone()), ("email", self.email.clone()),
            ("useAltCamera", b(self.camera.0)), ("altCameraName", self.camera.1.clone()), ("altCameraDevId", self.camera.2.to_string()), ("altCameraProxyId", self.camera.3.to_string()),
            ("isDoorStation", b(self.door)), ("isMobileUser", b(self.phone)), ("currentState", "1".into()),
            ("useCustomButton1", b(self.buttons[0].0)), ("customButton1Label", self.buttons[0].1.clone()), ("useCustomButton2", b(self.buttons[1].0)), ("customButton2Label", self.buttons[1].1.clone()), ("excludeFromNav", b(self.hidden)),
        ]
    }
}
async fn others(ctx: &Ctx, agent: i64) -> AreaResult<Vec<Other>> { Ok(send(ctx, agent, "GET_EXDEVICES", &[]).await?.iter("exdevice").map(Other::read).collect()) }
/// Composer's rule: `user@1.2.3.4`, the user without signs that mean something in an address.
fn is_address(a: &str) -> bool {
    let Some((user, ip)) = a.split_once('@') else { return false };
    !user.is_empty() && user.chars().all(|c| c.is_alphanumeric() || "-._".contains(c)) && ip.split('.').count() == 4 && ip.split('.').all(|p| p.len() < 4 && p.parse::<u8>().is_ok())
}

/// `communication`: everything the page shows. Keys and passwords stay out.
pub async fn read(ctx: &Ctx) -> AreaResult {
    let agent = agent(ctx).await?;
    let (names, items) = (Names::load(ctx).await?, ctx.items().await?);
    // The agent calls a touch screen after its model; people named the device it belongs to.
    let own = |id: i64| items.of_type(item_type::DRIVER).iter().find(|d| d.children.iter().any(|c| c.id == id)).map(|d| d.name.clone());
    let device = |d: &Element| {
        let id = child_i64(d, "deviceId").unwrap_or(0);
        let state = text(d, "state").parse::<i64>().unwrap_or(0);
        json!({ "id": id, "name": own(id).unwrap_or_else(|| text(d, "name")), "room": text(d, "room"), "in_project": names.name(id).is_some(), "online": state > 0, "busy": state > 1, "kind": if truthy(&text(d, "isDoorStation")) { "Door station" } else if truthy(&text(d, "isMobileUser")) { "Phone" } else { "Touch screen" } })
    };
    let devices: Vec<Value> = send(ctx, agent, "GET_DEVICES", &[]).await?.iter("device").map(device).collect();
    let groups: Vec<Value> = groups(ctx, agent).await?.iter().map(|g| json!({ "id": g.id, "name": g.name, "in_turn": g.in_turn, "members": g.members.iter().map(|m| devices.iter().find(|d| d["id"] == *m).cloned().unwrap_or_else(|| json!({ "id": m, "name": names.label(*m), "room": "", "in_project": false }))).collect::<Vec<_>>() })).collect();
    let cameras: Vec<Value> = items.of_type(item_type::PROXY).iter().filter(|p| driver_base(p.driver_file.as_deref().unwrap_or("")) == "camera").map(|p| json!({ "id": p.id, "name": names.label(p.id) })).collect();
    let one = |r: &Element, t: &str| first(r, t).to_string();
    Ok(json!({
        "agent_id": agent, "devices": devices, "groups": groups, "cameras": cameras,
        "others": others(ctx, agent).await?.iter().map(|o| o.json(&names)).collect::<Vec<_>>(),
        "ring_seconds": one(&try_send(ctx, agent, "GET_TIMEOUT").await?, "value").trim().parse::<i64>().ok(),
        "server_mode": one(&try_send(ctx, agent, "GET_COMMSERVER_MODE").await?, "mode"),
        "server_address": one(&try_send(ctx, agent, "GET_COMMSERVER_ADDRESS").await?, "address"),
        "server_events": event_names(&try_send(ctx, agent, "GET_COMMSERVER_EVENTS").await?),
    }))
}

/// `intercom_ring_set`: Composer's slider goes from 10 to 120.
pub async fn ring_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let seconds = args.i64("seconds")?;
    if !(10..=120).contains(&seconds) { return Err(AreaError::bad_request("A call rings 10 to 120 seconds.")) }
    let agent = agent(ctx).await?;
    let now = || async { AreaResult::Ok(first(&send(ctx, agent, "GET_TIMEOUT", &[]).await?, "value").trim().parse::<i64>().unwrap_or(0)) };
    let was = now().await?;
    send(ctx, agent, "SET_TIMEOUT", &[("timeout", &seconds.to_string())]).await?;
    changed(ctx);
    if now().await? != seconds { return Err(lost("the time is still the old one")) }
    Ok(json!({ "seconds": seconds, "undo": if (10..=120).contains(&was) { json!([{ "op": "intercom_ring_set", "args": { "seconds": was } }]) } else { json!([]) } }))
}

/// `intercom_group_save`: without `id` a new one. `members` is the whole list, in the order they ring.
pub async fn group_save(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = agent(ctx).await?;
    let there = groups(ctx, agent).await?;
    let id = args.opt_i64("id")?;
    if id == Some(0) { return Err(AreaError::conflict("The group All always has every device. It cannot be changed.")) }
    let old = match id { Some(i) => Some(there.iter().find(|g| g.id == i).cloned().ok_or_else(|| AreaError::not_found(format!("There is no intercom group {i}.")))?), None => None };
    let mut g = old.clone().unwrap_or(Group { id: 0, name: String::new(), in_turn: false, members: vec![] });
    if old.is_none() || args.has("name") { g.name = named(args, "A group")?.to_string(); }
    if g.name.chars().count() > 30 { return Err(AreaError::bad_request("The name of a group has at most 30 letters.")) }
    if there.iter().any(|o| o.id != g.id && o.name.eq_ignore_ascii_case(&g.name)) || g.name.eq_ignore_ascii_case("all") { return Err(AreaError::conflict(format!("There is already a group called \"{}\".", g.name))) }
    if let Some(t) = args.opt_bool("in_turn")? { g.in_turn = t; }
    if let Some(m) = args.get("members").filter(|m| !m.is_null()) {
        let list: Vec<i64> = m.as_array().map(|a| a.iter().filter_map(|v| v.as_i64().or(v["id"].as_i64())).collect()).ok_or_else(|| AreaError::bad_request("members is a list of numbers."))?;
        let can: Vec<i64> = send(ctx, agent, "GET_DEVICES", &[]).await?.iter("device").filter_map(|d| child_i64(d, "deviceId")).collect();
        if let Some(x) = list.iter().find(|x| !can.contains(x)) { return Err(AreaError::not_found(format!("{x} is not a device of the intercom."))) }
        g.members.clear();
        for x in list { if !g.members.contains(&x) { g.members.push(x) } }
    }
    match &old {
        None => {
            send(ctx, agent, "CREATE_GROUP", &[("name", &g.name)]).await?;
            g.id = groups(ctx, agent).await?.iter().find(|n| n.name == g.name).map(|n| n.id).ok_or_else(|| lost("the group is not in the list"))?;
        }
        Some(o) => if o.name != g.name { send(ctx, agent, "RENAME_GROUP", &[("groupId", &g.id.to_string()), ("name", &g.name)]).await?; }
    }
    if old.as_ref().map_or(g.in_turn, |o| o.in_turn != g.in_turn) { send(ctx, agent, "SET_GROUP_RING_TYPE", &[("name", &g.name), ("ringType", if g.in_turn { "HUNT" } else { "RING_ALL" })]).await?; }
    if old.as_ref().map_or(!g.members.is_empty(), |o| o.members != g.members) {
        let xml: String = g.members.iter().map(|m| format!("<device><deviceId>{m}</deviceId></device>")).collect();
        send(ctx, agent, "SET_GROUP_DEVICES", &[("name", &g.name), ("xml", &format!("<devices>{xml}</devices>"))]).await?;
    }
    changed(ctx);
    let kept = groups(ctx, agent).await?.into_iter().find(|k| k.id == g.id).ok_or_else(|| lost("the group is not in the list"))?;
    if kept != g { return Err(lost("the group was kept differently").with_detail(back(&kept))) }
    let mut v = back(&g);
    v["undo"] = match old { None => json!([{ "op": "intercom_group_remove", "args": { "id": g.id } }]), Some(o) => json!([{ "op": "intercom_group_save", "args": back(&o) }]) };
    Ok(v)
}
fn back(g: &Group) -> Value { json!({ "id": g.id, "name": g.name, "in_turn": g.in_turn, "members": g.members }) }
pub async fn group_remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = agent(ctx).await?;
    if id == 0 { return Err(AreaError::conflict("The group All always has every device. It cannot be deleted.")) }
    let old = groups(ctx, agent).await?.into_iter().find(|g| g.id == id).ok_or_else(|| AreaError::not_found(format!("There is no intercom group {id}.")))?;
    send(ctx, agent, "DELETE_GROUP", &[("groupId", &id.to_string())]).await?;
    changed(ctx);
    if groups(ctx, agent).await?.iter().any(|g| g.id == id) { return Err(lost("the group is still there")) }
    // Nothing points at the number of a group: a new one of the same name is the same.
    Ok(json!({ "id": id, "name": old.name, "removed": true, "undo": [{ "op": "intercom_group_save", "args": { "name": old.name, "in_turn": old.in_turn, "members": old.members } }] }))
}

/// `intercom_device_save`: a device of another maker, without `id` a new one.
pub async fn device_save(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = agent(ctx).await?;
    let there = others(ctx, agent).await?;
    let old = match args.opt_i64("id")? { Some(i) => Some(there.iter().find(|o| o.id == i).cloned().ok_or_else(|| AreaError::not_found(format!("There is no intercom device {i}.")))?), None => None };
    if old.as_ref().is_some_and(|o| o.phone) { return Err(AreaError::conflict("This phone signed in by itself. It can only be deleted here.")) }
    // -1: the agent gives the next number.
    let mut o = old.clone().unwrap_or(Other { id: -1, name: String::new(), address: String::new(), password: String::new(), email: String::new(), camera: (false, String::new(), 0, 0), door: true, phone: false, buttons: Default::default(), hidden: false });
    if old.is_none() || args.has("name") { o.name = named(args, "The device")?.to_string(); }
    if o.name.contains(['\'', '@', '!']) { return Err(AreaError::bad_request("The name cannot have ', @ or ! in it.")) }
    if there.iter().any(|x| x.id != o.id && x.name.eq_ignore_ascii_case(&o.name)) { return Err(AreaError::conflict(format!("There is already a device called \"{}\".", o.name))) }
    if old.is_none() || args.has("address") {
        o.address = args.str("address")?.trim().to_string();
        if !is_address(&o.address) { return Err(AreaError::bad_request("Write the address as user@192.168.1.20.")) }
        if there.iter().any(|x| x.id != o.id && x.address == o.address) { return Err(AreaError::conflict(format!("Another device already has the address {}.", o.address))) }
    }
    if let Some(p) = args.opt_str("password")? { o.password = p.to_string(); }
    if let Some(d) = args.opt_bool("door_station")? { o.door = d; }
    if let Some(h) = args.opt_bool("hidden")? { o.hidden = h; }
    for (k, n) in [("button_1", 0), ("button_2", 1)] { if let Some(t) = args.opt_str(k)? { o.buttons[n] = (!t.trim().is_empty(), t.trim().to_string()); } }
    if !o.door {
        if ["button_1", "button_2"].iter().any(|k| args.get(k).and_then(Value::as_str).is_some_and(|t| !t.trim().is_empty())) { return Err(AreaError::bad_request("Only a door station can have buttons.")) }
        o.buttons = Default::default();
    }
    if args.has("camera_id") {
        let c = args.opt_i64("camera_id")?.unwrap_or(0);
        o.camera = if c == 0 { (false, String::new(), 0, 0) } else {
            let items = ctx.items().await?;
            let d = items.of_type(item_type::DRIVER).into_iter().find(|d| d.children.iter().any(|p| p.id == c && driver_base(p.driver_file.as_deref().unwrap_or("")) == "camera")).ok_or_else(|| AreaError::not_found(format!("There is no camera {c}.")))?;
            (true, d.children.iter().find(|p| p.id == c).map(|p| p.name.clone()).unwrap_or_default(), d.id, c)
        };
    }
    let params = o.params();
    let params: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
    send(ctx, agent, if old.is_some() { "EDIT_EXDEVICE" } else { "ADD_EXDEVICE" }, &params).await?;
    changed(ctx);
    let kept = others(ctx, agent).await?.into_iter().find(|k| if old.is_some() { k.id == o.id } else { k.name == o.name && !there.iter().any(|t| t.id == k.id) }).ok_or_else(|| lost("the device is not in the list"))?;
    if old.is_none() { o.id = kept.id; }
    let names = Names::load(ctx).await?;
    if kept != o { return Err(lost("the device was kept differently").with_detail(kept.json(&names))) }
    let mut v = o.json(&names);
    v["no_undo"] = json!("the old password cannot be read");
    v["undo"] = match old {
        None => json!([{ "op": "intercom_device_remove", "args": { "id": o.id } }]),
        // The old password is not told to anybody, so it cannot be put back.
        Some(p) if p.password != o.password => json!([]),
        Some(p) => { let mut a = p.json(&names); for k in ["has_password", "phone", "camera"] { a.as_object_mut().unwrap().remove(k); } if !p.camera.0 { a["camera_id"] = json!(0) } json!([{ "op": "intercom_device_save", "args": a }]) }
    };
    Ok(v)
}
pub async fn device_remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = agent(ctx).await?;
    let old = others(ctx, agent).await?.into_iter().find(|o| o.id == id).ok_or_else(|| AreaError::not_found(format!("There is no intercom device {id}.")))?;
    send(ctx, agent, "REMOVE_EXDEVICE", &[("deviceId", &id.to_string())]).await?;
    changed(ctx);
    if others(ctx, agent).await?.iter().any(|o| o.id == id) { return Err(lost("the device is still there")) }
    Ok(json!({ "id": id, "name": old.name, "removed": true }))
}

fn event_names(r: &Element) -> Vec<String> {
    r.iter("events").next().map(|e| e.children.iter().map(|c| c.child_text("name").or(c.attr("name")).unwrap_or(&c.text).trim().to_string()).filter(|n| !n.is_empty()).collect()).unwrap_or_default()
}
/// The number of an event of the communication server: that of its script on the agent.
pub(crate) async fn event_number(ctx: &Ctx, agent: i64, name: &str) -> AreaResult<i64> {
    let r = send(ctx, agent, "GET_COMMSERVER_EVENTS", &[]).await?;
    number_of(&r, name).ok_or_else(|| AreaError::not_found(format!("There is no event \"{name}\".")))
}
fn number_of(r: &Element, name: &str) -> Option<i64> { r.iter("event").find(|e| e.child_text("name").or(e.attr("name")).is_some_and(|n| n.trim() == name)).and_then(|e| child_i64(e, "id")) }
/// Add (`name`), rename (`name` and `new_name`) or remove (`remove: true`) an event of the communication server.
pub async fn server_event(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = named(args, "The event")?;
    let agent = agent(ctx).await?;
    let list = event_names(&send(ctx, agent, "GET_COMMSERVER_EVENTS", &[]).await?);
    let has = |l: &[String], n: &str| l.iter().any(|e| e == n);
    let (want, undo): ((String, bool), Value) = if args.bool_or("remove", false)? {
        if !has(&list, name) { return Err(AreaError::not_found(format!("There is no event \"{name}\"."))) }
        send(ctx, agent, "REMOVE_COMMSERVER_EVENT", &[("name", name)]).await?;
        ((name.into(), false), json!([]))
    } else if let Some(new) = args.opt_str("new_name")?.map(str::trim).filter(|n| !n.is_empty()) {
        if has(&list, new) { return Err(AreaError::conflict(format!("There is already an event \"{new}\"."))) }
        send(ctx, agent, "EDIT_COMMSERVER_EVENT", &[("original", name), ("name", new)]).await?;
        ((new.into(), true), json!([{ "op": "server_event", "args": { "name": new, "new_name": name } }]))
    } else {
        if has(&list, name) { return Err(AreaError::conflict(format!("There is already an event \"{name}\"."))) }
        send(ctx, agent, "ADD_COMMSERVER_EVENT", &[("name", name)]).await?;
        ((name.into(), true), json!([{ "op": "server_event", "args": { "name": name, "remove": true } }]))
    };
    changed(ctx);
    let after = event_names(&send(ctx, agent, "GET_COMMSERVER_EVENTS", &[]).await?);
    if has(&after, &want.0) != want.1 { return Err(lost("the list of events did not change")) }
    Ok(json!({ "events": after, "undo": undo, "no_undo": "an event that is made again has another number, and its script goes by the number" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_server_event_is_found_by_its_name() {
        let r = Element::parse("<response><events><event><id>500001</id><name>Gate</name></event><event><id>500002</id><name>Lobby Door</name></event></events></response>").unwrap();
        assert_eq!((number_of(&r, "Lobby Door"), number_of(&r, "Lobby")), (Some(500_002), None));
    }

    #[test]
    fn an_address_is_a_user_at_a_number() {
        assert!(is_address("gate@192.168.1.20") && is_address("front_door-2@10.0.0.1"));
        for bad in ["gate", "@10.0.0.1", "gate@house", "gate@10.0.0", "gate@10.0.0.300", "the gate@10.0.0.1", "a@b@10.0.0.1"] { assert!(!is_address(bad), "{bad}"); }
    }
    #[test]
    fn a_device_survives_reading_and_writing_and_tells_no_password() {
        let e = Element::parse("<exdevice><deviceId>101001</deviceId><callerId>Gate</callerId><sipAOR>gate@10.0.0.9</sipAOR><password>hush</password><email/><useAltCamera>False</useAltCamera><altCameraName/><altCameraDevId>0</altCameraDevId><altCameraProxyId>0</altCameraProxyId><isDoorStation>True</isDoorStation><isMobileUser>False</isMobileUser><currentState>1</currentState><useCustomButton1>True</useCustomButton1><customButton1Label>Open</customButton1Label><useCustomButton2>False</useCustomButton2><customButton2Label/><excludeFromNav>False</excludeFromNav></exdevice>").unwrap();
        let o = Other::read(&e);
        assert_eq!((o.id, o.door, o.buttons[0].1.as_str(), o.camera.0), (101_001, true, "Open", false));
        let again = Element::parse(&format!("<exdevice>{}</exdevice>", o.params().iter().map(|(k, v)| format!("<{k}>{v}</{k}>")).collect::<String>())).unwrap();
        assert_eq!(Other::read(&again), o);
        assert!(!o.json(&Names::default()).to_string().contains("hush"));
    }
}
