//! The ops against a stand-in controller on 127.0.0.1 that keeps a small project: what is refused,
//! and that every way back really leads back. It proves the logic only. What a controller does with
//! a call is proven by `live.rs`.
use c4_area_system::{dispatch, OPS};
use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{json, AreaError, Ctx, CtxConfig, Target, Value};
use openssl::{asn1::Asn1Time, hash::MessageDigest, pkey::PKey, rsa::Rsa, ssl, x509::{X509NameBuilder, X509}};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
struct Item { id: i64, parent: i64, ty: i64, name: String, data: String, state: Vec<(String, String)> }
/// A button made without all of its values: the controller lists it, and does not remove it.
const HALF: &str = "<BINDING>False</BINDING>";
const LIGHTS: &str = "<device><deviceid>13</deviceid><order>1</order><hidden>0</hidden></device><device><deviceid>15</deviceid><order>2</order><hidden>1</hidden></device>";
#[derive(Default)]
/// `late`: calls that are done but answered after the program stopped waiting. `lost`: not done at all.
/// `told`: what a device only says when it is asked (item, tag, value).
/// `keys`: what the file of its keypads says they can do, when it is not the usual.
/// `links`: connections of the devices themselves, besides `bindings`: (consumer, its connection, provider, its connection).
struct House { /** Where a moved item really goes; 0: to the right place, but last. */ astray: Option<i64>, keys: Option<&'static str>, links: Vec<(i64, i64, i64, i64)>, told: Vec<(i64, &'static str, String)>, late: Vec<&'static str>, soon: Option<(i64, usize)>, lost: Vec<&'static str>, uuid: String, items: Vec<Item>, next: i64, bindings: String, calls: Vec<String> }
impl House {
    fn new(uuid: &str) -> House {
        let mut h = House { uuid: uuid.into(), next: 20, ..Default::default() };
        for (id, parent, ty, name) in [(1, 0, 1, "Example"), (2, 1, 2, "Home"), (3, 2, 3, "House"), (4, 3, 4, "Main"), (10, 4, 8, "Kitchen"), (11, 4, 8, "Den"), (12, 10, 6, "lamp"), (13, 12, 7, "Lamp"), (14, 10, 6, "fan"), (15, 14, 7, "Fan"), (16, 11, 6, "keys"), (17, 16, 7, "Keypad")] {
            h.items.push(Item { id, parent, ty, name: name.into(), data: match ty { 1 => "<city_name>Springfield</city_name><timezone>America/Denver</timezone><din_rail_c4_panel>False</din_rail_c4_panel><nominal_voltage>120</nominal_voltage><text_size>4</text_size><country_code>US</country_code><country_name>United States</country_name>".into(), 6 => format!("<config_data_file>{name}.c4i</config_data_file>"), _ if id == 17 => "<config_data_file>keypad_proxy.c4i</config_data_file>".into(), _ => String::new() }, state: if ty == 8 { vec![("MuteWhenPaused".into(), "0".into()), ("DefaultAudioVolume".into(), "20".into()), ("OrderedLightList".into(), LIGHTS.into())] } else { vec![] } });
        }
        h
    }
    fn xml(&self, i: &Item) -> String {
        let state: String = i.state.iter().map(|(k, v)| format!("<{k}>{v}</{k}>")).collect();
        let state = if state.is_empty() { state } else { format!("<state>{}</state>", format!("<roomstate>{state}</roomstate>").replace('<', "&lt;").replace('>', "&gt;")) };
        let kids: String = self.items.iter().filter(|k| k.parent == i.id).map(|k| self.xml(k)).collect();
        // Many files, one control: what the driver calls it comes with the item.
        let control = ["relaysingle", "contactsingle"].iter().find(|k| i.data.contains(&format!(">{k}_"))).map(|k| format!("<devicedata><control>control4_{k}</control></devicedata>")).unwrap_or_default()
            + if i.data.contains("camera_ip_http") { "<devicedata><control>camera_ip_http</control><capabilities><is_camera>True</is_camera></capabilities></devicedata>" }
            else if i.data.contains("keys.c4i") || i.data.contains("keypad_proxy") { self.keys.unwrap_or("<devicedata><config></config><capabilities><fully_customizable>True</fully_customizable><has_leds>True</has_leds><leds_have_color>True</leds_have_color><led_behavior>True</led_behavior><button_behavior>True</button_behavior><engravable>True</engravable></capabilities></devicedata>") } else { "" };
        format!("<item><id>{}</id><name>{}</name><type>{}</type><itemdata>{}</itemdata>{state}{control}<subitems>{kids}</subitems></item>", i.id, i.name, i.ty, i.data)
    }
    /// What a room says it shows in a menu, or hides. Like the real one: first what it stores, in that
    /// order; of the rest a light is shown in its own room and an experience button nowhere. A
    /// television stands only where it is connected, and there it is stored.
    fn menu(&self, room: i64, list: &str, hidden: bool) -> String {
        let of = |tag: &str, d: &str| d.split_once(&format!("<{tag}>")).and_then(|x| x.1.split_once("<")).and_then(|x| x.0.parse::<i64>().ok());
        let mut stored: Vec<(i64, i64, bool)> = self.items.iter().find(|i| i.id == room).into_iter().flat_map(|r| &r.state).filter(|s| s.0 == list).flat_map(|s| s.1.split("</device>")).filter_map(|d| Some((of("order", d)?, of("deviceid", d)?, of("hidden", d)? == 1))).collect();
        stored.sort();
        let file = |id: i64| self.items.iter().find(|i| i.id == id).and_then(|i| self.items.iter().find(|p| p.id == i.parent)).map(|p| (p.data.replace("<config_data_file>", "").replace("</config_data_file>", ""), p.parent));
        let mut all: Vec<(i64, bool)> = Vec::new();
        for i in self.items.iter().filter(|i| i.ty == 7) {
            let Some((file, own)) = file(i.id) else { continue };
            let is = stored.iter().find(|s| s.1 == i.id).map(|s| s.2);
            let kept = match (file.as_str(), list) {
                ("lamp.c4i" | "fan.c4i", "OrderedLightList") => Some(is.unwrap_or(own != room)),
                ("uibutton_hdmi.c4z", "OrderedWatchList" | "OrderedListenList" | "OrderedComfortList" | "OrderedSecurityList") => Some(is.unwrap_or(true)),
                ("tv.c4i", "OrderedWatchList") => is,
                _ => None,
            };
            all.extend(kept.map(|h| (i.id, h)));
        }
        all.sort_by_key(|a| stored.iter().position(|s| s.1 == a.0).unwrap_or(usize::MAX));
        format!("<sources>{}</sources>", all.iter().filter(|a| a.1 == hidden).map(|a| format!("<source><id>{}</id><type>x</type></source>", a.0)).collect::<String>())
    }
    fn link((a, x, b, y): (i64, i64, i64, i64)) -> String { format!("<binding><type>5</type><name>Cable</name><deviceid>{a}</deviceid><bindingid>{x}</bindingid><provider>0</provider><isbound>1</isbound><bindingclasses><bindingclass><class>RF_CABLE</class><rank>0</rank><autobind>0</autobind></bindingclass></bindingclasses><boundprovider><bound><deviceid>{b}</deviceid><bindingid>{y}</bindingid></bound></boundprovider></binding>") }
    fn add(&mut self, parent: i64, ty: i64, name: &str, data: &str) -> i64 { self.next += 1; self.items.push(Item { id: self.next, parent, ty, name: name.into(), data: data.into(), state: vec![] }); self.next }
    fn answer(&mut self, text: &str) -> String {
        let e = Element::parse(text.trim_end_matches('\0')).unwrap();
        let method = e.attr("name").unwrap_or("").to_string();
        let p = |n: &str| e.iter("param").find(|p| p.attr("name") == Some(n));
        let num = |n: &str| p(n).and_then(|p| p.text_content().trim().parse::<i64>().ok()).unwrap_or(-1);
        let txt = |n: &str| p(n).map(|p| p.text_content()).unwrap_or_default();
        let id = num("iditem");
        self.calls.push(method.clone());
        if self.lost.contains(&method.as_str()) { return format!("<c4soap name=\"{method}\" result=\"1\"></c4soap>\0") }
        // A controller that puts what is moved somewhere else than asked: into the other room, or at the end.
        if let (Some(astray), "MoveItem") = (self.astray, method.as_str()) { let i = self.items.iter().position(|i| i.id == id).unwrap(); let mut m = self.items.remove(i); m.parent = if astray == 0 { num("idparent") } else { astray }; self.items.push(m); return "<c4soap name=\"MoveItem\" result=\"1\"><success/></c4soap>\0".into() }
        let body = match method.as_str() {
            // Like the real one: with 512 in the filter what is stored is left out.
            "GetItems" => { match self.soon { Some((room, 0)) => { self.soon = None; self.add(room, 7, "Cable TV", "<config_data_file>rf_cable.c4i</config_data_file>"); } Some((room, n)) => self.soon = Some((room, n - 1)), None => {} } let all = self.xml(&self.items[0]); let mut out = String::new(); let mut rest = all.as_str(); if num("filter") & 512 != 0 { while let Some((a, b)) = rest.split_once("<state>") { out.push_str(a); rest = b.split_once("</state>").unwrap().1 } } format!("<systemitems>{out}{rest}</systemitems>") }
            "GetMultipleItems" => { let ids: Vec<i64> = p("items").into_iter().flat_map(|p| p.iter("item").filter_map(|i| i.text.trim().parse().ok()).collect::<Vec<_>>()).collect(); format!("<items>{}</items>", self.items.iter().filter(|i| ids.contains(&i.id)).map(|i| self.xml(i)).collect::<String>()) }
            "GetItem" => self.items.iter().find(|i| i.id == id).map(|i| self.xml(i)).unwrap_or_default(),
            "GetDirectorInfo" => format!("<directorinfo><name>Example</name><uuid>{}</uuid><devId>0</devId></directorinfo>", self.uuid),
            "GetVersionInfo" => "<versions><version name=\"Director\" version=\"4.3.0\" buildtype=\"\" builddate=\"\" buildtime=\"\"/></versions>".into(),
            "GetBindings" => if self.links.is_empty() { self.bindings.clone() } else { format!("<bindings>{}</bindings>", self.links.iter().map(|l| Self::link(*l)).collect::<String>()) },
            "GetBindingsByDevice" => { let one = |t: i64, n: &str, b: i64, p: i64| format!("<binding><type>{t}</type><name>{n}</name><deviceid>{0}</deviceid><bindingid>{b}</bindingid><provider>{p}</provider></binding>", num("iddevice")); format!("<bindings>{}{}{}{}</bindings>", one(5, "HDMI 2", 1002, 0), one(5, "HDMI 1", 1001, 0), one(6, "Sound", 3000, 0), one(5, "Screen", 2000, 1) + &self.links.iter().filter(|l| l.0 == num("iddevice")).map(|l| Self::link(*l)).collect::<String>()) }
            "Upload" => format!("<currentstate>{}</currentstate>", self.xml(&self.items[0])),
            // A new room is connected to the thermostat of the house by the controller itself.
            "AddItem" => { let id = self.add(num("idparent"), num("type"), &txt("name"), ""); if num("type") == 8 { self.items.last_mut().unwrap().state = self.items.iter().find(|i| i.id == 11).unwrap().state.clone(); if self.bindings.is_empty() { self.bindings = format!("<bindings><binding><type>7</type><name>Temperature</name><deviceid>{id}</deviceid><bindingid>12</bindingid><provider>0</provider><bindingclasses><bindingclass><class>TEMPERATURE</class><rank>0</rank><autobind>1</autobind></bindingclass></bindingclasses><isbound>1</isbound><boundprovider><bound><deviceid>15</deviceid><bindingid>7000</bindingid></bound></boundprovider></binding></bindings>") } } id.to_string() }
            // What a driver file says, when the controller has it.
            "GetProjectC4i" => match txt("name").as_str() { "half.c4i" => "<devicedata><proxies><proxy>example_part</proxy></proxies></devicedata>".into(), "example_part.c4i" if self.links.len() == 9 => "<devicedata/>".into(), _ => String::new() },
            // Like the real one: it says that it could not, and leaves the driver item there.
            // Like a sealed 4.3.0: the part of a device is taken as a device, with nothing under it.
            "AddDevice" if txt("c4i_name") == "thermostatV2.c4i" => { let d = self.add(num("idparent"), 6, &txt("name"), "<config_data_file>thermostatV2.c4i</config_data_file>"); format!("<devices><protocol>{d}</protocol></devices>") }
            "AddDevice" if txt("c4i_name") == "half.c4i" => { self.add(num("idparent"), 6, &txt("name"), "<config_data_file>half.c4i</config_data_file>"); "<error>Unable to add device.</error>".into() }
            "AddDevice" => { let file = txt("c4i_name"); let d = self.add(num("idparent"), 6, &file, &format!("<config_data_file>{file}</config_data_file>")); let x = self.add(d, 7, &txt("name"), if file == "keys.c4i" { "<config_data_file>keypad_proxy.c4i</config_data_file>" } else { "" });
                // Like the real one: the first cable box brings "Cable TV" along, connected to it, and the next one is connected to the same.
                if file == "cable.c4i" { let tv = self.items.iter().find(|i| i.name == "Cable TV").map(|i| i.id); let tv = tv.unwrap_or_else(|| self.add(num("idparent"), 7, "Cable TV", "<config_data_file>rf_cable.c4i</config_data_file>")); self.links.push((x, 1000, tv, 2000)) }
                // A television brings it too, a moment after its add has answered.
                if file == "tv.c4i" && !self.items.iter().any(|i| i.name == "Cable TV") { self.soon = Some((num("idparent"), 3)) }
                format!("<devices><protocol>{d}</protocol><proxy>{x}</proxy></devices>") }
            "EditItemName" => { let n = txt("name"); self.items.iter_mut().find(|i| i.id == id).unwrap().name = n; "<success/>".into() }
            // Like the real one: the project looks for <itemdata> inside what it is sent, every other item takes it itself.
            // What is left out stays, except in the block of the project that starts with the DIN rail: there it becomes 0.
            "EditItemData" => {
                let root = p("data").and_then(|d| d.children.first()).cloned();
                let i = self.items.iter_mut().find(|i| i.id == id).unwrap();
                let new = root.and_then(|r| if i.ty == 1 { r.child("itemdata").cloned() } else { Some(r).filter(|r| r.name == "itemdata") });
                if let Some(new) = new {
                    let mut now = Element::parse(&format!("<d>{}</d>", i.data)).unwrap();
                    let block = new.child("din_rail_c4_panel").is_some();
                    for c in &mut now.children {
                        let inside = i.ty == 1 && ["din_rail_c4_panel", "nominal_voltage", "text_size"].contains(&c.name.as_str());
                        match new.child(&c.name) { Some(n) if !inside || block => *c = n.clone(), None if inside && block => c.text = "0".into(), _ => {} }
                    }
                    i.data = now.children.iter().map(|c| c.to_xml()).collect();
                }
                "<success/>".into()
            }
            // Where the house stands: each has a call of its own, and stands in the settings of the project.
            "SetLatitude" | "SetLongitude" | "SetZipcode" | "SetCountry" => {
                for e in e.iter("param").filter_map(|p| Some((p.attr("name")?.to_string(), p.text_content().trim().to_string()))) {
                    let mut now = Element::parse(&format!("<d>{}</d>", self.items[0].data)).unwrap();
                    match now.children.iter_mut().find(|c| c.name == e.0) { Some(c) => c.text = e.1, None => now.children.push(Element { text: e.1, ..Element::new(e.0) }) }
                    self.items[0].data = now.children.iter().map(|c| c.to_xml()).collect();
                }
                "<success/>".into()
            }
            "GetLatitude" | "GetLongitude" | "GetZipcode" | "GetCountry" => { let d = &self.items[0].data; if method == "GetCountry" { format!("<country>{d}</country>") } else { let t = method[3..].to_lowercase(); let v = Element::parse(&format!("<d>{d}</d>")).unwrap(); format!("<{t}>{}</{t}>", v.child_text(&t).unwrap_or("")) } }
            "RemoveItem" => { let mut gone = vec![id]; while let Some(g) = gone.pop() { gone.extend(self.items.iter().filter(|i| i.parent == g).map(|i| i.id)); self.items.retain(|i| i.id != g); self.links.retain(|l| l.0 != g && l.2 != g); if self.bindings.contains(&format!("<deviceid>{g}</deviceid>")) { self.bindings.clear() } } "<success/>".into() }
            "MoveItem" => { let at = self.items.iter().position(|i| i.id == id).unwrap(); let mut m = self.items.remove(at); m.parent = num("idparent"); let to = self.items.iter().position(|i| i.id == num("idbeforeitem")).unwrap_or(self.items.len()); self.items.insert(to, m); "<success/>".into() }
            "SendToDevice" => {
                let c = Element::parse(&txt("data")).ok().or_else(|| p("data").and_then(|d| d.iter("devicecommand").next().cloned())).unwrap();
                let list = |what: &str| ["Light", "Comfort", "Listen", "Security", "Watch"].iter().find(|l| l.to_uppercase() == what).map(|l| format!("Ordered{l}List"));
                let ordered = c.child_text("command").and_then(|c| c.strip_prefix("SET_")?.strip_suffix("_DEVICE_ORDER")).and_then(list);
                let set = match c.child_text("command").unwrap_or("") { _ if ordered.is_some() => ordered.as_deref().unwrap(), "SET_MUTE_WHEN_PAUSED" => "MuteWhenPaused", "SET_DEFAULT_AUDIO_VOLUME" => "DefaultAudioVolume", "SET_CLICK_RATE_UP" => "CLICK_RATE_UP", _ => "" };
                let v = match c.iter("devicedata").next().cloned().or_else(|| Element::parse(&c.iter("value").next()?.text_content()).ok()) { Some(d) => d.children.iter().map(|c| c.to_xml()).collect(), None => c.iter("value").next().map(|v| v.text_content().trim().to_string()).unwrap_or_default() };
                let to = num("iddevice");
                let said: Vec<(String, String)> = c.iter("param").map(|p| (p.child_text("name").unwrap_or("").to_string(), p.iter("value").next().map(|v| v.text_content().trim().to_string()).unwrap_or_default())).collect();
                let of = |n: &str| said.iter().find(|s| s.0 == n).map(|s| s.1.as_str());
                let key = |b: &str| format!("<BUTTON_ID>{b}</BUTTON_ID>");
                if let Some(i) = self.items.iter_mut().find(|i| i.id == to) { match c.child_text("command").unwrap_or("") {
                    "NEW_KEYPAD_BUTTON" => { let x = ["BUTTON_ID", "NAME", "ON_COLOR", "OFF_COLOR", "BUTTON_BEHAVIOR", "LED_BEHAVIOR", "SLOTS"].iter().map(|t| format!("<{t}>{}</{t}>", of(t).unwrap_or(""))).collect::<String>() + "<ENGRAVING></ENGRAVING><ORDER_BLANK_BUTTON>False</ORDER_BLANK_BUTTON>"; i.state.retain(|s| !(s.1.starts_with(&key(of("BUTTON_ID").unwrap())) && s.1.contains(HALF))); i.state.push(("KEYPAD_BUTTON_INFO".into(), x)) }
                    "KEYPAD_BUTTON_INFO" | "KEYPAD_BUTTON_COLOR" => if let Some(s) = i.state.iter_mut().find(|s| s.1.starts_with(&key(of("BUTTON_ID").unwrap()))) { for (k, v) in said.iter().filter(|s| s.0 != "BUTTON_ID") {
                        let (a, z) = (s.1.find(&format!("<{k}>")).unwrap() + k.len() + 2, s.1.find(&format!("</{k}>")).unwrap());
                        s.1.replace_range(a..z, v);
                    } },
                    "DELETE_KEYPAD_BUTTON" => i.state.retain(|s| !s.1.starts_with(&key(of("BUTTON_ID").unwrap())) || s.1.contains(HALF)),
                    "REMAP_BUTTONS" => for s in &mut i.state {
                        let e = Element::parse(&format!("<x>{}</x>", s.1)).unwrap();
                        let (b, slots) = (e.child_text("BUTTON_ID").unwrap(), e.child_text("SLOTS").unwrap());
                        s.1 = s.1.replace(&key(b), &key(of(&format!("NEW_INDEX_{b}")).unwrap())).replace(&format!("<SLOTS>{slots}<"), &format!("<SLOTS>{}<", if of(&format!("SLOTS_{b}")) == Some("0.5") { "0" } else { of(&format!("SLOTS_{b}")).unwrap() }));
                    },
                    // An old camera ignores a pair that is not whole.
                    "SET_HOST_AND_PORT" if !of("Hostname").unwrap_or("").is_empty() => for (k, v) in [("hostname", "Hostname"), ("port", "Port")] { i.state.iter_mut().find(|s| s.0 == k).unwrap().1 = of(v).unwrap().into() },
                    "SET_BASIC_AUTH" if of("Username").is_some_and(|u| !u.is_empty()) && of("Password").is_some_and(|p| !p.is_empty()) => for (k, v) in [("basic_auth_username", "Username"), ("basic_auth_password", "Password")] { i.state.iter_mut().find(|s| s.0 == k).unwrap().1 = of(v).unwrap().into() },
                    "NO_BASIC_AUTH" => for s in i.state.iter_mut().filter(|s| s.0.starts_with("basic_auth")) { s.1.clear() },
                    _ => {}
                } }
                let command = c.child_text("command").unwrap_or("");
                if let Some(what) = command.strip_prefix("GET_").and_then(|c| c.strip_suffix("_DEVICES")) {
                    let hidden = of("hidden") == Some("1");
                    return format!("<c4soap name=\"{method}\" result=\"1\">{}</c4soap>\0", list(what).map_or("<sources/>".into(), |l| self.menu(to, &l, hidden)));
                }
                if command == "SYNC_DEVICE_ORDER_TO_OTHER_ROOMS" {
                    // What the room does not store it does not pass on.
                    let from = self.items.iter().find(|i| i.id == to).unwrap().state.clone();
                    let named = |k: &str| said.iter().filter(|s| s.0.starts_with(k)).map(|s| s.1.clone()).collect::<Vec<_>>();
                    for l in named("category").iter().filter_map(|c| from.iter().find(|s| list(&c.to_uppercase().trim_end_matches('S')).as_deref() == Some(&s.0))) {
                        for r in named("roomId") { let r = self.items.iter_mut().find(|i| i.id.to_string() == r).unwrap(); r.state.retain(|s| s.0 != l.0); r.state.push(l.clone()) }
                    }
                }
                if let Some(l) = &ordered { let r = self.items.iter_mut().find(|i| i.id == to).unwrap(); if !r.state.iter().any(|s| s.0 == *l) { r.state.push((l.clone(), String::new())) } }
                match command {
                    "QUERY_ALL" | "GET_SETUP" | "GET_STATE" => { let all: String = self.told.iter().filter(|t| t.0 == to).map(|t| format!("<{}>{}</{}>", t.1, t.2, t.1)).collect(); return format!("<c4soap name=\"{method}\" result=\"1\"><setup>{all}</setup></c4soap>\0") }
                    "GET_DEFAULT_INPUT" => { let v = self.told.iter().find(|t| t.0 == to).map_or("-1", |t| t.2.as_str()); return format!("<c4soap name=\"{method}\" result=\"1\"><defaultinput idbinding=\"{v}\"/></c4soap>\0") }
                    _ => {}
                }
                for (com, param, tag) in [("SET_RELAY_TYPE", "INVERT_RELAY", "relay_inverted"), ("SET_PULSE_TYPE", "PULSE_TYPE", "pulse_type"), ("SET_PULSE_LENGTH", "PULSE_LENGTH", "pulse_length"), ("SET_DEBOUNCETIME", "SETDEBOUNCE", "debounce"), ("SET_DEBOUNCETIME", "TIME", "debouncetime"), ("SET_DEFAULT_INPUT", "BINDING_ID", "defaultinput"), ("DESIGNATE_PRESET", "PRESET", "preset_speed"), ("SET_SCALE", "SCALE", "scale"), ("SET_REMOTE_DISARM_FLAG", "CAN_REMOTELY_DISARM", "allow_remote_disarming"), ("SET_DEFAULT_USER_CODE", "Code", "default_user_code")] {
                    if com == command { if let (Some(v), Some(t)) = (of(param), self.told.iter_mut().find(|t| t.0 == to && t.1 == tag)) { t.2 = v.to_string() } }
                }
                for (com, param, tag) in [("ENGRAVING", "NAME", "ENGRAVING"), ("BUTTON_FINISH", "FINISH", "FINISH"), ("FINISH", "ID", "FINISH"), ("TEXT_SIZE", "ID", "TEXT_SIZE"), ("ENGRAVING_ALIGNMENT", "ID", "ENGRAVING_ALIGNMENT"), ("SET_BACKLIGHT_COLOR", "COLOR", "BACKLIGHT_COLOR")] {
                    if com == command { if let (Some(v), Some(s)) = (of(param), self.items.iter_mut().find(|i| i.id == to).and_then(|i| i.state.iter_mut().find(|s| s.0 == tag))) { s.1 = v.to_string() } }
                }
                if command == "SET_HAS_EMERGENCY" { let tag = format!("has_{}", of("EMERGENCY_NAME").unwrap().to_lowercase()); if let Some(t) = self.told.iter_mut().find(|t| t.0 == to && t.1 == tag) { t.2 = of("HAS_IT").unwrap().to_string() } }
                if let Some(s) = self.items.iter_mut().find(|i| i.id == to).and_then(|i| i.state.iter_mut().find(|s| s.0 == set)) { s.1 = if set == "CLICK_RATE_UP" && v.parse::<i64>().is_ok_and(|v| v > 65000) { "65000".into() } else { v } }
                "<success/>".into()
            }
            _ => "<success/>".into(),
        };
        format!("<c4soap name=\"{method}\" result=\"1\">{body}</c4soap>\0")
    }
}

