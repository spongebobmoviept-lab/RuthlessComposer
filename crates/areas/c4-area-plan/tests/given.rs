//! A plan loaded the whole way onto a stand-in for a virtual controller on 127.0.0.1: the project arrives, and then its drivers get
//! the properties of the plan. It proves the logic only; what a real driver does with a value is proven elsewhere.
#![cfg(target_os = "linux")]
use c4_ctx::c4_core::{xml::esc, Element, FrameBuffer, Identity};
use c4_ctx::{json, Ctx, CtxConfig, Target, Value};
use openssl::{asn1::Asn1Time, hash::MessageDigest, pkey::PKey, rsa::Rsa, ssl, x509::{X509NameBuilder, X509}};
use std::{collections::BTreeMap, io::{Read, Write}, sync::{Arc, Mutex}};

const EMPTY: &str = "<currentstate><systemitems><item><id>1</id><name>Old</name><type>1</type><itemdata><zipcode>80202</zipcode><latitude>39.7</latitude><longitude>-104.9</longitude><timezone>America/Denver</timezone></itemdata><subitems/></item></systemitems><bindings/></currentstate>";
struct House { project: String, props: BTreeMap<(i64, String), String>, sent: Vec<(i64, String, String)>, files: BTreeMap<&'static str, String>, downloads: usize, calls: Vec<String>, /** Another device stands where the plan means this one. */ other: bool }
impl House {
    fn whole(&self) -> Element { Element::parse(&self.project).unwrap() }
    fn answer(&mut self, text: &str) -> String {
        let call = Element::parse(text.trim_end_matches('\0')).unwrap();
        let method = call.attr("name").unwrap_or("").to_string();
        self.calls.push(method.clone());
        let p = |k: &str| call.find_all("param").into_iter().find(|p| p.attr("name") == Some(k)).cloned();
        let num = |k: &str| p(k).and_then(|p| p.text.trim().parse::<i64>().ok()).unwrap_or(0);
        let part = |k: &str| self.whole().child(k).map(|e| e.to_xml()).unwrap_or_default();
        let body = match method.as_str() {
            "GetDirectorInfo" => "<directorinfo><name>windows</name><uuid>u-9</uuid><devId>0</devId></directorinfo>".into(),
            "GetVersionInfo" => "<versions><version name=\"Director\" version=\"9.9.9\" buildtype=\"\" builddate=\"\" buildtime=\"\"/></versions>".into(),
            "GetItems" => part("systemitems"),
            "GetVariables" => part("variables"),
            "Upload" => self.project.clone(),
            "Download" => {
                let (a, b) = (text.find("<currentstate").unwrap(), text.find("</currentstate>").unwrap());
                self.project = text[a..b + 15].to_string();
                self.downloads += 1;
                String::new()
            }
            "GetItem" => {
                let id = num("iditem");
                let x = self.whole();
                let i = x.iter("item").find(|i| i.child_text("id") == Some(&id.to_string())).unwrap();
                let file = i.find_text("itemdata/config_data_file").unwrap_or("").to_string();
                let kept: String = self.props.iter().filter(|p| p.0.0 == id).map(|((_, n), v)| format!("<property><name>{}</name><value>{}</value></property>", esc(n), esc(v))).collect();
                let name = if self.other && file == "screen.c4i" { "Fridge" } else { i.child_text("name").unwrap() };
                format!("<systemitems><item><id>{id}</id><name>{name}</name><type>6</type><itemdata><config_data_file>{file}</config_data_file></itemdata><state>{}</state>{}</item></systemitems>",
                    esc(&format!("<lua_gen_persisting><properties>{kept}</properties></lua_gen_persisting>")), self.files.get(file.as_str()).cloned().unwrap_or("<devicedata/>".into()))
            }
            "SendToDevice" => {
                let c = p("data").and_then(|d| d.iter("devicecommand").next().cloned().or_else(|| Element::parse(&d.text).ok())).unwrap();
                let of = |k: &str| c.iter("param").find(|x| x.child_text("name") == Some(k)).and_then(|x| x.iter("static").next().map(|s| s.text.clone())).unwrap_or_default();
                if c.child_text("command") == Some("UPDATE_PROPERTY") {
                    let (id, name, value) = (num("iddevice"), of("Name"), of("Value"));
                    let before = self.sent.iter().filter(|s| s.0 == id && s.1 == name).count();
                    self.sent.push((id, name.clone(), value.clone()));
                    // One driver never takes it, one was not awake the first time, and one takes back what it was given when another comes.
                    match name.as_str() { n if n.starts_with("Stubborn") => {} "Sleepy" if before == 0 => {} _ => { self.props.insert((id, name.clone()), value); } }
                    if name == "Mode" { self.props.insert((id, "Follower".into()), "0".into()); }
                }
                "<devices><light/></devices>".into()
            }
            _ => String::new(),
        };
        format!("<c4soap name=\"{method}\" result=\"1\">{body}</c4soap>\0")
    }
}
fn stand_in(dir: &std::path::Path, files: BTreeMap<&'static str, String>) -> (Ctx, Arc<Mutex<House>>) {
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
    let c = b.build();
    let mut b = ssl::SslAcceptor::mozilla_intermediate(ssl::SslMethod::tls_server()).unwrap();
    b.set_certificate(&c).unwrap();
    b.set_private_key(&key).unwrap();
    let tls = b.build();
    let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    let house = Arc::new(Mutex::new(House { project: EMPTY.into(), props: BTreeMap::new(), sent: vec![], files, downloads: 0, calls: vec![], other: false }));
    let all = house.clone();
    std::thread::spawn(move || for tcp in door.incoming().flatten() {
        let (house, Ok(mut s)) = (all.clone(), tls.accept(tcp)) else { continue };
        std::thread::spawn(move || {
            let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
            while let Ok(n @ 1..) = s.read(&mut buf) {
                frames.push(&buf[..n]);
                while let Some(f) = frames.next_frame() { let a = house.lock().unwrap().answer(&String::from_utf8_lossy(&f)); if s.write_all(a.as_bytes()).is_err() { return } }
            }
        });
    });
    std::fs::write(dir.join("c.pem"), c.to_pem().unwrap()).unwrap();
    std::fs::write(dir.join("k.pem"), key.private_key_to_pem_pkcs8().unwrap()).unwrap();
    let identity = Identity::new(dir.join("c.pem"), dir.join("k.pem"));
    (Ctx::new(CtxConfig { target: Some(Target { host: "127.0.0.1".into(), port, identity: identity.clone() }), default_identity: Some(identity), data_dir: dir.join("data"), ..CtxConfig::default() }), house)
}
fn deep<F: std::future::Future<Output = ()> + Send + 'static>(f: F) {
    let run = move || tokio::runtime::Builder::new_multi_thread().thread_stack_size(16 << 20).enable_all().build().unwrap().block_on(f);
    std::thread::Builder::new().stack_size(16 << 20).spawn(run).unwrap().join().unwrap();
}