fn cert() -> (X509, PKey<openssl::pkey::Private>) {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut n = X509NameBuilder::new().unwrap();
    n.append_entry_by_text("CN", "example").unwrap();
    let n = n.build();
    let mut b = X509::builder().unwrap();
    b.set_version(2).unwrap();
    b.set_subject_name(&n).unwrap();
    b.set_issuer_name(&n).unwrap();
    b.set_pubkey(&key).unwrap();
    b.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
    b.set_not_after(&Asn1Time::days_from_now(2).unwrap()).unwrap();
    b.sign(&key, MessageDigest::sha256()).unwrap();
    (b.build(), key)
}
struct Bench { ctx: Ctx, house: Arc<Mutex<House>>, dir: std::path::PathBuf }
impl Drop for Bench { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
impl Bench {
    fn new(tag: &str) -> Bench {
        let (c, k) = cert();
        let mut b = ssl::SslAcceptor::mozilla_intermediate(ssl::SslMethod::tls_server()).unwrap();
        b.set_certificate(&c).unwrap();
        b.set_private_key(&k).unwrap();
        let tls = b.build();
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = door.local_addr().unwrap().port();
        let house = Arc::new(Mutex::new(House::new(tag)));
        let shared = house.clone();
        std::thread::spawn(move || for tcp in door.incoming().flatten() {
            let (house, Ok(mut s)) = (shared.clone(), tls.accept(tcp)) else { continue };
            std::thread::spawn(move || {
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
                while let Ok(n @ 1..) = s.read(&mut buf) {
                    frames.push(&buf[..n]);
                    while let Some(f) = frames.next_frame() { let a = house.lock().unwrap().answer(&String::from_utf8_lossy(&f)); let slow = { let mut h = house.lock().unwrap(); let m = h.calls.last().cloned().unwrap_or_default(); let n = h.late.len(); h.late.retain(|l| *l != m); h.late.len() < n }; if slow { std::thread::sleep(std::time::Duration::from_millis(15_500)) } if s.write_all(a.as_bytes()).is_err() { return } }
                }
            });
        });
        let dir = (if cfg!(windows) { std::env::temp_dir() } else { std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")) }).join(format!("system-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("c.pem"), c.to_pem().unwrap()).unwrap();
        std::fs::write(dir.join("k.pem"), k.private_key_to_pem_pkcs8().unwrap()).unwrap();
        let identity = Identity::new(dir.join("c.pem"), dir.join("k.pem"));
        let ctx = Ctx::new(CtxConfig { target: Some(Target { host: "127.0.0.1".into(), port, identity: identity.clone() }), default_identity: Some(identity), data_dir: dir.join("data"), ..CtxConfig::default() });
        Bench { ctx, house, dir }
    }
    async fn op(&self, op: &str, args: Value) -> Result<Value, AreaError> { Box::pin(dispatch(op, args, &self.ctx)).await }
    async fn ok(&self, op: &str, args: Value) -> Value { self.op(op, args).await.unwrap_or_else(|e| panic!("{op}: {}", e.message)) }
    /// Run the way back of an answer, as the undo history does.
    async fn back(&self, answer: &Value) -> Result<Value, AreaError> { let mut last = Value::Null; let all = answer["undo"].as_array().expect("a way back"); assert!(!all.is_empty(), "{answer}"); for c in all { last = self.op(c["op"].as_str().unwrap(), c["args"].clone()).await?; } Ok(last) }
    /// The whole project as one text.
    fn now(&self) -> String { let h = self.house.lock().unwrap(); h.xml(&h.items[0]) }
    fn has(&self, id: i64) -> bool { self.house.lock().unwrap().items.iter().any(|i| i.id == id) }
    fn calls(&self, name: &str) -> usize { self.house.lock().unwrap().calls.iter().filter(|c| *c == name).count() }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_change_can_be_taken_back() {
    let b = Bench::new("back");
    for (op, args) in [
        ("rename", json!({ "id": 10, "name": "Galley" })),
        ("move", json!({ "id": 13, "parent": 11 })),
        ("move", json!({ "id": 10, "parent": 4 })),
        ("move", json!({ "ids": [13, 15], "parent": 11 })),
        ("move", json!({ "id": 15, "parent": 10, "before": 13 })),
        ("set_room", json!({ "id": 10, "field": "mute_when_paused", "value": true })),
        ("set_many", json!({ "ids": [10, 11], "what": "room", "key": "default_audio_volume", "value": 35 })),
        ("set_project", json!({ "field": "city_name", "value": "Shelbyville" })),
        ("set_project", json!({ "field": "din_rail_c4_panel", "value": "true" })),
        ("set_project", json!({ "field": "nominal_voltage", "value": "230" })),
        ("set_project", json!({ "field": "text_size", "value": "Large, contemporary" })),
        ("show_in", json!({ "id": 15, "rooms": [10, 11], "hidden": false })),
        ("set_room_menu", json!({ "id": 10, "menu": "Lights", "devices": [{ "id": 15, "hidden": false }] })),
        ("add_location", json!({ "kind": "room", "parent": 4, "name": "Attic" })),
        ("add_device", json!({ "parent": 11, "driver": "lamp.c4i", "name": "Desk Lamp", "install": false })),
        ("copy", json!({ "ids": [10], "parent": 4 })),
        ("copy", json!({ "ids": [13, 15], "parent": 11 })),
    ] {
        let was = b.now();
        let v = b.ok(op, args.clone()).await;
        assert_ne!(b.now(), was, "{op} {args} changed nothing");
        b.back(&v).await.unwrap_or_else(|e| panic!("undo of {op} {args}: {}", e.message));
        assert_eq!(b.now(), was, "undo of {op} {args}");
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn undoing_an_add_never_takes_what_came_since() {
    let b = Bench::new("since");
    let room = b.ok("add_location", json!({ "kind": "room", "parent": 4, "name": "Attic" })).await;
    let id = room["id"].as_i64().unwrap();
    let lamp = b.ok("add_device", json!({ "parent": id, "driver": "lamp.c4i", "name": "Desk Lamp", "install": false })).await;
    let e = b.back(&room).await.unwrap_err();
    assert!(e.message.contains("\"Desk Lamp\" was put into it since"), "{}", e.message);
    assert!(b.has(id));
    // A connection made to it counts too.
    let (driver, row) = (lamp["deviceId"].as_i64().unwrap(), lamp["id"].as_i64().unwrap());
    b.house.lock().unwrap().bindings = format!("<bindings><binding><type>1</type><name>In</name><deviceid>{row}</deviceid><bindingid>5</bindingid><provider>0</provider><isbound>1</isbound><boundprovider><deviceid>13</deviceid><bindingid>7</bindingid><name>Out</name></boundprovider></binding></bindings>");
    let e = b.back(&lamp).await.unwrap_err();
    assert!(e.message.contains("connected or programmed since"), "{}", e.message);
    assert!(b.has(driver));
}
#[tokio::test(flavor = "multi_thread")]
async fn an_add_can_be_undone_and_done_again_any_number_of_times() {
    let b = Bench::new("redo");
    let was = b.now();
    let add = json!({ "kind": "room", "parent": 4, "name": "Attic" });
    let (one, two) = (b.ok("add_location", add.clone()).await, b.ok("add_location", add.clone()).await);
    for _ in 0..2 {
        // The history keeps the first way back; adding again gives other ids.
        b.back(&two).await.unwrap();
        b.back(&one).await.unwrap();
        assert_eq!(b.now(), was);
        b.ok("add_location", add.clone()).await;
        b.ok("add_location", add.clone()).await;
    }
    b.back(&two).await.unwrap();
    b.back(&one).await.unwrap();
    assert_eq!(b.now(), was);
}
/// What was removed and put back has another number. The steps before it in the history still name the first one.
#[tokio::test(flavor = "multi_thread")]
async fn an_earlier_step_still_works_after_a_removal_was_taken_back() {
    let b = Bench::new("renumbered");
    let was = b.now();
    let name = |id: &Value| b.house.lock().unwrap().items.iter().find(|i| Some(i.id) == id.as_i64()).map(|i| i.name.clone());
    let one = b.ok("add_location", json!({ "kind": "room", "parent": 4, "name": "Living Room" })).await;
    let two = b.ok("rename", json!({ "id": one["id"], "name": "Theater" })).await;
    let gone = b.ok("remove", json!({ "id": one["id"], "keep_copy": false })).await;
    let back = b.back(&gone).await.unwrap();
    let new = back["id"].clone();
    assert_ne!(new, one["id"]);
    // The step before the removal, by the number it knows.
    b.back(&two).await.unwrap();
    assert_eq!(name(&new).as_deref(), Some("Living Room"));
    // And the one before that: it takes the room away, and does not only say so.
    b.back(&one).await.unwrap();
    assert_eq!(b.now(), was);
}
#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_is_added_again_gets_its_name_again() {
    let b = Bench::new("renamed");
    let was = b.now();
    let add = json!({ "kind": "room", "parent": 4, "name": "Living Room" });
    let one = b.ok("add_location", add.clone()).await;
    let name = json!({ "id": one["id"], "name": "Theater" });
    let two = b.ok("rename", name.clone()).await;
    b.back(&two).await.unwrap();
    b.back(&one).await.unwrap();
    // Redo, twice: the room has another number now, and the second step names the first.
    let again = b.ok("add_location", add).await;
    let two = b.ok("rename", name).await;
    assert_eq!(two["id"], again["id"]);
    b.back(&two).await.unwrap();
    b.back(&one).await.unwrap();
    assert_eq!(b.now(), was);
}
/// The first cable box brings "Cable TV" along and is connected to it by the controller: undoing the
/// add takes both away, but not when the second box uses it.
#[tokio::test(flavor = "multi_thread")]
async fn what_came_with_a_device_goes_with_the_undo() {
    let b = Bench::new("cable");
    let was = b.now();
    let add = |name: &str| json!({ "parent": 10, "driver": "cable.c4i", "name": name });
    let tv = |b: &Bench| b.house.lock().unwrap().items.iter().filter(|i| i.name == "Cable TV").count();
    let one = b.ok("add_device", add("Box")).await;
    assert_eq!(tv(&b), 1);
    b.back(&one).await.unwrap();
    assert_eq!(b.now(), was);
    let (one, two) = (b.ok("add_device", add("Box")).await, b.ok("add_device", add("Other box")).await);
    b.back(&one).await.unwrap();
    assert_eq!((tv(&b), b.has(two["id"].as_i64().unwrap())), (1, true), "the other box still uses it");
    b.back(&two).await.unwrap();
    // A connection that somebody made keeps it.
    let one = b.ok("add_device", add("Box")).await;
    let id = one["id"].as_i64().unwrap();
    b.house.lock().unwrap().links.push((id, 1001, 13, 7));
    assert_eq!(b.back(&one).await.unwrap_err().code, "conflict");
    assert!(b.has(id));
}
/// The television of a room brings "Cable TV" along some moments later: a room that is put back has one, not two.
#[tokio::test(flavor = "multi_thread")]
async fn what_the_controller_makes_by_itself_is_not_made_twice() {
    let b = Bench::new("late-cable");
    // This one sends no notices. Such a controller is asked each time.
    b.ctx.director().await.unwrap().call("UnregisterEventListener", &[]).await.unwrap();
    let room = b.ok("add_location", json!({ "kind": "room", "parent": 4, "name": "Attic" })).await["id"].as_i64().unwrap();
    b.ok("add_device", json!({ "parent": room, "driver": "tv.c4i", "name": "TV" })).await;
    let tv = |b: &Bench| b.house.lock().unwrap().items.iter().filter(|i| i.name == "Cable TV").count();
    let comes = |b: &Bench| { let mut h = b.house.lock().unwrap(); while h.soon.is_some() { h.answer("<c4soap name=\"GetItems\"></c4soap>"); } };
    comes(&b);
    assert_eq!(tv(&b), 1);
    // A change of the project makes the program read it again.
    b.ok("rename", json!({ "id": room, "name": "Loft" })).await;
    let gone = b.ok("remove", json!({ "id": room })).await;
    assert_eq!(tv(&b), 0);
    b.back(&gone).await.unwrap();
    comes(&b);
    assert_eq!(tv(&b), 1);
}
#[tokio::test(flavor = "multi_thread")]
async fn a_half_made_device_does_not_stay() {
    let b = Bench::new("half");
    let was = b.now();
    let e = b.op("add_device", json!({ "parent": 10, "driver": "half.c4i", "name": "Dock" })).await.unwrap_err();
    assert_eq!(e.message, "The controller could not add half.c4i: Unable to add device. It does not have example_part.c4i, and neither does the library on this computer. Install the driver in Drivers, then add it again.");
    assert_eq!(b.now(), was);
    // Nothing is missing: some old drivers cannot be used by a new controller.
    b.house.lock().unwrap().links = vec![(0, 0, 0, 0); 9];
    let e = b.op("add_device", json!({ "parent": 10, "driver": "half.c4i", "name": "Dock" })).await.unwrap_err();
    assert_eq!(e.message, "The controller could not add half.c4i: Unable to add device. It has every file that this driver needs and still cannot use it. Nothing was added.");
    b.house.lock().unwrap().links = vec![];
    assert_eq!(b.now(), was);
}
#[tokio::test(flavor = "multi_thread")]
async fn undoing_an_add_that_is_gone_already_does_nothing() {
    let b = Bench::new("gone");
    let add = json!({ "kind": "room", "parent": 4, "name": "Attic" });
    let one = b.ok("add_location", add.clone()).await;
    b.ok("remove", json!({ "id": one["id"] })).await;
    // Someone else's room with the same name in the same place stays.
    let other = b.ok("add_location", add).await["id"].as_i64().unwrap();
    b.back(&one).await.unwrap();
    assert!(b.has(other));
}
#[tokio::test(flavor = "multi_thread")]
async fn a_copied_room_keeps_its_settings() {
    let b = Bench::new("twin");
    b.ok("set_room", json!({ "id": 10, "field": "default_audio_volume", "value": 35 })).await;
    let c = b.ok("copy", json!({ "id": 10, "parent": 4, "name": "Galley" })).await;
    assert_eq!(c["notes"], json!([]));
    let r = b.ok("item", json!({ "id": c["id"] })).await;
    assert_eq!((&r["name"], &r["room"]["default_audio_volume"], &r["counts"]["devices"]), (&json!("Galley"), &json!(35), &json!(2)));
}
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_saves_the_project_first() {
    let b = Bench::new("copy");
    let was = b.now();
    let v = b.ok("remove", json!({ "id": 13 })).await;
    let file = v["copy"].as_str().expect("where the copy is");
    let (saved, project) = (std::fs::read_to_string(file).unwrap(), was.as_str());
    assert!(saved.contains(project), "the project as it was before");
    assert!(!b.has(12) && !b.has(13));
    b.ok("remove", json!({ "id": 15, "keep_copy": false })).await;
    assert_eq!(b.calls("Upload"), 1);
    // Without a place to save it nothing is removed.
    let dir = std::path::Path::new(file).parent().unwrap().to_path_buf();
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, "in the way").unwrap();
    let e = b.op("remove", json!({ "id": 11 })).await.unwrap_err();
    assert!(e.message.starts_with("Nothing was removed"), "{}", e.message);
    assert!(b.has(11));
}
#[tokio::test(flavor = "multi_thread")]
async fn what_restarts_or_cannot_be_is_refused_before_anything_is_sent() {
    let b = Bench::new("refuse");
    let e = b.op("set_project", json!({ "field": "timezone", "value": "America/Chicago" })).await.unwrap_err();
    assert_eq!(e.code, "needs_confirmation");
    for (op, args) in [
        ("replace", json!({ "id": 15, "with": 15, "confirm": true })), ("replace", json!({ "id": 15, "confirm": true })), ("replace", json!({ "id": 15, "with": 2, "driver": "x.c4i", "confirm": true })), ("replace", json!({ "id": 10, "with": 15, "confirm": true })), ("replace_plan", json!({ "id": 15, "with": 10 })), ("replace", json!({ "id": 15, "driver": "x.c4i" })),
        ("set_project", json!({ "field": "nominal_voltage", "value": "12" })), ("remove", json!({ "id": 1 })), ("rename", json!({ "id": 10, "name": " " })), ("rename", json!({ "id": 999, "name": "X" })),
        ("move", json!({ "id": 10, "parent": 10 })), ("move", json!({ "id": 13, "parent": 4 })), ("copy", json!({ "ids": [10], "parent": 2 })), ("set_room", json!({ "id": 10, "field": "default_audio_volume", "value": 400 })),
    ] { assert!(b.op(op, args.clone()).await.is_err(), "{op} {args}"); }
    for write in ["EditItemData", "RemoveItem", "EditItemName", "MoveItem", "AddItem", "AddDevice", "SendToDevice", "SetTimeZone"] { assert_eq!(b.calls(write), 0, "{write} was sent"); }
}
/// The lighting defaults go to the controller together: what is left out it sets to nothing.
#[tokio::test(flavor = "multi_thread")]
async fn one_project_setting_leaves_the_others_alone() {
    let b = Bench::new("project");
    let was = b.ok("project", json!({})).await["data"].clone();
    for (field, value, reads) in [("din_rail_c4_panel", "true", "True"), ("city_name", "Shelbyville", "Shelbyville"), ("text_size", "3", "3")] {
        assert_eq!(b.ok("set_project", json!({ "field": field, "value": value })).await["value"], reads);
        let now = b.ok("project", json!({})).await["data"].clone();
        let other: Vec<&String> = was.as_object().unwrap().keys().filter(|k| !["din_rail_c4_panel", "city_name", "text_size"].contains(&k.as_str()) && now[*k] != was[*k]).collect();
        assert!(other.is_empty(), "{field} changed {other:?} too");
    }
    let e = b.op("set_project", json!({ "field": "text_size", "value": "9" })).await.unwrap_err();
    assert!(e.message.contains("Pick one of: Standard, Large"), "{}", e.message);
}
/// A new zip code moves the city and both numbers with it, and one way back covers all of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_house_moves_as_a_whole() {
    let b = Bench::new("place");
    b.ok("set_place", json!({ "postal": "80202", "lat": "39.7525", "lng": "-104.9995" })).await;
    let data = |v: Value| ["city_name", "zipcode", "latitude", "longitude", "country_code"].map(|f| v["data"][f].as_str().unwrap_or("").to_string()).join(" ");
    assert_eq!(data(b.ok("project", json!({})).await), "Springfield 80202 39.7525 -104.9995 US");
    let was = b.now();
    let v = b.ok("set_place", json!({ "city": "Tampa", "postal": "33602", "lat": 27.95, "lng": -82.46 })).await;
    assert_eq!((data(b.ok("project", json!({})).await), v["before"]["zipcode"].as_str(), v["undo"].as_array().unwrap().len()), ("Tampa 33602 27.95 -82.46 US".into(), Some("80202"), 4));
    b.back(&v).await.unwrap();
    assert_eq!(b.now(), was);
    // What is there already is not written again.
    let calls = b.calls("SetLatitude");
    assert_eq!(b.ok("set_place", json!({ "lat": "39.7525", "lng": "-104.9995" })).await["unchanged"], true);
    // One wrong part: nothing of it is written. The clock is no part of it: that restarts the controller.
    for wrong in [json!({ "city": "Tampa", "lat": 27.95 }), json!({ "city": "Tampa", "lat": 127.95, "lng": 2 }), json!({ "city": "Tampa", "country": "Nowhere" }), json!({}), json!({ "city": "Tampa", "timezone": "America/New_York" })] {
        assert!(b.op("set_place", wrong.clone()).await.is_err(), "{wrong}");
    }
    assert_eq!((b.now(), b.calls("SetLatitude"), b.calls("SetTimeZone")), (was.clone(), calls, 0));
    // The two numbers alone, as the older op takes them.
    let v = b.ok("set_project", json!({ "field": "position", "value": "40.5, -105" })).await;
    assert_eq!((&v["value"], &v["before"]), (&json!("40.5, -105"), &json!("39.7525, -104.9995")));
    b.back(&v).await.unwrap();
    assert_eq!(b.now(), was);
}
#[tokio::test(flavor = "multi_thread")]
async fn a_device_is_shown_in_the_rooms_that_list_it() {
    let b = Bench::new("shown");
    let hidden = |v: &Value| v["rooms"].as_array().unwrap().iter().map(|r| (r["id"].as_i64().unwrap(), r["hidden"] == true)).collect::<Vec<_>>();
    assert_eq!(hidden(&b.ok("shown_in", json!({ "id": 15 })).await), [(10, true), (11, true)]);
    b.ok("show_in", json!({ "id": 15, "rooms": [11], "hidden": false })).await;
    assert_eq!(hidden(&b.ok("shown_in", json!({ "id": 15 })).await), [(10, true), (11, false)]);
    let e = b.op("show_in", json!({ "id": 2, "rooms": [11], "hidden": false })).await.unwrap_err();
    assert!(e.message.contains("No room has this device"), "{}", e.message);
    let e = b.op("show_in", json!({ "id": 15, "rooms": [11], "hidden": false, "menu": "Watch" })).await.unwrap_err();
    assert!(e.message.contains("Watch menu of this room does not offer it"), "{}", e.message);
    // A new light stands in no stored list. Its room shows it all the same, and so does the program.
    let new = b.ok("add_device", json!({ "parent": 11, "driver": "lamp.c4i", "name": "Reading Lamp" })).await["id"].as_i64().unwrap();
    assert_eq!(hidden(&b.ok("shown_in", json!({ "id": new })).await), [(10, true), (11, false)]);
    let lights = |v: Value| v["menus"].as_array().unwrap().iter().find(|m| m["menu"] == "Lights").unwrap()["devices"].as_array().unwrap().iter().map(|d| format!("{}{}", d["name"].as_str().unwrap(), if d["hidden"] == true { " -" } else { "" })).collect::<Vec<_>>();
    assert_eq!(lights(b.ok("room_menus", json!({ "id": 11 })).await), ["Lamp", "Fan", "Reading Lamp"]);
    // To the top, and the menu of the kitchen like it: what was never stored goes along.
    b.ok("set_room_menu", json!({ "id": 11, "menu": "Lights", "devices": [{ "id": new }] })).await;
    assert_eq!(lights(b.ok("room_menus", json!({ "id": 11 })).await), ["Reading Lamp", "Lamp", "Fan"]);
    // Only the ones that are asked for.
    let few = b.ok("room_menus", json!({ "id": 11, "menus": ["Lights"] })).await;
    assert!(few["menus"].as_array().unwrap().len() == 1 && lights(few) == ["Reading Lamp", "Lamp", "Fan"]);
    let v = b.ok("copy_room_menus", json!({ "id": 11, "menus": ["Lights"], "rooms": [10] })).await;
    assert_eq!(lights(b.ok("room_menus", json!({ "id": 10 })).await), ["Reading Lamp", "Lamp", "Fan"]);
    b.back(&v).await.unwrap();
    assert_eq!(lights(b.ok("room_menus", json!({ "id": 10 })).await), ["Lamp", "Fan -", "Reading Lamp -"]);
    let other = b.ok("add_device", json!({ "parent": 11, "driver": "lamp.c4i", "name": "Floor Lamp" })).await["id"].as_i64().unwrap();
    b.ok("copy_room_menus", json!({ "id": 11, "menus": ["Lights"], "rooms": [10] })).await;
    assert_eq!(hidden(&b.ok("shown_in", json!({ "id": other })).await), [(10, false), (11, false)]);
    // Hidden where a new one is shown and shown where it is hidden: deleted and undone it stands there as before, in its place.
    b.ok("show_in", json!({ "id": other, "rooms": [11], "hidden": true })).await;
    let before = [lights(b.ok("room_menus", json!({ "id": 10 })).await), lights(b.ok("room_menus", json!({ "id": 11 })).await)];
    let v = b.ok("remove", json!({ "id": other, "keep_copy": false })).await;
    b.back(&v).await.unwrap();
    let after = [lights(b.ok("room_menus", json!({ "id": 10 })).await), lights(b.ok("room_menus", json!({ "id": 11 })).await)];
    assert_eq!(after, before);
    assert!(before[1].contains(&"Floor Lamp -".to_string()) && before[0].contains(&"Floor Lamp".to_string()));
}
/// An experience button is offered in four menus of every room. A television only where it is connected.
#[tokio::test(flavor = "multi_thread")]
async fn an_experience_button_goes_into_the_menu_that_is_named() {
    let b = Bench::new("button");
    let (id, tv) = {
        let mut h = b.house.lock().unwrap();
        let d = h.add(11, 6, "tv.c4i", "<config_data_file>tv.c4i</config_data_file>");
        let tv = h.add(d, 7, "TV", "<config_data_file>tv.c4i</config_data_file>");
        h.items.iter_mut().find(|i| i.id == 10).unwrap().state.push(("OrderedWatchList".into(), format!("<device><deviceid>{tv}</deviceid><order>1</order><hidden>0</hidden></device>")));
        let d = h.add(10, 6, "uibutton_hdmi.c4z", "<config_data_file>uibutton_hdmi.c4z</config_data_file>");
        (h.add(d, 7, "Game Console", "<config_data_file>uibutton.c4i</config_data_file>"), tv)
    };
    let was = b.ok("shown_in", json!({ "id": id })).await;
    assert_eq!((&was["menus"], was["rooms"].as_array().unwrap().len()), (&json!(["Comfort", "Listen", "Security", "Watch"]), 8));
    assert!(was["rooms"].as_array().unwrap().iter().all(|r| r["hidden"] == true));
    let now = |v: Value| v["rooms"].as_array().unwrap().iter().filter(|r| r["hidden"] == false).map(|r| format!("{} {}", r["name"].as_str().unwrap(), r["menu"].as_str().unwrap())).collect::<Vec<_>>();
    assert_eq!(now(b.ok("shown_in", json!({ "id": tv })).await), ["Kitchen Watch"], "it stands in the Den, and its picture is in the Kitchen");
    assert!(b.op("show_in", json!({ "id": tv, "rooms": [11], "hidden": false, "menu": "Watch" })).await.unwrap_err().message.contains("does not offer it"));
    let e = b.op("show_in", json!({ "id": id, "rooms": [10], "hidden": false })).await.unwrap_err();
    assert!(e.message.contains("Say in which menu: Comfort, Listen"), "{}", e.message);
    let v = b.ok("show_in", json!({ "id": id, "rooms": [10, 11], "hidden": false, "menu": "Watch" })).await;
    assert_eq!(now(b.ok("shown_in", json!({ "id": id })).await), ["Kitchen Watch", "Den Watch"]);
    assert_eq!(b.ok("room_menus", json!({ "id": 10 })).await["menus"].as_array().unwrap().iter().find(|m| m["menu"] == "Watch").unwrap()["visible"], 2, "what stood there still does");
    b.back(&v).await.unwrap();
    assert_eq!(now(b.ok("shown_in", json!({ "id": id })).await), [""; 0]);
    assert_eq!(b.ok("show_in", json!({ "id": id, "rooms": [11], "hidden": true, "menu": "Watch" })).await["unchanged"], true);
}
/// The program stops waiting after 15 seconds; a busy controller can do the thing all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_answer_is_not_a_failure() {
    let late = |tag, m: &'static str| { let b = Bench::new(tag); b.house.lock().unwrap().late = vec![m]; b };
    let (a, b, c, d) = (late("late-a", "AddItem"), late("late-b", "AddDevice"), late("late-c", "RemoveItem"), late("late-d", "AddItem"));
    d.house.lock().unwrap().lost = vec!["AddItem"];
    tokio::join!(
        async { let v = a.ok("add_location", json!({ "kind": "room", "parent": 4, "name": "Attic" })).await; assert!(a.has(v["id"].as_i64().unwrap())); assert_eq!(a.calls("AddItem"), 1); a.back(&v).await.unwrap(); },
        async { let v = b.ok("add_device", json!({ "parent": 11, "driver": "lamp.c4i", "name": "Desk Lamp" })).await; assert_eq!(v["name"], "Desk Lamp"); assert_eq!(b.calls("AddDevice"), 1); b.back(&v).await.unwrap(); },
        async { let v = c.ok("remove", json!({ "id": 13, "keep_copy": false })).await; assert_eq!(v["removed"], 2); assert!(!c.has(12)); },
        async { let e = d.op("add_location", json!({ "kind": "room", "parent": 4, "name": "Attic" })).await.unwrap_err(); assert!(e.code == "timeout" && e.message.contains("is not in the project"), "{}", e.message); },
    );
}
/// Six buttons in one go, and one step takes them off again. With some there it fills the free places.
#[tokio::test(flavor = "multi_thread")]
async fn a_keypad_gets_all_its_buttons_at_once() {
    let b = Bench::new("full");
    let look = |v: &Value| v["buttons"].as_array().unwrap().iter().map(|b| b["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let v = b.ok("add_button", json!({ "id": 17, "kind": "full" })).await;
    assert_eq!(look(&b.ok("item", json!({ "id": 17 })).await), ["Button 1", "Button 2", "Button 3", "Button 4", "Button 5", "Button 6"]);
    assert!(b.op("add_button", json!({ "id": 17, "kind": "full" })).await.unwrap_err().message.contains("All six positions"));
    b.back(&v).await.unwrap();
    assert!(look(&b.ok("item", json!({ "id": 17 })).await).is_empty());
    b.ok("add_button", json!({ "id": 17, "button": 2, "name": "Hall", "slots": 2 })).await;
    b.ok("add_button", json!({ "id": 17, "kind": "full" })).await;
    let mut all = look(&b.ok("item", json!({ "id": 17 })).await);
    all.sort();
    assert_eq!(all, ["Button 1", "Button 2", "Button 5", "Button 6", "Hall"]);
}
#[tokio::test(flavor = "multi_thread")]
async fn a_keypad_is_laid_out() {
    let b = Bench::new("keys");
    let look = |v: &Value| v["buttons"].as_array().unwrap().iter().map(|b| format!("{}+{} {}", b["button"], b["slots"], b["name"].as_str().unwrap())).collect::<Vec<_>>();
    assert_eq!(b.ok("item", json!({ "id": 17 })).await["can_add_buttons"], true);
    let mut undo = vec![];
    // The first button of a new keypad, one where it fits, and the pair at the bottom.
    for args in [json!({ "id": 17 }), json!({ "id": 17, "name": "Movie", "slots": 2 }), json!({ "id": 17, "kind": "up_down" })] { undo.push(b.ok("add_button", args).await); }
    let at = b.now();
    assert_eq!(look(&b.ok("item", json!({ "id": 17 })).await), ["0+1 Button 1", "1+2 Movie", "5+0 Up", "6+0 Down"]);
    for (args, why) in [(json!({ "id": 17, "slots": 3 }), "no room left"), (json!({ "id": 17, "button": 2 }), "Position 3 is taken"), (json!({ "id": 17, "button": 4, "slots": 2 }), "taken"), (json!({ "id": 17, "button": 6 }), "no room"), (json!({ "id": 17, "kind": "rocker" }), "remove the buttons first"), (json!({ "id": 17, "kind": "up_down" }), "has to be free"), (json!({ "id": 13 }), "keypad")] {
        let e = b.op("add_button", args.clone()).await.unwrap_err();
        assert!(e.message.contains(why), "{args}: {}", e.message);
    }
    // Two buttons change places; a third would stand on another.
    let v = b.ok("arrange_buttons", json!({ "id": 17, "buttons": [{ "button": 0, "to": 4 }, { "button": 1, "to": 0, "slots": 3 }] })).await;
    assert_eq!(look(&b.ok("item", json!({ "id": 17 })).await), ["4+1 Button 1", "0+3 Movie", "5+0 Up", "6+0 Down"]);
    for (args, why) in [(json!([{ "button": 4, "to": 2 }]), "taken"), (json!([{ "button": 5, "to": 3 }]), "stay in the last"), (json!([{ "button": 9, "to": 3 }]), "no button 9")] {
        let e = b.op("arrange_buttons", json!({ "id": 17, "buttons": args })).await.unwrap_err();
        assert!(e.message.contains(why), "{args}: {}", e.message);
    }
    b.back(&v).await.unwrap();
    assert_eq!(b.now(), at);
    // Every name onto its engraving at once.
    let v = b.ok("engrave_names", json!({ "id": 17 })).await;
    assert_eq!(v["engraved"], json!(["Button 1", "Movie"]));
    // Up and Down come with their arrows: there is nothing to engrave on them.
    assert_eq!(b.ok("item", json!({ "id": 17 })).await["buttons"].as_array().unwrap().iter().map(|b| b["engraving"].clone()).collect::<Vec<_>>(), [json!("Button 1"), json!("Movie"), Value::Null, Value::Null]);
    assert_eq!(b.ok("engrave_names", json!({ "id": 17 })).await["unchanged"], true);
    b.back(&v).await.unwrap();
    assert_eq!(b.now(), at);
    // A copy has the same buttons in the same places.
    let c = b.ok("copy", json!({ "id": 17, "parent": 10 })).await;
    assert_eq!(c["notes"], json!([]));
    assert_eq!(look(&b.ok("item", json!({ "id": c["id"] })).await), look(&b.ok("item", json!({ "id": 17 })).await));
    b.back(&c).await.unwrap();
    assert_eq!(b.now(), at);
    // Undoing an add leaves a button that was connected since.
    b.house.lock().unwrap().bindings = "<bindings><binding><type>1</type><name>Movie</name><deviceid>17</deviceid><bindingid>303</bindingid><provider>1</provider><isbound>1</isbound><boundconsumers><bound><deviceid>13</deviceid><bindingid>7</bindingid></bound></boundconsumers></binding></bindings>".into();
    assert!(b.back(&undo[1]).await.unwrap_err().message.contains("connected"));
    b.house.lock().unwrap().bindings = String::new();
    for v in undo.iter().rev() { b.back(v).await.unwrap(); }
    assert_eq!(look(&b.ok("item", json!({ "id": 17 })).await).len(), 0);
    // All of them at once, but only when that is said.
    for args in [json!({ "id": 17 }), json!({ "id": 17, "kind": "up_down" })] { b.ok("add_button", args).await; }
    assert!(b.op("remove_button", json!({ "id": 17 })).await.unwrap_err().message.contains("all: true"));
    assert_eq!(b.ok("remove_button", json!({ "id": 17, "all": true })).await["removed"].as_array().unwrap().len(), 3);
    assert_eq!(look(&b.ok("item", json!({ "id": 17 })).await).len(), 0);
    // One that another program made only half: it goes too.
    b.house.lock().unwrap().items.iter_mut().find(|i| i.id == 17).unwrap().state.push(("KEYPAD_BUTTON_INFO".into(), format!("<BUTTON_ID>2</BUTTON_ID><NAME>half</NAME><ON_COLOR></ON_COLOR><OFF_COLOR></OFF_COLOR><LED_BEHAVIOR>2</LED_BEHAVIOR><BUTTON_BEHAVIOR>3</BUTTON_BEHAVIOR><SLOTS>1</SLOTS>{HALF}")));
    assert_eq!(b.ok("remove_button", json!({ "id": 17, "button": 2 })).await["removed"]["name"], "half");
    assert_eq!(look(&b.ok("item", json!({ "id": 17 })).await).len(), 0);
    // An agent keeps its name: it would be dead after the next restart.
    b.house.lock().unwrap().items.iter_mut().find(|i| i.id == 17).unwrap().ty = 9;
    b.ctx.invalidate_items();
    assert!(b.op("rename", json!({ "id": 17, "name": "Other" })).await.unwrap_err().message.contains("keeps its name"));
}
/// The file for Control4: only what has something to engrave, with its place, and one key for Up and Down.
#[tokio::test(flavor = "multi_thread")]
async fn the_engraving_order_of_a_house() {
    let b = Bench::new("order");
    {
        let mut h = b.house.lock().unwrap();
        let of = |h: &mut House, id: i64, state: &[(&str, &str)]| h.items.iter_mut().find(|i| i.id == id).unwrap().state.extend(state.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        of(&mut h, 12, &[("DIMMING_MODE", "1"), ("BACKLIGHT_COLOR", "000000"), ("ENGRAVING", "Cans"), ("ENGRAVING_ALIGNMENT", "0"), ("TEXT_SIZE", "2"), ("FINISH", "4")]);
        of(&mut h, 17, &[("FINISH", "0"), ("ENGRAVING_ALIGNMENT", "0"), ("TEXT_SIZE", "0"), ("UP_DOWN_BEHAVIOR", "0")]);
        h.items.iter_mut().find(|i| i.id == 13).unwrap().data = "<config_data_file>light_v2.c4i</config_data_file>".into();
        h.items.iter_mut().find(|i| i.id == 12).unwrap().data = "<config_data_file>control4_lights_gen3.c4i</config_data_file>".into();
    }
    b.ok("add_button", json!({ "id": 17, "name": "Movie", "slots": 2 })).await;
    b.ok("add_button", json!({ "id": 17, "name": "Evening" })).await;
    b.ok("set_engraving", json!({ "texts": [{ "id": 17, "button": 0, "text": "Movie | Night" }] })).await;
    let v = b.ok("engraving_order", json!({})).await;
    let xml = v["xml"].as_str().unwrap();
    assert_eq!((&v["file"], &v["keypads"]), (&json!("Example Engraving Order.xml"), &json!(2)), "{xml}");
    assert_eq!(v["order"], json!([{ "sku": "C4-EBDR-C-BL", "count": 1 }, { "sku": "C4-EBD2H-WH", "count": 1 }]));
    for line in [
        "<project name=\"Example\" composerVersion=", "<keypad name=\"Lamp\" location=\"House &gt; Main &gt; Kitchen\" finish=\"Black\" buttonType=\"Contemporary\">", "slotType=\"6\" position=\"1\"", "<line1>Cans</line1>",
        "<keypad name=\"Keypad\" location=\"House &gt; Main &gt; Den\" finish=\"White\" buttonType=\"Traditional\">", "<button name=\"Movie\" slotType=\"2\" position=\"1\"", "<line1>Movie</line1>", "<line2>Night</line2>",
    ] { assert!(xml.contains(line), "{line}\n{xml}"); }
    assert!(!xml.contains("Evening"), "a key with nothing on it is not ordered");
    assert_eq!(v["mixed"].as_array().unwrap().iter().map(|m| m["what"].as_str().unwrap()).collect::<Vec<_>>(), ["Button styles", "Finishes"]);
    assert_eq!(b.ok("engraving_order", json!({ "id": 11 })).await["keypads"], 1);
}
/// Several lines of the information at once are one change, and one undo.
#[tokio::test(flavor = "multi_thread")]
async fn several_lines_of_the_information_are_one_change() {
    let b = Bench::new("lines");
    b.house.lock().unwrap().items[0].data += "<project_info></project_info>";
    let of = |v: &Value, f: &str| v["information"]["dealer"][f].as_str().unwrap_or("").to_string();
    let was = b.ok("project", json!({})).await;
    let v = b.ok("set_information", json!({ "tab": "dealer", "values": { "name": "Example Dealer", "phone": "555 0100" } })).await;
    let now = b.ok("project", json!({})).await;
    assert_eq!((of(&now, "name"), of(&now, "phone")), ("Example Dealer".into(), "555 0100".into()));
    b.back(&v).await.unwrap();
    let back = b.ok("project", json!({})).await;
    assert_eq!((of(&back, "name"), of(&back, "phone")), (of(&was, "name"), of(&was, "phone")));
    assert!(b.op("set_information", json!({ "tab": "dealer", "values": { "shoe_size": "9" } })).await.is_err());
}
/// What is engraved in the whole house: read in one go, written many at once, and the project's own
/// style and colours given to devices that are there already.
#[tokio::test(flavor = "multi_thread")]
async fn everything_engraved_at_once() {
    let b = Bench::new("plates");
    {
        let mut h = b.house.lock().unwrap();
        h.keys = Some("<devicedata><config></config><capabilities><fully_customizable>True</fully_customizable><has_leds>True</has_leds><leds_have_color>True</leds_have_color><led_behavior>True</led_behavior><button_behavior>True</button_behavior><engravable>True</engravable><custom_finishes>True</custom_finishes></capabilities></devicedata>");
        let of = |h: &mut House, id: i64, state: &[(&str, &str)]| h.items.iter_mut().find(|i| i.id == id).unwrap().state.extend(state.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        of(&mut h, 12, &[("DIMMING_MODE", "1"), ("BACKLIGHT_COLOR", "000000"), ("ENGRAVING", ""), ("ENGRAVING_ALIGNMENT", "0"), ("TEXT_SIZE", "0"), ("FINISH", "0")]);
        of(&mut h, 17, &[("FINISH", "0"), ("ENGRAVING_ALIGNMENT", "0"), ("TEXT_SIZE", "0"), ("UP_DOWN_BEHAVIOR", "0")]);
        h.items.iter_mut().find(|i| i.id == 13).unwrap().data = "<config_data_file>light_v2.c4i</config_data_file>".into();
        h.items[0].data = h.items[0].data.replace("<text_size>4</text_size>", "<text_size>1</text_size><text_alignment>2</text_alignment><keycap_finish>4</keycap_finish><top_on>ff8800</top_on><top_off>111111</top_off><backlight>223344</backlight>");
    }
    b.ok("add_button", json!({ "id": 17, "name": "Movie" })).await;
    let v = b.ok("item", json!({ "id": 17 })).await["buttons"][0].clone();
    assert_eq!((&v["on_color"], &v["off_color"]), (&json!("#ff8800"), &json!("#111111")), "a new button starts with the colours of the project");
    b.ok("add_button", json!({ "id": 17, "name": "Evening" })).await;
    let at = b.now();
    let v = b.ok("engraving", json!({})).await;
    let look = |v: &Value| v["devices"].as_array().unwrap().iter().map(|d| format!("{} {} in {}: {} {} {}", d["id"], d["name"].as_str().unwrap(), d["room"].as_str().unwrap(), d["style"]["FINISH"].as_str().unwrap(), d["style"]["TEXT_SIZE"].as_str().unwrap(), d["texts"].as_array().unwrap().iter().map(|t| format!("[{} {}]", t["button"], t["text"].as_str().unwrap())).collect::<String>())).collect::<Vec<_>>();
    assert_eq!(look(&v), ["13 Lamp in Kitchen: 0 0 [null ]", "17 Keypad in Den: 0 0 [0 ][1 ]"]);
    assert_eq!((&v["defaults"]["FINISH"], &v["colors"]["top_on"]), (&json!("4"), &json!("#ff8800")));
    assert_eq!(look(&b.ok("engraving", json!({ "id": 10 })).await), ["13 Lamp in Kitchen: 0 0 [null ]"]);
    // Texts for several devices; what cannot be is named, and does not stop the others.
    let v = b.ok("set_engraving", json!({ "texts": [{ "id": 13, "text": " Reading " }, { "id": 17, "button": 0, "text": "Movie" }, { "id": 17, "button": 9, "text": "Nowhere" }, { "id": 17, "button": 1, "text": "" }] })).await;
    assert_eq!((v["done"].as_array().unwrap().len(), v["failed"].as_array().unwrap().len(), &v["failed"][0]["name"], v["same"].as_array().unwrap().len()), (2, 1, &json!("Keypad"), 1), "{v}");
    assert_eq!(look(&b.ok("engraving", json!({})).await), ["13 Lamp in Kitchen: 0 0 [null Reading]", "17 Keypad in Den: 0 0 [0 Movie][1 ]"]);
    b.back(&v).await.unwrap();
    assert_eq!(b.now(), at);
    assert!(b.op("set_engraving", json!({ "texts": [{ "id": 17, "button": 9, "text": "Nowhere" }] })).await.is_err());
    assert!(b.op("set_engraving", json!({ "texts": [] })).await.is_err());
    // One finish for both, though each keeps it on a page of its own.
    let v = b.ok("set_many", json!({ "ids": [13, 17], "what": "setup", "key": "*.FINISH", "value": "2" })).await;
    assert_eq!(look(&b.ok("engraving", json!({})).await), ["13 Lamp in Kitchen: 2 0 [null ]", "17 Keypad in Den: 2 0 [0 ][1 ]"]);
    b.back(&v).await.unwrap();
    assert_eq!(b.now(), at);
    assert!(b.op("set_setup", json!({ "id": 15, "key": "*.FINISH", "value": "2" })).await.unwrap_err().message.contains("no setting \"Button Finish\""));
    // What the project gives to new ones. The first button has its colours already.
    b.ok("set_button", json!({ "id": 17, "button": 1, "field": "on_color", "value": "#0000ff" })).await;
    let at = b.now();
    let v = b.ok("apply_defaults", json!({ "ids": [13, 17], "what": ["style", "leds", "backlight"] })).await;
    assert_eq!(v["failed"], json!([]));
    assert_eq!(look(&b.ok("engraving", json!({})).await), ["13 Lamp in Kitchen: 4 1 [null ]", "17 Keypad in Den: 4 1 [0 ][1 ]"]);
    assert_eq!(b.ok("item", json!({ "id": 17 })).await["buttons"][1]["on_color"], "#ff8800");
    assert!(b.ok("item", json!({ "id": 13 })).await["setup"].as_array().unwrap().iter().any(|s| s["key"] == "dimmer.BACKLIGHT_COLOR" && s["value"] == "#223344"));
    let again = b.ok("apply_defaults", json!({ "ids": [13, 17], "what": ["style", "leds", "backlight"] })).await;
    assert_eq!((&again["done"], again["same"].as_array().unwrap().len()), (&json!([]), 2), "{again}");
    b.back(&v).await.unwrap();
    assert_eq!(b.now(), at);
    assert!(b.op("apply_defaults", json!({ "ids": [13], "what": ["name"] })).await.is_err());
    b.ok("remove_button", json!({ "id": 17, "all": true })).await;
    // Two lines, icons and the arrows of a Lux keypad, by the rules of Composer.
    b.house.lock().unwrap().keys = Some("<devicedata><config></config><capabilities><fully_customizable>True</fully_customizable><engravable>True</engravable><gen4_luxury>True</gen4_luxury></capabilities></devicedata>");
    for args in [json!({ "id": 17, "name": "Hall", "slots": 2 }), json!({ "id": 17, "kind": "up_down" })] { b.ok("add_button", args).await; }
    let at = b.now();
    let v = b.ok("item", json!({ "id": 17 })).await["buttons"].clone();
    assert_eq!(v.as_array().unwrap().iter().map(|b| (b["engraving"].as_str().unwrap(), b["engraving_takes"].as_str().unwrap())).collect::<Vec<_>>(), [("", "lines"), ("[icon 109]", "icon"), ("[icon 110]", "icon")]);
    let v = b.ok("set_engraving", json!({ "texts": [{ "id": 17, "button": 0, "text": "Hall | and stairs" }, { "id": 17, "button": 5, "text": "[icon 101]" }, { "id": 17, "button": 6, "text": "Down" }] })).await;
    assert_eq!((v["done"].as_array().unwrap().len(), &v["failed"][0]["why"]), (2, &json!("Up and Down take one icon and no text, like [icon 109] and [icon 110].")));
    assert!(b.now().contains("&lt;ENGRAVING&gt;Hall\nand stairs&lt;"), "the controller keeps a line break");
    b.back(&v).await.unwrap();
    assert_eq!(b.now(), at);
    for (text, why) in [("a <3 b", "\"<\" cannot be engraved"), ("a | b | c", "Two lines"), ("[icon 4] a | b", "one line only")] {
        assert!(b.op("set_button", json!({ "id": 17, "button": 0, "field": "engraving", "value": text })).await.unwrap_err().message.contains(why), "{text}");
    }
    assert_eq!(b.now(), at);
    // Names go onto the buttons that have room for them.
    let v = b.ok("engrave_names", json!({ "id": 17 })).await;
    assert_eq!((&v["engraved"], &v["kept"]), (&json!(["Hall"]), &json!(["Up", "Down"])));
    b.ok("remove_button", json!({ "id": 17, "all": true })).await;
    // A button and its text are one step, and a new name goes onto the key along with the old one.
    let at = b.now();
    let v = b.ok("add_button", json!({ "id": 17, "button": 1, "slots": 2, "name": "Night", "engraving": "Good | Night" })).await;
    let key = |b: &Value| (b["name"].clone(), b["engraving"].clone());
    assert_eq!(key(&b.ok("item", json!({ "id": 17 })).await["buttons"][0]), (json!("Night"), json!("Good | Night")));
    let one = b.now();
    let named = b.ok("set_button", json!({ "id": 17, "button": 1, "field": "name", "value": "Sleep", "engrave": true })).await;
    assert_eq!(key(&b.ok("item", json!({ "id": 17 })).await["buttons"][0]), (json!("Sleep"), json!("Sleep")));
    b.back(&named).await.unwrap();
    assert_eq!(b.now(), one);
    b.back(&v).await.unwrap();
    assert_eq!(b.now(), at);
    // A rocker: engraved on its upper half, ordered blank when it has no text, and its names stay.
    b.ok("add_button", json!({ "id": 17, "kind": "rocker" })).await;
    let at = b.now();
    let v = b.ok("item", json!({ "id": 17 })).await["buttons"].clone();
    assert_eq!((&v[0]["order_blank"], &v[0]["engraving"], &v[1]["order_blank"], &v[1]["engraving"]), (&json!(false), &json!(""), &Value::Null, &Value::Null));
    let set = |field: &str, value: Value| json!({ "id": 17, "button": 0, "field": field, "value": value });
    assert!(b.op("set_button", set("name", json!("Top"))).await.unwrap_err().message.contains("keep their names"));
    assert!(b.op("arrange_buttons", json!({ "id": 17, "buttons": [{ "button": 0, "to": 3 }, { "button": 3, "to": 0 }] })).await.unwrap_err().message.contains("takes the whole keypad"));
    let blank = b.ok("set_button", set("order_blank", json!(true))).await;
    let v = b.ok("set_button", set("engraving", json!("Fan"))).await;
    assert_eq!(b.ok("item", json!({ "id": 17 })).await["buttons"][0]["order_blank"], false, "an engraved one is not ordered blank");
    assert!(b.op("set_button", set("order_blank", json!(true))).await.unwrap_err().message.contains("has an engraving"));
    b.back(&v).await.unwrap();
    assert_eq!(b.ok("item", json!({ "id": 17 })).await["buttons"][0]["order_blank"], true);
    b.back(&blank).await.unwrap();
    assert_eq!(b.now(), at);
    // Its halves go together.
    b.ok("remove_button", json!({ "id": 17, "button": 3 })).await;
    assert!(b.ok("item", json!({ "id": 17 })).await["buttons"].as_array().unwrap().is_empty());
}
/// Many keypads have fixed keys, some without LEDs and some numbered from 1: nothing is offered that they cannot do.
#[tokio::test(flavor = "multi_thread")]
async fn a_keypad_with_fixed_keys_keeps_them() {
    let b = Bench::new("fixed");
    let key = |n: i64| format!("<BUTTON_ID>{n}</BUTTON_ID><NAME>Key {n}</NAME><ON_COLOR>0000ff</ON_COLOR><OFF_COLOR>000000</OFF_COLOR><LED_BEHAVIOR>0</LED_BEHAVIOR><BUTTON_BEHAVIOR>3</BUTTON_BEHAVIOR><SLOTS>1</SLOTS>");
    { let mut h = b.house.lock().unwrap(); h.keys = Some("<devicedata><config></config><capabilities><has_leds>True</has_leds><button_behavior>True</button_behavior></capabilities></devicedata>"); h.items.iter_mut().find(|i| i.id == 17).unwrap().state = (1..3).map(|n| ("KEYPAD_BUTTON_INFO".into(), key(n))).collect(); }
    let v = b.ok("item", json!({ "id": 17 })).await;
    assert_eq!(v["can_add_buttons"], false);
    assert_eq!((v["buttons"].as_array().unwrap().len(), &v["buttons"][0]["button"], &v["buttons"][0]["can"]), (2, &json!(1), &json!(["NAME", "BUTTON_BEHAVIOR"])));
    assert!(["on_color", "off_color", "led", "engraving"].iter().all(|f| v["buttons"][0][*f].is_null()), "{}", v["buttons"][0]);
    let at = b.now();
    for (op, args) in [("add_button", json!({ "id": 17 })), ("arrange_buttons", json!({ "id": 17, "buttons": [{ "button": 1, "to": 4 }] })), ("remove_button", json!({ "id": 17, "button": 1 }))] {
        assert!(b.op(op, args).await.unwrap_err().message.contains("fixed"), "{op}");
    }
    for field in ["on_color", "led", "engraving"] { assert_eq!(b.op("set_button", json!({ "id": 17, "button": 1, "field": field, "value": if field == "led" { json!(1) } else { json!("#00ff00") } })).await.unwrap_err().code, "unsupported"); }
    assert_eq!(b.now(), at);
    let v = b.ok("set_button", json!({ "id": 17, "button": 2, "field": "name", "value": "Goodnight" })).await;
    assert_ne!(b.now(), at);
    b.back(&v).await.unwrap();
    assert_eq!(b.now(), at);
}
/// Relays, sensors, TVs, fans, thermostats and security panels do not store their settings: they are asked.
#[tokio::test(flavor = "multi_thread")]
async fn devices_that_are_asked_for_their_settings() {
    let b = Bench::new("asked");
    {
        let mut h = b.house.lock().unwrap();
        for (id, file, told) in [
            (31, "relaysingle_gate_c4", vec![("current_state", "OPENED"), ("relay_inverted", "False"), ("pulse_type", "False"), ("pulse_length", "500")]),
            (33, "contactsingle_doorbell_c4", vec![("current_state", "CLOSED"), ("invertsensor", "False"), ("debounce", "False"), ("debouncetime", "250")]),
            (35, "tv", vec![("defaultinput", "1001")]),
            (43, "tv", vec![("defaultinput", "")]),
            (37, "fan", vec![("speeds_count", "3"), ("speed_names", "Low,Medium,High"), ("can_set_preset", "True"), ("preset_speed", "1")]),
            (39, "thermostatV2", vec![("can_change_scale", "True"), ("scale", "FAHRENHEIT"), ("can_lock_buttons", "False"), ("buttons_locked", "False")]),
            (41, "security", vec![("allow_remote_disarming", "False"), ("has_fire", "True"), ("default_user_code", "1111")]),
        ] {
            h.items.push(Item { id: id - 1, parent: 10, ty: 6, name: file.into(), data: "<config_data_file>some.c4i</config_data_file>".into(), state: vec![] });
            h.items.push(Item { id, parent: id - 1, ty: 7, name: format!("The {file}"), data: format!("<config_data_file>{file}.c4i</config_data_file>"), state: vec![] });
            h.told.extend(told.into_iter().map(|(t, v)| (id, t, v.to_string())));
        }
    }
    let told = |id: i64| b.house.lock().unwrap().told.iter().filter(|t| t.0 == id).map(|t| t.2.clone()).collect::<Vec<_>>().join(" ");
    let row = |v: &Value, key: &str| v["setup"].as_array().unwrap().iter().find(|r| r["key"] == key).cloned().unwrap_or(Value::Null);
    // The page shows what they say, with words.
    let relay = b.ok("item", json!({ "id": 31 })).await;
    assert_eq!((&row(&relay, "relay.current_state")["value"], &row(&relay, "relay.current_state")["kind"]), (&json!("Open"), &json!("read")));
    let tv = row(&b.ok("item", json!({ "id": 35 })).await, "tv.defaultinput@idbinding");
    assert_eq!((&tv["value"], &tv["choices"]), (&json!("1001"), &json!([{ "value": "0", "label": "None" }, { "value": "1001", "label": "HDMI 1" }, { "value": "1002", "label": "HDMI 2" }])));
    // One that never had a default input does not say so, and can get one.
    assert_eq!(row(&b.ok("item", json!({ "id": 43 })).await, "tv.defaultinput@idbinding")["value"], "0");
    let done = b.ok("set_setup", json!({ "id": 43, "key": "tv.defaultinput@idbinding", "value": "HDMI 1" })).await;
    assert_eq!(told(43), "1001");
    b.back(&done).await.unwrap();
    assert_eq!(told(43), "0");
    let fan = row(&b.ok("item", json!({ "id": 37 })).await, "fan.preset_speed");
    assert_eq!(fan["choices"][2], json!({ "value": "3", "label": "High" }));
    // What a device cannot do is not offered, and a code is never given out.
    let warm = b.ok("item", json!({ "id": 39 })).await;
    assert!(row(&warm, "thermostat.buttons_locked").is_null() && row(&warm, "thermostat.scale")["value"] == "FAHRENHEIT");
    assert!(b.op("set_setup", json!({ "id": 39, "key": "thermostat.buttons_locked", "value": true })).await.is_err());
    let alarm = b.ok("item", json!({ "id": 41 })).await;
    let leak = alarm.as_object().unwrap().iter().filter(|(_, v)| v.to_string().contains("1111")).collect::<Vec<_>>();
    assert!(leak.is_empty(), "{leak:?}");
    assert!(row(&alarm, "partition.default_user_code")["has_value"] == true);
    // Every one is written, read back and taken back.
    for (id, key, value, then) in [
        (31, "relay.relay_inverted", json!(true), "OPENED True False 500"),
        (31, "relay.pulse_type", json!("True"), "OPENED False True 500"),
        (31, "relay.pulse_length", json!(750), "OPENED False False 750"),
        // The two halves of one command: the other half keeps its value.
        (33, "contact.debounce", json!(true), "CLOSED False True 250"),
        (33, "contact.debouncetime", json!(90), "CLOSED False False 90"),
        (35, "tv.defaultinput@idbinding", json!("HDMI 2"), "1002"),
        (37, "fan.preset_speed", json!("High"), "3 Low,Medium,High True 3"),
        (39, "thermostat.scale", json!("Celsius"), "True CELSIUS False False"),
        (41, "partition.allow_remote_disarming", json!(true), "True True 1111"),
        (41, "partition.has_fire", json!(false), "False False 1111"),
    ] {
        let was = told(id);
        let done = b.ok("set_setup", json!({ "id": id, "key": key, "value": value })).await;
        assert_eq!(told(id), then, "{key}");
        b.back(&done).await.unwrap();
        assert_eq!(told(id), was, "{key} back");
    }
    assert!(b.op("set_setup", json!({ "id": 31, "key": "relay.current_state", "value": "CLOSED" })).await.is_err(), "it is only shown");
    assert!(b.op("set_setup", json!({ "id": 31, "key": "relay.pulse_length", "value": 5000 })).await.is_err(), "a second is the longest");
}

/// The first IP cameras take an address and a port, or a name and a password, only together.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_camera_takes_its_values_in_pairs() {
    let b = Bench::new("ipcam");
    b.house.lock().unwrap().items.push(Item { id: 30, parent: 10, ty: 7, name: "Porch".into(), data: "<config_data_file>camera_ip_http_axis_207W.c4i</config_data_file>".into(), state: [("basic_auth_username", ""), ("basic_auth_password", ""), ("uses_basic_auth", "False"), ("url", ""), ("refresh", "10"), ("hostname", ""), ("port", "80")].map(|(k, v)| (k.to_string(), v.to_string())).to_vec() });
    let set = |k: &str, v: Value| b.op("set_setup", json!({ "id": 30, "key": format!("ipcamera.{k}"), "value": v }));
    let is = |k: &str| b.house.lock().unwrap().items.iter().find(|i| i.id == 30).unwrap().state.iter().find(|s| s.0 == k).unwrap().1.clone();
    let keys = b.ok("item", json!({ "id": 30 })).await["setup"].as_array().unwrap().iter().map(|r| r["key"].as_str().unwrap().replace("ipcamera.", "")).collect::<Vec<_>>();
    assert_eq!(keys, ["hostname", "port", "basic_auth_username"]);
    assert_eq!(set("port", json!(8080)).await.unwrap_err().message, "Fill in \"Hostname / IP Address\" first. This device takes the two together.");
    set("hostname", json!("192.0.2.9")).await.unwrap();
    let v = set("port", json!(8080)).await.unwrap();
    assert_eq!((is("hostname").as_str(), is("port").as_str()), ("192.0.2.9", "8080"));
    b.back(&v).await.unwrap();
    assert_eq!(is("port"), "80");
    assert!(set("basic_auth_username", json!("viewer")).await.is_err(), "there is no password yet");
    let v = set("basic_auth_username", json!("viewer:example")).await.unwrap();
    assert_eq!((is("basic_auth_username").as_str(), is("basic_auth_password").as_str()), ("viewer", "example"));
    assert!(!v.to_string().contains("example") && !b.ok("item", json!({ "id": 30 })).await.to_string().contains("example"));
    // The name alone keeps the password, and can be taken back.
    let v = set("basic_auth_username", json!("guest")).await.unwrap();
    assert_eq!((is("basic_auth_username").as_str(), is("basic_auth_password").as_str()), ("guest", "example"));
    b.back(&v).await.unwrap();
    assert_eq!(is("basic_auth_username"), "viewer");
    let v = set("basic_auth_username", json!("")).await.unwrap();
    assert_eq!((is("basic_auth_username").as_str(), &v["undo"]), ("", &json!([])));
}

/// What a light stores itself still stands on its page beside what it is asked for, and its limits
/// come from its driver file.
#[tokio::test(flavor = "multi_thread")]
async fn a_light_has_its_rates() {
    let b = Bench::new("rates");
    {
        let mut h = b.house.lock().unwrap();
        let lamp = h.items.iter_mut().find(|i| i.id == 13).unwrap();
        lamp.data = "<config_data_file>light_v2.c4i</config_data_file>".into();
        lamp.state = [("MAX_ON_LEVEL", "100"), ("CLICK_RATE_UP", "250"), ("HOLD_RATE_UP", "5000")].map(|(k, v)| (k.to_string(), v.to_string())).to_vec();
        // What it says when it is asked: its limits, and its settings a second time.
        h.told = [("dimmer", "True"), ("CLICK_RATE_MIN", "250"), ("CLICK_RATE_MAX", "8.64e+07"), ("CLICK_RATE_UP", "1")].map(|(k, v)| (13, k, v.to_string())).to_vec();
    }
    let light = b.ok("item", json!({ "id": 13 })).await["light"].clone();
    assert_eq!(light, json!([
        { "key": "MAX_ON_LEVEL", "label": "Max On", "value": 100, "unit": "%", "min": 1, "max": 100 },
        { "key": "CLICK_RATE_UP", "label": "Click Rate Up", "value": 250, "unit": "ms", "min": 250, "max": 86_400_000 },
        { "key": "HOLD_RATE_UP", "label": "Hold Ramp Rate Up", "value": 5000, "unit": "ms", "min": 0, "max": 86_400_000 }]));
    let e = b.op("set_light", json!({ "id": 13, "field": "CLICK_RATE_UP", "value": 100 })).await.unwrap_err();
    assert_eq!(e.message, "Click Rate Up is from 250 to 86400000 ms on this light.");
    let v = b.ok("set_light", json!({ "id": 13, "field": "CLICK_RATE_UP", "value": 900 })).await;
    assert_eq!(b.ok("item", json!({ "id": 13 })).await["light"][1]["value"], 900);
    b.back(&v).await.unwrap();
    assert_eq!(b.ok("item", json!({ "id": 13 })).await["light"], light);
    // This one says it can do a day, and does 65 seconds: what it made of it is said, and can be undone.
    let v = b.ok("set_light", json!({ "id": 13, "field": "CLICK_RATE_UP", "value": 70_000 })).await;
    assert_eq!((&v["value"], &v["note"]), (&json!(65000), &json!("\"Click Rate Up\" is 65000 ms now: the device did not take 70000 ms.")));
    b.back(&v).await.unwrap();
    assert_eq!(b.ok("item", json!({ "id": 13 })).await["light"], light);
    assert!(b.op("set_light", json!({ "id": 13, "field": "ON_LEVEL", "value": 60 })).await.is_err(), "it has no presets");
}

#[test]
fn what_loses_something_says_so() {
    for op in OPS.iter().filter(|o| o.name.starts_with("remove")) { assert!(!op.destroys.is_empty(), "{}", op.name) }
}

/// #51: a floor that was moved into a room went to the building, and the answer was ok.
#[tokio::test(flavor = "multi_thread")]
async fn a_place_that_cannot_hold_it_is_refused_in_words() {
    let b = Bench::new("no-place");
    // A second floor with a room: nothing of the first one is above or below it.
    { let mut h = b.house.lock().unwrap(); let up = h.add(3, 4, "Upper", ""); h.add(up, 8, "Loft", ""); }
    let up = b.house.lock().unwrap().items.iter().find(|i| i.name == "Upper").unwrap().id;
    for (op, id, parent, said) in [("move", up, 10, "can only be moved to a building"), ("move", 10, 11, "can only be moved to a floor"), ("move", 10, 17, "can only be moved to a floor"), ("move", 3, 11, "cannot be moved into itself"), ("copy", up, 10, "can only be copied to a building"), ("copy", 10, 11, "can only be copied to a floor")] {
        let e = b.op(op, json!({ "ids": [id], "parent": parent })).await.unwrap_err();
        assert!(e.message.contains(said), "{op} {id} {parent}: {}", e.message);
    }
    let e = b.op("move", json!({ "id": 10, "parent": 11 })).await.unwrap_err();
    assert_eq!(e.message, "\"Kitchen\" can only be moved to a floor, and \"Den\" is not one. Nothing was moved.");
    assert_eq!((b.calls("MoveItem"), b.calls("AddItem")), (0, 0));
    // A device on a device goes into the room of that one, as in the tree.
    // Onto another device: into its room, and the answer says so.
    let v = b.ok("move", json!({ "id": 13, "parent": 17 })).await;
    assert!(v["parent"] == 11 && v["note"].as_str().is_some_and(|n| n.contains("a device goes into a room")), "{v}");
}
#[tokio::test(flavor = "multi_thread")]
async fn a_move_that_ends_elsewhere_is_never_ok() {
    let b = Bench::new("astray");
    b.ok("move", json!({ "id": 17, "parent": 10 })).await;
    // It lands in the right room, but not before the fan.
    b.house.lock().unwrap().astray = Some(0);
    let e = b.op("move", json!({ "id": 17, "parent": 10, "before": 13 })).await.unwrap_err();
    assert_eq!(e.code, "not_confirmed");
    assert!(e.message.contains("position"), "{}", e.message);
    // Another room than asked: the answer says which.
    b.house.lock().unwrap().astray = Some(11);
    let e = b.op("move", json!({ "ids": [15], "parent": 4 })).await.unwrap_err();
    assert_eq!(e.code, "bad_request");
    b.house.lock().unwrap().astray = Some(4);
    let e = b.op("move", json!({ "id": 15, "parent": 11 })).await.unwrap_err();
    assert!(e.code == "not_confirmed" && e.message.contains("\"Main\""), "{}", e.message);
    assert_eq!(e.detail.unwrap()["undo"][0]["args"]["parent"], 10);
}

/// #72: the part of a device, added as if it was one: it is added, and the answer says that nothing is behind it.
#[tokio::test(flavor = "multi_thread")]
async fn a_part_without_a_device_is_added_with_a_warning() {
    let b = Bench::new("part-only");
    let v = b.ok("add_device", json!({ "parent": 11, "driver": "thermostatV2.c4i", "name": "Stat" })).await;
    assert!(v["note"].as_str().unwrap().contains("no device behind it") && b.has(v["id"].as_i64().unwrap()), "{v}");
    assert!(b.ok("add_device", json!({ "parent": 11, "driver": "lamp.c4i", "name": "Lamp 2" })).await["note"].is_null());
}