#[test]
fn a_load_gives_the_drivers_their_properties() {
    deep(async {
        let d = tempfile::tempdir().unwrap();
        std::env::set_var("HOME", d.path());
        alone(d.path());
        std::env::set_var("WINEPREFIX", d.path().join("wine"));
        std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
        // Where a virtual controller of this version keeps its driver files.
        std::fs::create_dir_all(d.path().join("wine/drive_c/users/person/AppData/Roaming/Control4/9.9.9/etc/c4i")).unwrap();
        std::fs::create_dir_all(d.path().join("data/lab")).unwrap();
        std::fs::write(d.path().join("data/lab/virtual-director.json"), "{\"version\":\"9.9.9\"}").unwrap();
        let prop = |name: &str, kind: &str, default: &str, more: &str| format!("<property><name>{name}</name><type>{kind}</type><default>{default}</default><readonly>false</readonly>{more}</property>");
        let props = [prop("Volume Step", "RANGED_INTEGER", "5", "<minimum>1</minimum><maximum>60</maximum>"), prop("Mode", "LIST", "Auto", "<items><item>Auto</item><item>Night</item></items>"), prop("Follower", "STRING", "", ""), prop("Stubborn", "STRING", "", ""), prop("Sleepy", "STRING", "", ""),
            prop("Note", "STRING", "", ""), prop("Follows", "DEVICE_SELECTOR", "", ""), prop("API Key", "STRING", "", ""), prop("Range", "RANGED_INTEGER", "5", "<minimum>1</minimum><maximum>60</maximum>"), prop("Same", "STRING", "", "")].concat() + &(1..=8).map(|n| prop(&format!("Stubborn {n}"), "STRING", "", "")).collect::<String>();
        let conn = |id: i64, takes: &str, class: &str| format!("<connections><connection><id>{id}</id><connectionname>Its device</connectionname><type>2</type><consumer>{takes}</consumer><classes><class><classname>{class}</classname></class></classes></connection></connections>");
        let screen = format!("<devicedata><name>Screen</name><proxy>tv</proxy><config><properties>{props}</properties></config>{}</devicedata>", conn(5001, "False", "TV"));
        let tv = format!("<devicedata><name>TV</name>{}</devicedata>", conn(5001, "True", "TV"));
        // A device with two parts, and a number and a text of its own.
        let pad = format!("<devicedata><name>Pad</name>{}</devicedata>", conn(5001, "True", "KEYPAD"));
        let two = conn(5001, "False", "TV").replace("</connections>", "") + &conn(5002, "False", "KEYPAD").replace("<connections>", "");
        let twin = format!("<devicedata><name>Twin</name><proxies><proxy proxybindingid=\"5001\" name=\"Screen\">tv</proxy><proxy proxybindingid=\"5002\" name=\"Intercom\">keypad_proxy</proxy></proxies><config><properties>{}{}</properties></config>{two}</devicedata>", prop("Chime Level", "RANGED_INTEGER", "5", "<minimum>1</minimum><maximum>60</maximum>"), prop("Greeting", "STRING", "", ""));
        let here = d.path().join("drivers");
        std::fs::create_dir(&here).unwrap();
        for (f, b) in [("screen.c4i", &screen), ("tv.c4i", &tv), ("twin.c4i", &twin), ("keypad_proxy.c4i", &pad), ("roomdevice.c4i", &"<devicedata><name>Room</name></devicedata>".to_string())] { std::fs::write(here.join(f), b).unwrap() }
        let (ctx, house) = stand_in(d.path(), BTreeMap::from([("screen.c4i", screen.clone()), ("twin.c4i", twin.clone())]));
        c4_area_drivers::library::folder_change(&ctx, here.to_str().unwrap(), true).await.unwrap();
        ctx.director().await.unwrap();
        let op = |op: &'static str, a: Value| { let ctx = ctx.clone(); async move { Box::pin(c4_area_plan::dispatch(op, a, &ctx)).await } };
        let tv = |name: &str, set: Value| json!({ "name": name, "room": "Den", "driver": "screen.c4i", "properties": set });
        let plan = json!({ "house": "Set House", "floors": [{ "name": "Main", "rooms": ["Den"] }], "devices": [
            tv("TV", json!({ "Volume Step": "7", "Follower": "on", "Mode": "Night", "Stubborn": "yes", "Sleepy": "awake", "Follows": { "device": "Den/Second" }, "API Key": "made-up-secret", "Note": "https://pat:made-up-secret@example.com/", "Range": "99", "Nope": "1" })),
            tv("Second", json!({ "Volume Step": "8" })), { "name": "Door", "room": "Den", "driver": "twin.c4i", "properties": { "Chime Level": "12", "Greeting": "Hello & welcome" } }, { "name": "Third", "room": "Den", "driver": "screen.c4i" }] });
        // The question comes first, and nothing goes out before it is answered.
        assert_eq!(op("load", json!({ "plan": plan })).await.unwrap_err().code, "needs_confirm");
        assert!(house.lock().unwrap().downloads == 0 && house.lock().unwrap().sent.is_empty());
        // They stay out when somebody says so.
        let v = op("load", json!({ "plan": plan, "target": "virtual", "confirm": true, "properties": false })).await.unwrap_or_else(|e| panic!("{} {:?}", e.message, e.detail));
        assert!(house.lock().unwrap().sent.is_empty() && v["properties"]["want"] == 0 && v["not_put_on_the_controller"].as_array().unwrap().len() == 3, "{v:#}");

        // The drivers got none of it: that is not "right", and who only asks for the status is told the same.
        assert_eq!((&v["right"], &v["compare"]["properties"]["want"], &v["compare"]["properties"]["right"]), (&json!(false), &json!(13), &json!(0)), "{v:#}");
        assert_eq!(op("load_status", json!({})).await.unwrap()["result"], v);

        let second = { let h = house.lock().unwrap(); let x = h.whole(); let id = x.iter("item").find(|i| i.child_text("name") == Some("Second") && i.child_text("type") == Some("6")).unwrap().child_text("id").unwrap().parse::<i64>().unwrap(); id };
        // One of them is so already.
        house.lock().unwrap().props.insert((second, "Volume Step".into()), "8".into());
        let v = op("load", json!({ "plan": plan, "target": "virtual", "confirm": true })).await.unwrap_or_else(|e| panic!("{} {:?}", e.message, e.detail));
        let (sent, props, text) = { let h = house.lock().unwrap(); (h.sent.clone(), h.props.clone(), h.project.clone()) };
        assert!(!text.contains("lua_gen_persisting"), "the project itself is the one that always went out");
        let got = &v["properties"];
        let names = |k: &str| { let mut l: Vec<String> = got[k].as_array().unwrap().iter().map(|r| format!("{} {}", r["device"].as_str().unwrap(), r["property"].as_str().unwrap())).collect(); l.sort(); l };
        assert_eq!((&got["want"], &got["given"], &got["already"]), (&json!(13), &json!(7), &json!(1)), "{got:#}");
        assert_eq!(names("refused"), ["Den/TV API Key", "Den/TV Nope", "Den/TV Note", "Den/TV Range", "Den/TV Stubborn"], "{got:#}");
        assert_eq!(names("changed_again"), ["Den/TV Follower"], "{got:#}");
        assert!(got["refused"].as_array().unwrap().iter().all(|r| !r["why"].as_str().unwrap().is_empty()) && v["right"] == false);
        assert_eq!((&v["compare"]["properties"]["want"], &v["compare"]["properties"]["right"]), (&json!(13), &json!(7)), "{v:#}");
        assert_eq!(op("load_status", json!({})).await.unwrap()["result"], v);
        // Many that are refused cost one look each and one wait together, not two whole waits each.
        let mut many = plan.clone();
        many["devices"][1]["properties"] = (1..=8).map(|n| (format!("Stubborn {n}"), json!("yes"))).collect::<serde_json::Map<_, _>>().into();
        many["devices"][0]["properties"] = json!({ "Volume Step": "9" });
        let began = std::time::Instant::now();
        let m = op("load", json!({ "plan": many, "target": "virtual", "confirm": true })).await.unwrap_or_else(|e| panic!("{} {:?}", e.message, e.detail));
        let took = began.elapsed().as_secs_f32();
        assert_eq!((m["properties"]["refused"].as_array().unwrap().len(), &m["right"]), (8, &json!(false)), "{:#}", m["properties"]);
        assert!(m["properties"]["refused"][0]["why"].as_str().unwrap().contains("may have refused the value"), "{:#}", m["properties"]);
        assert!(took < 20.0, "8 refused settings took {took} s");
        let v = op("load", json!({ "plan": plan, "target": "virtual", "confirm": true })).await.unwrap_or_else(|e| panic!("{} {:?}", e.message, e.detail));
        assert_eq!(v["properties"]["refused"].as_array().unwrap().len(), 5, "{v:#}");
        // The part of a device has no properties: they went to the device itself.
        let door = { let h = house.lock().unwrap(); let x = h.whole(); let id = x.iter("item").find(|i| i.find_text("itemdata/config_data_file") == Some("twin.c4i")).unwrap().child_text("id").unwrap().parse::<i64>().unwrap(); id };
        assert_eq!((props[&(door, "Chime Level".into())].as_str(), props[&(door, "Greeting".into())].as_str()), ("12", "Hello & welcome"));
        // The device it points at has the number it got in this project.
        let first = sent[0].0;
        assert_eq!((props[&(first, "Follows".into())].as_str(), props[&(first, "Volume Step".into())].as_str(), props[&(first, "Sleepy".into())].as_str()), (second.to_string().as_str(), "7", "awake"));
        assert!(sent.iter().all(|s| s.0 == first || s.0 == door) && !v.to_string().contains("made-up-secret") && !sent.iter().any(|s| s.2.contains("made-up-secret")), "{sent:?}");

        // A plan that is kept here: what was not set is kept with it, and the plan page reads it. No value is in it.
        op("keep", json!({ "name": "Set House", "plan": plan })).await.unwrap();
        let v = op("load", json!({ "name": "Set House", "target": "virtual", "confirm": true })).await.unwrap_or_else(|e| panic!("{} {:?}", e.message, e.detail));
        let kept = op("open", json!({ "name": "Set House" })).await.unwrap()["loaded"].clone();
        assert_eq!((&kept["right"], &kept["properties"], &kept["not_put_on_the_controller"]), (&json!(false), &v["properties"], &json!([])), "{kept:#}");
        assert!(kept["properties"]["refused"].as_array().unwrap().iter().any(|r| r["property"] == "Range" && r["why"] != "") && !kept.to_string().contains("made-up-secret"), "{kept:#}");
        // Asked later, the same is still not there, and one that somebody changed since is named.
        house.lock().unwrap().props.insert((door, "Greeting".into()), "Go away".into());
        let v = op("compare", json!({ "name": "Set House" })).await.unwrap();
        assert!(v["right"] == false && v["compare"]["properties"]["wrong"].as_array().unwrap().iter().any(|w| w == "Den/Door: Greeting") && v["by"].is_null(), "{v:#}");

        // Another device stands in its place by now: it gets nothing.
        { let mut h = house.lock().unwrap(); h.other = true; h.sent.clear(); }
        let v = op("load", json!({ "plan": plan, "target": "virtual", "confirm": true })).await.unwrap();
        assert!(house.lock().unwrap().sent.iter().all(|s| s.0 == door) && v["properties"]["refused"].as_array().unwrap().iter().any(|r| r["why"] == "the controller has another device in its place"), "{:#}", v["properties"]);
    })
}

/// A Composer that is installed on this computer (Windows) has drivers of its own, and the newest version wins: not in a test.
fn alone(d: &std::path::Path) { for k in ["ProgramFiles", "ProgramFiles(x86)"] { std::env::set_var(k, d) } }
