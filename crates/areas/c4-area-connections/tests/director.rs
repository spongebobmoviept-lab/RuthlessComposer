//! Every write of this area, end to end, against a throw-away Director on 127.0.0.1 (real
//! TLS and framing, certificates made on the spot, nothing leaves this machine).
//!
//! It keeps connections and addresses like the real one, and can be told to behave badly in
//! the way the real one does: accept a request and do nothing. What it cannot prove is
//! that the real Director takes the same parameter names; that needs the sealed controller.

use c4_area_connections::dispatch;
use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{json, AreaResult, Ctx, CtxConfig, Target, Value};
use openssl::asn1::Asn1Time;
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::ssl::{Ssl, SslContextBuilder, SslMethod, SslVerifyMode};
use openssl::x509::{X509NameBuilder, X509};
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn make_cert(cn: &str) -> (X509, PKey<Private>) {
    let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
    let mut name = X509NameBuilder::new().unwrap();
    name.append_entry_by_text("CN", cn).unwrap();
    let name = name.build();
    let mut b = X509::builder().unwrap();
    b.set_version(2).unwrap();
    b.set_subject_name(&name).unwrap();
    b.set_issuer_name(&name).unwrap();
    b.set_pubkey(&key).unwrap();
    b.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
    b.set_not_after(&Asn1Time::days_from_now(2).unwrap()).unwrap();
    b.sign(&key, MessageDigest::sha256()).unwrap();
    (b.build(), key)
}

/// device, point, name, type, output, classes, port group
type Port = (i64, i64, &'static str, i64, bool, &'static [&'static str], &'static str);
const PORTS: &[Port] = &[
    (10, 1, "Serial 1", 1, true, &["RS_232"], "Port1"),
    (10, 3, "IR Out 1", 1, true, &["IR_OUT"], "Port1"),
    (10, 4, "IR Out 2", 1, true, &["IR_OUT"], ""),
    (20, 1, "Serial", 1, false, &["RS_232"], ""),
    (21, 5, "HDMI 1", 5, false, &["HDMI", "COMPONENT"], ""),
    (20, 2, "IR In", 1, false, &["IR_OUT"], ""),
    (30, 1, "HDMI Out", 5, true, &["HDMI", "COMPONENT"], ""),
    (30, 2, "IR In", 1, false, &["IR_OUT"], ""),
    (31, 1, "HDMI Out", 5, true, &["HDMI"], ""),
];
const ITEMS: &str = "<systemitems><item><id>1</id><name>Example Project</name><type>1</type><subitems>\
<item><id>8</id><name>Example Room</name><type>8</type><subitems>\
<item><id>10</id><name>Controller</name><type>6</type></item>\
<item><id>20</id><name>Example TV-55</name><type>6</type><subitems><item><id>21</id><name>Television</name><type>7</type></item></subitems></item>\
<item><id>30</id><name>Player</name><type>6</type></item><item><id>31</id><name>Streamer</name><type>6</type></item>\
</subitems></item></subitems></item></systemitems>";

struct House {
    ports: Vec<Port>,
    items: String,
    found: &'static str,
    links: &'static str,
    /// output device, output point, input device, input point, class
    joined: Vec<(i64, i64, i64, i64, String)>,
    /// device, point, type, address, search type
    net: Vec<(i64, i64, i64, String, String)>,
    /// Accept these calls and do nothing.
    deaf: Vec<&'static str>,
    /// Refuse these calls.
    refuse: Vec<&'static str>,
    /// Every call that changes something.
    writes: Vec<String>,
    /// `binding_info` of a point, for the points of a lighting panel: (watts, circuit).
    loads: Vec<(i64, i64, i64, Option<i64>)>,
    /// What the Director says of its own accord after an answer.
    says: Vec<String>,
    /// The buttons of the keypad, item 40: LED behavior and color when on.
    leds: Vec<(i64, String)>,
}

impl Default for House {
    fn default() -> House {
        House { ports: PORTS.to_vec(), items: ITEMS.into(), found: "", links: "", joined: vec![], net: vec![], deaf: vec![], refuse: vec![], writes: vec![], loads: vec![], says: vec![], leds: vec![] }
    }
}

impl House {
    fn points(&self, only: impl Fn(&Port) -> bool) -> String {
        let name = |d, b| self.ports.iter().find(|p| (p.0, p.1) == (d, b)).unwrap().2;
        let mut out = String::from("<bindings>");
        for p in self.ports.iter().filter(|p| only(p)) {
            let ends: Vec<(i64, i64, &str)> = self
                .joined
                .iter()
                .filter_map(|j| match p.4 {
                    true if (j.0, j.1) == (p.0, p.1) => Some((j.2, j.3, j.4.as_str())),
                    false if (j.2, j.3) == (p.0, p.1) => Some((j.0, j.1, j.4.as_str())),
                    _ => None,
                })
                .collect();
            let classes: String = p.5.iter().map(|c| format!("<bindingclass><class>{c}</class><rank>0</rank><autobind>False</autobind><excludeids><excludeid>{}</excludeid></excludeids></bindingclass>", p.6)).collect();
            let bound: String = ends.iter().map(|(d, b, c)| format!("<bound><deviceid>{d}</deviceid><bindingid>{b}</bindingid><name>{}</name><boundclasses><boundclass>{c}</boundclass></boundclasses></bound>", name(*d, *b))).collect();
            // A circuit of the panel has 1000 W, and its channels say what is left of it.
            let info = self.loads.iter().find(|l| (l.0, l.1) == (p.0, p.1)).map_or(String::new(), |l| match l.3 {
                None => format!("<driver_info><watts>{}</watts><dimmable>True</dimmable><arc_fault>False</arc_fault></driver_info>", l.2),
                Some(c) => {
                    let watts = |b: i64| self.joined.iter().filter(|j| (j.0, j.1) == (p.0, b)).filter_map(|j| self.loads.iter().find(|l| (l.0, l.1) == (j.2, j.3))).map(|l| l.2).sum::<i64>();
                    let used: i64 = self.loads.iter().filter(|l| l.0 == p.0 && l.3 == Some(c)).map(|l| watts(l.1)).sum();
                    format!("<driver_info><watts>{}</watts><circuit>{c}</circuit><available_watts>{}</available_watts><dimming_module>True</dimming_module><available_dimming_watts>{}</available_dimming_watts><dimmable>False</dimmable><arc_fault>False</arc_fault></driver_info>", watts(p.1), 1000 - used, 1000 - used)
                }
            }).replace('<', "&lt;").replace('>', "&gt;");
            let side = if p.4 { "boundconsumers" } else { "boundprovider" };
            out += &format!("<binding><type>{}</type><name>{}</name><deviceid>{}</deviceid><bindingid>{}</bindingid><provider>{}</provider><isbound>{}</isbound><bindingclasses>{classes}</bindingclasses><binding_info>{info}</binding_info><{side}>{bound}</{side}></binding>", p.3, p.2, p.0, p.1, p.4, !ends.is_empty());
        }
        out + "</bindings>"
    }
    fn net_xml(&self, only: Option<i64>) -> String {
        let rows: String = self.net.iter().filter(|n| only.is_none_or(|d| d == n.0)).map(|(d, b, t, a, s)| {
            let (addr, uuid) = if *t == 1 { ("", a.as_str()) } else { (a.as_str(), "") };
            format!("<networkbinding><deviceid>{d}</deviceid><networkbindingid>{b}</networkbindingid><addresstype>{t}</addresstype><addr>{addr}</addr><uuid>{uuid}</uuid><ssdptype>{s}</ssdptype><status>{}</status></networkbinding>", if addr.is_empty() && uuid.is_empty() { "" } else if d % 2 == 0 { "online" } else { "offline" })
        }).collect();
        format!("<networkbindings>{rows}</networkbindings>")
    }
    fn answer(&mut self, name: &str, root: &Element) -> String {
        let text = |k: &str| root.children_named("param").find(|p| p.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(k))).map(|p| p.text.trim().to_string()).unwrap_or_default();
        let int = |k: &str| text(k).parse::<i64>().unwrap_or(-1);
        // The session itself also sends calls that are not reads (it asks for events).
        if ["Add", "Remove", "Identify", "Cancel"].iter().any(|w| name.starts_with(w)) {
            self.writes.push(name.to_string());
            if self.refuse.contains(&name) {
                return "<fault><error>Refused for the test</error></fault>".into();
            }
            if self.deaf.contains(&name) {
                return "<success/>".into();
            }
        }
        match name {
            "GetItem" if int("iditem") == 40 && !self.leds.is_empty() => {
                let rows: String = self.leds.iter().enumerate().map(|(i, (led, on))| format!("<KEYPAD_BUTTON_INFO><BUTTON_ID>{i}</BUTTON_ID><NAME>Button {i}</NAME><LED_BEHAVIOR>{led}</LED_BEHAVIOR><ON_COLOR>{on}</ON_COLOR><OFF_COLOR>0</OFF_COLOR><LOCK_COLORS>{}</LOCK_COLORS></KEYPAD_BUTTON_INFO>", if *led == 0 { "True" } else { "False" })).collect();
                let state = format!("<keypad>{rows}</keypad>").replace('<', "&lt;").replace('>', "&gt;");
                format!("<item><id>40</id><state>{state}</state><devicedata><capabilities><has_leds>True</has_leds><led_behavior>True</led_behavior><leds_have_color>True</leds_have_color></capabilities></devicedata></item>")
            }
            "GetItem" => "<item><itemdata><search_types><type>example:tv</type><type>example:tv2</type></search_types></itemdata></item>".into(),
            // With the device alone the real one answers the same and does not wait.
            "IdentifyDevice" => {
                if !text("type").is_empty() && int("idbinding") > 0 {
                    self.says.push(format!("<c4soap name=\"OnDevicePreIdentify\" async=\"1\"><param name=\"iddevice\" type=\"ulong\">{}</param></c4soap>", int("iddevice")));
                }
                "<success/>".into()
            }
            "GetDirectorInfo" => "<directorinfo><name>Example</name><uuid>example-uuid</uuid><devId>0</devId></directorinfo>".into(),
            "GetVersionInfo" => "<versions><version name=\"Director\" version=\"4.3.0\"/></versions>".into(),
            "GetItems" => self.items.clone(),
            "GetBindings" => self.points(|_| true),
            "GetBindingsByDevice" => { let d = int("iddevice"); self.points(|p| p.0 == d) }
            "GetBindingsByClass" => { let (c, o) = (text("class"), matches!(text("isprovider").as_str(), "1" | "true" | "True")); self.points(|p| p.4 == o && p.5.contains(&c.as_str())) }
            "AddBinding" => {
                // The real one keeps one connection on a physical port and one light on a channel, and says nothing.
                for end in [(int("idproviderdevice"), int("idproviderbinding")), (int("idconsumerdevice"), int("idconsumerbinding"))] {
                    let group = self.ports.iter().find(|p| (p.0, p.1) == end).map_or("", |p| p.6);
                    let same: Vec<(i64, i64)> = self.ports.iter().filter(|p| !group.is_empty() && p.0 == end.0 && p.6 == group && p.1 != end.1).map(|p| (p.0, p.1)).collect();
                    let one = self.loads.iter().any(|l| (l.0, l.1) == end && l.3.is_some());
                    self.joined.retain(|j| !same.contains(&(j.0, j.1)) && !same.contains(&(j.2, j.3)) && !(one && (j.0, j.1) == end));
                }
                // The light of a keypad button follows what it is joined to from then on.
                for (d, b) in [(int("idproviderdevice"), int("idproviderbinding")), (int("idconsumerdevice"), int("idconsumerbinding"))] {
                    if let Some(l) = (d == 40 && text("class") == "BUTTON_LINK").then(|| self.leds.get_mut(((b - 300) / 3) as usize)).flatten() { *l = (0, "ff".into()) }
                }
                self.joined.push((int("idproviderdevice"), int("idproviderbinding"), int("idconsumerdevice"), int("idconsumerbinding"), text("class"))); "<success/>".into()
            }
            "RemoveBinding" => { let k = (int("idconsumerdevice"), int("idconsumerbinding"), text("class")); self.joined.retain(|j| (j.2, j.3, j.4.clone()) != k); "<success/>".into() }
            "GetNetworkBindings" => self.net_xml(None),
            "GetNetworkBindingsByDevice" => self.net_xml(Some(int("iddevice"))),
            "GetNetworkConnections" | "GetNetworkConnectionsByDevice" => format!("<connections>{}</connections>", self.links),
            "GetSDDPDevices" => format!("<sddpdevices>{}</sddpdevices>", self.found),
            "GetNetworkServers" if !self.links.is_empty() => "<servers><server><deviceid>31</deviceid><port>8765</port><type>tcp</type><connections><c/></connections></server></servers>".into(),
            "AddNetworkBinding" => { let k = (int("iddevice"), int("networkbindingid")); self.net.retain(|n| (n.0, n.1) != k); self.net.push((k.0, k.1, int("type"), text("address"), text("searchtype"))); "<success/>".into() }
            "RemoveNetworkBinding" => { let k = (int("iddevice"), int("networkbindingid")); for n in &mut self.net { if (n.0, n.1) == k { n.3.clear() } } "<success/>".into() }
            _ => "<success/>".into(),
        }
    }
}

struct Lab { ctx: Ctx, house: Arc<Mutex<House>>, dir: PathBuf }
impl Drop for Lab { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }

async fn lab(tag: &str, house: House) -> Lab {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("connections-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (cert, key) = make_cert("test-director");
    let mut b = SslContextBuilder::new(SslMethod::tls_server()).unwrap();
    b.set_certificate(&cert).unwrap();
    b.set_private_key(&key).unwrap();
    b.set_verify_callback(SslVerifyMode::PEER, |_, _| true);
    let tls = b.build();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let house = Arc::new(Mutex::new(house));
    let h = house.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (tls, h) = (tls.clone(), h.clone());
            tokio::spawn(async move {
                let mut s = tokio_openssl::SslStream::new(Ssl::new(&tls).unwrap(), tcp).unwrap();
                if Pin::new(&mut s).accept().await.is_err() { return }
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 16384]);
                while let Ok(n) = s.read(&mut buf).await {
                    if n == 0 { return }
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() {
                        let text = String::from_utf8_lossy(&doc).trim_matches('\0').to_string();
                        let root = Element::parse(&text).expect("a request");
                        let name = root.attr("name").unwrap_or("").to_string();
                        let (body, says) = { let mut h = h.lock().unwrap(); (h.answer(&name, &root), std::mem::take(&mut h.says)) };
                        if s.write_all(format!("<c4soap name=\"{name}\" result=\"1\">{body}</c4soap>\0").as_bytes()).await.is_err() { return }
                        for e in says { if s.write_all(format!("{e}\0").as_bytes()).await.is_err() { return } }
                    }
                }
            });
        }
    });
    let (cert, key) = make_cert("test-client");
    let (c, k) = (dir.join("cert.pem"), dir.join("key.pem"));
    std::fs::write(&c, cert.to_pem().unwrap()).unwrap();
    std::fs::write(&k, key.private_key_to_pem_pkcs8().unwrap()).unwrap();
    let identity = Identity::new(c, k);
    let ctx = Ctx::new(CtxConfig { target: Some(Target { host: "127.0.0.1".into(), port, identity }), data_dir: dir.join("data"), ..CtxConfig::default() });
    Lab { ctx, house, dir }
}
impl Lab {
    async fn run(&self, op: &str, args: Value) -> AreaResult { dispatch(op, args, &self.ctx).await }
    fn joined(&self) -> Vec<(i64, i64, i64, i64, String)> { self.house.lock().unwrap().joined.clone() }
    fn writes(&self) -> Vec<String> { self.house.lock().unwrap().writes.clone() }
    /// Run the calls an answer says take it back.
    async fn undo(&self, answer: &Value) {
        for c in answer["undo"].as_array().expect("undo") {
            self.run(c["op"].as_str().unwrap(), c["args"].clone()).await.unwrap();
        }
    }
}
fn link(a: i64, b: i64, c: i64, d: i64, class: &str) -> (i64, i64, i64, i64, String) { (a, b, c, d, class.into()) }

#[tokio::test]
async fn a_practice_run_sends_nothing() {
    let l = lab("dry", House::default()).await;
    // Input first: the direction is worked out.
    let r = l.run("connect", json!({ "device": 20, "binding": 1, "to_device": 10, "to_binding": 1, "dry_run": true })).await.unwrap();
    assert_eq!(r["would_send"]["params"], json!({ "idproviderdevice": 10, "idproviderbinding": 1, "idconsumerdevice": 20, "idconsumerbinding": 1, "class": "RS_232" }));
    assert_eq!(r["would_send"]["input"], "Television->Serial");
    assert!(l.writes().is_empty());
}

#[tokio::test]
async fn connect_reads_back_and_can_be_taken_back() {
    let l = lab("connect", House::default()).await;
    let r = l.run("connect", json!({ "device": 10, "binding": 1, "to_device": 20, "to_binding": 1 })).await.unwrap();
    assert_eq!(l.joined(), [link(10, 1, 20, 1, "RS_232")]);
    let b = l.run("bindings", json!({ "id": 20 })).await.unwrap();
    assert!(b["points"].as_array().unwrap().iter().any(|p| p["name"] == "Serial" && p["bound"][0]["label"] == "Controller->Serial 1"));
    // The other port of the same plug now says who uses it, and connecting it takes that away.
    let w = l.run("connect", json!({ "device": 10, "binding": 3, "to_device": 20, "to_binding": 2, "replace": true, "dry_run": true })).await.unwrap();
    assert!(w["would_send"]["removed"][0].as_str().unwrap().contains("Serial 1"));
    l.undo(&r).await;
    assert!(l.joined().is_empty());
}

fn keypad() -> House {
    let mut ports = PORTS.to_vec();
    ports.extend([(40, 300, "Button 0 Button Link", 1, false, &["BUTTON_LINK"] as &[&str], ""), (40, 303, "Button 1 Button Link", 1, false, &["BUTTON_LINK"], ""), (41, 1, "Toggle Button Link", 1, true, &["BUTTON_LINK"], "")]);
    let items = ITEMS.replace("<item><id>30</id>", "<item><id>40</id><name>Keypad</name><type>7</type></item><item><id>41</id><name>Cans</name><type>7</type></item><item><id>30</id>");
    House { ports, items, leds: vec![(2, "ff0000".into()), (2, "ff00".into())], ..House::default() }
}
#[tokio::test]
async fn the_way_back_says_how_the_light_of_a_button_was() {
    let l = lab("led", keypad()).await;
    let set = |field: &str, value: Value| json!({ "area": "system", "op": "set_button", "args": { "id": 40, "of": "keypad", "button": 1, "field": field, "value": value, "if_possible": true } });
    let pair = json!({ "device": 41, "binding": 1, "to_device": 40, "to_binding": 303 });
    let r = l.run("connect", pair.clone()).await.unwrap();
    let undo = r["undo"].as_array().unwrap();
    assert_eq!(undo[0]["op"], "disconnect");
    // Only what changed, of that button alone, and the behavior before the color. Last, whether its colors stay locked.
    assert_eq!(undo[1..], [set("led", json!(2)), set("on_color", json!("#00ff00")), set("colors_locked", json!(false))]);
    // Following a connection it has nothing of its own: taken away and made again it is the same.
    let cut = l.run("disconnect", json!({ "device": 40, "binding": 303 })).await.unwrap();
    assert_eq!(cut["undo"].as_array().unwrap().len(), 1);
    // A light that was set by hand afterwards comes back with the connection.
    l.run("connect", pair.clone()).await.unwrap();
    l.house.lock().unwrap().leds[1] = (3, "123456".into());
    let cut = l.run("disconnect", json!({ "device": 40, "binding": 303 })).await.unwrap();
    assert_eq!(cut["undo"].as_array().unwrap()[1..], [set("led", json!(3)), set("on_color", json!("#123456")), set("off_color", json!("#000000")), set("colors_locked", json!(false))]);
    // A list says it too.
    let many = l.run("connect_many", json!({ "pairs": [pair] })).await.unwrap();
    assert!(many["undo"].as_array().unwrap().contains(&set("led", json!(3))));
}

#[tokio::test]
async fn an_input_is_only_replaced_when_asked_and_undo_brings_the_old_one_back() {
    let l = lab("replace", House { joined: vec![link(30, 1, 21, 5, "COMPONENT")], ..Default::default() }).await;
    let args = json!({ "device": 31, "binding": 1, "to_device": 21, "to_binding": 5 });
    assert_eq!(l.run("connect", args.clone()).await.unwrap_err().code, "conflict");
    assert!(l.writes().is_empty());
    let mut args = args; args["replace"] = json!(true);
    let r = l.run("connect", args).await.unwrap();
    assert_eq!(l.joined(), [link(31, 1, 21, 5, "HDMI")]);
    assert_eq!(l.writes(), ["RemoveBinding", "AddBinding"]);
    l.undo(&r).await;
    assert_eq!(l.joined(), [link(30, 1, 21, 5, "COMPONENT")], "the old cable, with its own class");
}

#[tokio::test]
async fn a_refusal_after_the_old_one_is_gone_says_so() {
    let l = lab("refuse", House { joined: vec![link(30, 1, 21, 5, "HDMI")], refuse: vec!["AddBinding"], ..Default::default() }).await;
    let e = l.run("connect", json!({ "device": 31, "binding": 1, "to_device": 21, "to_binding": 5, "replace": true })).await.unwrap_err();
    assert!(e.message.contains("already removed") && e.message.contains("Player->HDMI Out"), "{}", e.message);
}

#[tokio::test]
async fn accepted_but_not_done_is_an_error() {
    let l = lab("deaf", House { joined: vec![link(30, 1, 21, 5, "HDMI")], net: vec![(20, 6001, 2, "192.0.2.10".into(), String::new())], deaf: vec!["AddBinding", "RemoveBinding", "RemoveNetworkBinding"], ..Default::default() }).await;
    let (a, b, c) = tokio::join!(
        l.run("connect", json!({ "device": 10, "binding": 1, "to_device": 20, "to_binding": 1 })),
        l.run("disconnect", json!({ "device": 21, "binding": 5 })),
        l.run("network_clear", json!({ "device": 20, "binding": 6001 })),
    );
    for r in [a, b, c] { assert_eq!(r.unwrap_err().code, "not_confirmed") }
}

#[tokio::test]
async fn what_does_not_fit_is_refused_before_anything_is_sent() {
    let l = lab("fit", House::default()).await;
    for (args, says) in [
        (json!({ "device": 10, "binding": 1, "to_device": 10, "to_binding": 3 }), "both outputs"),
        (json!({ "device": 10, "binding": 1, "to_device": 21, "to_binding": 5 }), "no connection type in common"),
        (json!({ "device": 30, "binding": 1, "to_device": 21, "to_binding": 5 }), "more than one way"),
        (json!({ "device": 30, "binding": 1, "to_device": 21, "to_binding": 5, "class": "STEREO" }), "cannot be joined as STEREO"),
        (json!({ "device": 10, "binding": 99, "to_device": 21, "to_binding": 5 }), "no connection point 99"),
    ] {
        let e = l.run("connect", args).await.unwrap_err();
        assert!(e.message.contains(says), "{} / {says}", e.message);
    }
    assert!(l.writes().is_empty());
}

#[tokio::test]
async fn an_output_with_several_inputs_loses_only_the_one_that_is_named() {
    let l = lab("several", House { joined: vec![link(10, 4, 20, 2, "IR_OUT"), link(10, 4, 30, 2, "IR_OUT")], ..Default::default() }).await;
    assert_eq!(l.run("disconnect", json!({ "device": 10, "binding": 4 })).await.unwrap_err().code, "bad_request");
    let one = l.run("disconnect", json!({ "device": 10, "binding": 4, "from_device": 20, "from_binding": 2 })).await.unwrap();
    assert_eq!(l.joined(), [link(10, 4, 30, 2, "IR_OUT")]);
    l.undo(&one).await;
    let all = l.run("disconnect", json!({ "device": 10, "binding": 4, "all": true })).await.unwrap();
    assert_eq!(all["disconnected"], 2);
    assert!(l.joined().is_empty());
    l.undo(&all).await;
    assert_eq!(l.joined().len(), 2);
}

#[tokio::test]
async fn a_list_is_checked_whole_before_the_first_is_sent() {
    let l = lab("many", House::default()).await;
    let good = json!({ "device": 10, "binding": 1, "to_device": 20, "to_binding": 1 });
    let bad = json!({ "device": 10, "binding": 1, "to_device": 21, "to_binding": 5 });
    let e = l.run("connect_many", json!({ "pairs": [good, bad] })).await.unwrap_err();
    assert!(e.message.starts_with("Number 2 of 2") && e.message.ends_with("Nothing was changed."), "{}", e.message);
    let twice = json!([{ "device": 10, "binding": 3, "to_device": 20, "to_binding": 2 }, { "device": 10, "binding": 4, "to_device": 20, "to_binding": 2 }]);
    assert!(l.run("connect_many", json!({ "pairs": twice })).await.unwrap_err().message.contains("twice"));
    assert!(l.writes().is_empty());
    let r = l.run("connect_many", json!({ "pairs": [good, { "device": 10, "binding": 4, "to_device": 30, "to_binding": 2 }] })).await.unwrap();
    assert_eq!((r["done"].as_i64(), l.joined().len()), (Some(2), 2));
    let r = l.run("disconnect_many", json!({ "points": [{ "device": 20, "binding": 1 }, { "device": 30, "binding": 2 }] })).await.unwrap();
    assert!(l.joined().is_empty());
    l.undo(&r).await;
    assert_eq!(l.joined().len(), 2);
}

#[tokio::test]
async fn a_shared_port_is_only_taken_over_when_asked_and_undo_brings_the_other_back() {
    let l = lab("port", House::default()).await;
    l.run("connect", json!({ "device": 10, "binding": 1, "to_device": 20, "to_binding": 1 })).await.unwrap();
    let ir = |replace: bool| json!({ "device": 10, "binding": 3, "to_device": 30, "to_binding": 2, "replace": replace });
    let e = l.run("connect", ir(false)).await.unwrap_err();
    assert!(e.code == "conflict" && e.message.contains("shares its port with \"Controller->Serial 1\""), "{}", e.message);
    assert_eq!(l.joined().len(), 1, "and nothing was sent");
    let c = l.run("candidates", json!({ "id": 30, "binding": 2 })).await.unwrap();
    let row = c["candidates"].as_array().unwrap().iter().find(|r| r["binding_id"] == 3).unwrap();
    assert_eq!(row["in_use_to"], json!(["Television->Serial"]));
    let r = l.run("connect", ir(true)).await.unwrap();
    assert_eq!(r["sent"]["removed"], json!(["Controller->Serial 1 from Television->Serial"]));
    assert_eq!(l.joined(), [link(10, 3, 30, 2, "IR_OUT")]);
    l.undo(&r).await;
    assert_eq!(l.joined(), [link(10, 1, 20, 1, "RS_232")]);
}

/// A module with two circuits of 1000 W, and three lights of 600, 500 and 0 W.
fn panel() -> House {
    let light: &[&str] = &["PANEL_DIM_LIGHT"];
    House {
        ports: vec![(10, 100, "Channel 1", 1, true, light, ""), (10, 101, "Channel 2", 1, true, light, ""), (10, 102, "Channel 3", 1, true, light, ""), (20, 5555, "Panel Module", 1, false, light, ""), (30, 5555, "Panel Module", 1, false, light, ""), (31, 5555, "Panel Module", 1, false, light, "")],
        loads: vec![(10, 100, 0, Some(1)), (10, 101, 0, Some(1)), (10, 102, 0, Some(2)), (20, 5555, 600, None), (30, 5555, 500, None), (31, 5555, 0, None)],
        ..Default::default()
    }
}

#[tokio::test]
async fn a_panel_module_is_never_given_more_than_it_carries() {
    let l = lab("panel", panel()).await;
    let on = |ch: i64, light: i64, replace: bool| json!({ "device": 10, "binding": ch, "to_device": light, "to_binding": 5555, "replace": replace });
    l.run("connect", on(100, 20, false)).await.unwrap();
    let sent = l.writes().len();
    // 400 W are left on circuit 1, and 0 W is never taken.
    assert!(l.run("connect", on(101, 30, false)).await.unwrap_err().message.contains("has 400 W left, and this light needs 500 W"));
    assert!(l.run("connect", on(102, 31, false)).await.unwrap_err().message.contains("0 W"));
    // A light that moves within its circuit takes its watts along.
    l.run("connect", json!({ "device": 10, "binding": 101, "to_device": 20, "to_binding": 5555, "replace": true, "dry_run": true })).await.unwrap();
    // A channel carries one light: the second one is a question, and the way back brings the first.
    assert_eq!(l.run("connect", on(100, 30, false)).await.unwrap_err().code, "conflict");
    assert_eq!(l.writes().len(), sent, "nothing was sent for any of these");
    let c = l.run("candidates", json!({ "id": 30, "binding": 5555 })).await.unwrap();
    let first = c["candidates"].as_array().unwrap().iter().find(|r| r["binding_id"] == 100).unwrap().clone();
    assert_eq!((&first["busy"], &first["load"]["available"], &first["load"]["watts"]), (&json!(true), &json!(400), &json!(600)));
    let refused = |b: i64| c["candidates"].as_array().unwrap().iter().find(|r| r["binding_id"] == b).unwrap()["refused"].clone();
    assert!(refused(101).as_str().unwrap().contains("400 W left") && refused(100).is_null() && refused(102).is_null(), "the list says it before anybody tries");
    let r = l.run("connect", on(100, 30, true)).await.unwrap();
    assert_eq!(l.joined(), [link(10, 100, 30, 5555, "PANEL_DIM_LIGHT")]);
    l.undo(&r).await;
    assert_eq!(l.joined(), [link(10, 100, 20, 5555, "PANEL_DIM_LIGHT")]);
}

#[tokio::test]
async fn identify_says_waiting_only_when_the_controller_waits() {
    let net = vec![(20, 6001, 1, String::new(), String::new())];
    let l = lab("identify", House { net: net.clone(), ..Default::default() }).await;
    let r = l.run("identify", json!({ "device": 20 })).await.unwrap();
    assert_eq!((&r["confirmed"], &r["sent"]["params"]["type"], &r["sent"]["params"]["idbinding"]), (&json!(true), &json!("example:tv"), &json!(6001)));
    assert_eq!(r["sent"]["params"]["types"], "<search_types><type>example:tv2</type></search_types>");
    // A device without an address of its own has nothing to identify.
    assert_eq!(l.run("identify", json!({ "device": 10 })).await.unwrap_err().code, "not_found");
    let deaf = lab("identify-deaf", House { net, deaf: vec!["IdentifyDevice"], ..Default::default() }).await;
    assert_eq!(deaf.run("identify", json!({ "device": 20 })).await.unwrap_err().code, "not_confirmed");
}

#[tokio::test]
async fn addresses_are_set_cleared_and_brought_back() {
    let l = lab("net", House { net: vec![(20, 6001, 1, "example-id".into(), "c4:example_tv".into()), (30, 6001, 2, String::new(), String::new())], ..Default::default() }).await;
    let r = l.run("network_set", json!({ "device": 20, "binding": 6001, "address": "192.0.2.30" })).await.unwrap();
    // As real Composer sends a typed address: with every kind the driver looks for.
    assert_eq!(r["sent"]["params"]["idDevice"], 20);
    assert_eq!(r["sent"]["params"]["searchtypes"], "<search_types><type>example:tv</type><type>example:tv2</type></search_types>");
    assert_eq!(l.house.lock().unwrap().net.last().unwrap(), &(20, 6001, 2, "192.0.2.30".to_string(), String::new()));
    l.undo(&r).await;
    assert_eq!(l.house.lock().unwrap().net.last().unwrap(), &(20, 6001, 1, "example-id".to_string(), "c4:example_tv".to_string()), "found by its unique id again");
    // A stale screen cannot clear more than it showed.
    assert_eq!(l.run("network_clear_all", json!({ "network": "ip", "expect": 2 })).await.unwrap_err().code, "conflict");
    let r = l.run("network_clear_all", json!({ "network": "ip", "expect": 1 })).await.unwrap();
    assert!(l.house.lock().unwrap().net.iter().all(|n| n.3.is_empty()));
    l.undo(&r).await;
    assert!(l.house.lock().unwrap().net.iter().any(|n| n.3 == "example-id"));
}

#[tokio::test]
async fn the_whole_list_can_be_cut_down() {
    let l = lab("all", House { joined: vec![link(10, 1, 20, 1, "RS_232")], ..Default::default() }).await;
    let r = l.run("all", json!({ "filter": "television serial" })).await.unwrap();
    assert_eq!(r["matched"], 2, "the input itself, and the output that goes to it");
    let r = l.run("all", json!({ "class": "IR_OUT", "state": "open", "limit": 1 })).await.unwrap();
    assert_eq!((r["matched"].as_i64(), r["points"].as_array().unwrap().len()), (Some(4), 1));
    assert_eq!(l.run("all", json!({ "state": "maybe" })).await.unwrap_err().code, "bad_request");
}

/// Disconnect no longer asks, so the way back has to be there for every kind of connection.
#[tokio::test]
async fn every_kind_of_connection_comes_back_as_it_was() {
    let l = lab("kinds", example()).await;
    // Picture, sound (a source into the receiver), room, button link, IR and serial; and one
    // line of an output that has several.
    for (output, input, class) in [((25, 2000), (21, 3000), "HDMI"), ((25, 7000), (5, 2), "AUDIO_SELECTION"), ((25, 7000), (5, 5), "AUDIO_VOLUME"), ((41, 200), (51, 302), "BUTTON_LINK"), ((10, 12), (30, 1), "IR_OUT"), ((10, 1), (24, 1), "RS_232")] {
        let mut before = l.joined();
        before.sort();
        assert!(before.contains(&link(output.0, output.1, input.0, input.1, class)), "{class}");
        // From the input, and from the output: a person may take either end.
        for (me, it) in [(input, output), (output, input)] {
            let v = l.run("disconnect", json!({ "device": me.0, "binding": me.1, "from_device": it.0, "from_binding": it.1 })).await.unwrap();
            assert_eq!(l.joined().len(), before.len() - 1, "{class}: only this one goes");
            l.undo(&v).await;
            let mut after = l.joined();
            after.sort();
            assert_eq!(after, before, "{class}");
        }
    }
    // Sound over a cable is made here first.
    for (output, input) in [((31, 2001), (25, 3020))] {
        let v = l.run("connect", json!({ "device": output.0, "binding": output.1, "to_device": input.0, "to_binding": input.1 })).await.unwrap();
        assert_eq!(v["connected"], true);
        let mut before = l.joined();
        before.sort();
        let v = l.run("disconnect", json!({ "device": input.0, "binding": input.1 })).await.unwrap();
        assert_eq!(l.joined().len(), before.len() - 1);
        l.undo(&v).await;
        let mut after = l.joined();
        after.sort();
        assert_eq!(after, before);
    }
}

#[tokio::test]
async fn a_cell_of_the_rooms_names_the_jack_only_when_there_are_several() {
    let l = lab("rooms", example()).await;
    let v = l.run("rooms", json!({})).await.unwrap();
    assert_eq!(v["columns"][0], "Video End-Point");
    let family = v["rooms"].as_array().unwrap().iter().find(|r| r["name"] == "Family Room").unwrap();
    let cell = |name: &str| family["points"].as_array().unwrap().iter().find(|p| p["name"] == name).unwrap()["bound"][0]["short"].clone();
    assert_eq!(cell("Video End-Point"), "Television");
    assert_eq!(cell("Audio End-Point 1"), "Receiver, Output", "the receiver has a second zone");
}

// ---------------------------------------------------------------- the example house

fn item(id: i64, name: &str, kind: i64, file: &str, inside: &str) -> String {
    let data = if file.is_empty() { String::new() } else { format!("<itemdata><config_data_file>{file}</config_data_file></itemdata>") };
    format!("<item><id>{id}</id><name>{name}</name><type>{kind}</type>{data}<subitems>{inside}</subitems></item>")
}
/// A device: its driver item and the proxies in it.
fn device(id: i64, model: &str, file: &str, proxies: &[(i64, &str, &str)]) -> String {
    item(id, model, 6, file, &proxies.iter().map(|(i, n, f)| item(*i, n, 7, f, "")).collect::<String>())
}
fn example() -> House {
    let family = device(20, "Example TV-65", "example_tv.c4z", &[(21, "Television", "tv.c4i")]) + &device(30, "Example Player", "example_player.c4z", &[(31, "Media Player", "media_player.c4i")])
        + &device(50, "Example Dimmer", "example_dimmer.c4i", &[(51, "Ceiling Lights", "light_v2.c4i")]) + &device(40, "Example Keypad", "example_keypad.c4i", &[(41, "Wall Keypad", "keypad_proxy.c4i")]);
    let bedroom = device(22, "Example TV-43", "example_tv.c4z", &[(23, "Bedroom TV", "tv.c4i")]) + &device(52, "Example Dimmer", "example_dimmer.c4i", &[(53, "Bedside Lamps", "light_v2.c4i")]) + &item(60, "Bedroom Remote", 7, "control4_sr260.c4i", "");
    let rack = device(10, "Example Controller", "control4_ea3.c4i", &[(11, "Controller", "controller.c4i")]) + &device(24, "Example AVR-100", "example_avr.c4z", &[(25, "Receiver", "receiver.c4i"), (26, "Tuner", "tuner.c4i")]) + &device(32, "Example Streamer", "example_streamer.c4z", &[(33, "Streamer", "media_player.c4i")]);
    let rooms = item(5, "Family Room", 8, "roomdevice.c4i", &family) + &item(6, "Primary Bedroom", 8, "roomdevice.c4i", &bedroom) + &item(7, "Equipment Rack", 8, "roomdevice.c4i", &rack);
    let items = format!("<systemitems>{}</systemitems>", item(1, "Demo Project", 1, "", &item(2, "Home", 2, "", &item(3, "House", 3, "", &item(4, "Main", 4, "", &rooms)))));
    let av: &[&str] = &["HDMI"];
    let mut ports: Vec<Port> = vec![];
    for room in [5, 6, 7] {
        for (b, n, c) in [(1, "Video End-Point", &["VIDEO_SELECTION"]), (2, "Audio End-Point 1", &["AUDIO_SELECTION"]), (3, "Video's Audio End-Point 1", &["AUDIO_SELECTION"]), (4, "Video Volume 1", &["AUDIO_VOLUME"]), (5, "Audio Volume 1", &["AUDIO_VOLUME"]), (6, "On-Screen Device", &["ONSCREEN_SELECTION"]), (7, "Temperature", &["TEMPERATURE"])] { ports.push((room, b, n, 7, false, c, "")) }
    }
    for (tv, driver) in [(21, 20), (23, 22)] {
        for (b, n) in [(3000, "HDMI 1"), (3001, "HDMI 2"), (3002, "HDMI 3")] { ports.push((tv, b, n, 5, false, av, "")) }
        ports.push((tv, 3003, "Component 1", 5, false, &["COMPONENT"], ""));
        ports.push((tv, 7000, "Room Selection - Output", 7, true, &["VIDEO_SELECTION", "AUDIO_SELECTION", "AUDIO_VOLUME"], ""));
        ports.push((tv, 4000, "Optical Out", 6, true, &["DIGITAL_OPTICAL"], ""));
        ports.push((driver, 1, "Serial RS-232", 1, false, &["RS_232"], ""));
        ports.push((driver, 5001, "TV", 2, true, &["TV"], ""));
        ports.push((tv, 5001, "TV", 2, false, &["TV"], ""));
    }
    for (b, n) in [(3000, "HDMI 1"), (3001, "HDMI 2"), (3002, "HDMI 3"), (3003, "HDMI 4")] { ports.push((25, b, n, 5, false, av, "")) }
    ports.extend([(25, 3010, "Component 1", 5, false, &["COMPONENT"][..], ""), (25, 3020, "Optical In", 6, false, &["DIGITAL_OPTICAL"], ""), (25, 3021, "Coax In", 6, false, &["DIGITAL_COAX"], ""), (25, 2000, "HDMI Out", 5, true, av, ""), (25, 7000, "Room Selection - Output", 7, true, &["AUDIO_SELECTION", "AUDIO_VOLUME"], ""), (25, 7001, "Room Selection - Zone 2 Output", 7, true, &["AUDIO_SELECTION", "AUDIO_VOLUME"], ""), (24, 1, "Serial RS-232", 1, false, &["RS_232"], "")]);
    ports.extend([(31, 2000, "HDMI Out", 5, true, &["HDMI", "COMPONENT"][..], ""), (31, 2001, "Optical Out", 6, true, &["DIGITAL_OPTICAL"], ""), (30, 1, "IR In", 1, false, &["IR_OUT"], ""), (33, 2000, "HDMI Out", 5, true, av, ""), (32, 1, "IR In", 1, false, &["IR_OUT"], "")]);
    ports.extend([(10, 1, "Serial 1", 1, true, &["RS_232"][..], "Port 1"), (10, 11, "IR Out 1", 1, true, &["IR_OUT"], "Port 1"), (10, 2, "Serial 2", 1, true, &["RS_232"], "Port 2"), (10, 12, "IR Out 2", 1, true, &["IR_OUT"], "Port 2"), (10, 13, "IR Out 3", 1, true, &["IR_OUT"], ""), (10, 21, "Relay 1", 1, true, &["RELAY"], ""), (10, 31, "Contact 1", 1, true, &["CONTACT_SENSOR"], ""), (11, 2000, "HDMI Out", 5, true, av, ""), (11, 6000, "On-Screen Navigator", 7, true, &["ONSCREEN_SELECTION"], "")]);
    for l in [51, 53] { ports.extend([(l, 300, "On Button Link", 1, false, &["BUTTON_LINK"][..], ""), (l, 301, "Off Button Link", 1, false, &["BUTTON_LINK"], ""), (l, 302, "Toggle Button Link", 1, false, &["BUTTON_LINK"], "")]) }
    for (b, n) in [(200, "Button 1"), (201, "Button 2"), (202, "Button 3")] { ports.push((41, b, n, 1, true, &["BUTTON_LINK"], "")) }
    let joined = [(21, 7000, 5, 1, "VIDEO_SELECTION"), (25, 7000, 5, 2, "AUDIO_SELECTION"), (25, 7000, 5, 3, "AUDIO_SELECTION"), (25, 7000, 5, 4, "AUDIO_VOLUME"), (25, 7000, 5, 5, "AUDIO_VOLUME"), (11, 6000, 5, 6, "ONSCREEN_SELECTION"), (23, 7000, 6, 1, "VIDEO_SELECTION"), (25, 2000, 21, 3000, "HDMI"), (31, 2000, 25, 3000, "HDMI"), (11, 2000, 25, 3001, "HDMI"), (10, 1, 24, 1, "RS_232"), (10, 12, 30, 1, "IR_OUT"), (41, 200, 51, 302, "BUTTON_LINK"), (20, 5001, 21, 5001, "TV"), (22, 5001, 23, 5001, "TV")];
    House {
        ports, items,
        joined: joined.iter().map(|j| link(j.0, j.1, j.2, j.3, j.4)).collect(),
        net: vec![(10, 6000, 1, "example-controller".into(), "c4:control4_ea3".into()), (20, 6001, 2, "192.0.2.21".into(), "example:tv".into()), (22, 6001, 1, String::new(), "example:tv".into()), (31, 6001, 1, "example-player".into(), "example:player".into()), (24, 6001, 2, String::new(), String::new()), (50, 6000, 3, "000fff0000000001".into(), "c4:example_dimmer".into()), (53, 6000, 3, "000fff0000000002".into(), "c4:example_dimmer".into()), (60, 6000, 3, String::new(), "c4:control4_sr260".into())],
        found: "<sddpdevice><uuid>example-controller</uuid><host>controller-01</host><address>192.0.2.10</address><devicetype>c4:control4_ea3</devicetype><manufacturer>Control4</manufacturer><model>EA-3</model><driver>control4_ea3.c4i</driver></sddpdevice><sddpdevice><uuid>example-tv-43</uuid><host>tv-bedroom</host><address>192.0.2.43</address><devicetype>example:tv</devicetype><manufacturer>Example</manufacturer><model>TV-43</model><driver>example_tv.c4z</driver></sddpdevice><sddpdevice><uuid>example-amp</uuid><host>amp-8ch</host><address>192.0.2.60</address><devicetype>example:amplifier</devicetype><manufacturer>Example</manufacturer><model>AMP-8</model><driver>example_amplifier.c4z</driver></sddpdevice>",
        links: "<connection name=\"Example Controller\" type=\"1\" address=\"192.0.2.10\" firmware=\"3.4.2\" gateway=\"192.0.2.1\" port=\"5020\" state=\"1\" deviceid=\"10\" bindingid=\"6000\"/><connection name=\"Example TV-65\" type=\"2\" address=\"192.0.2.21\" port=\"20060\" state=\"1\" deviceid=\"20\" bindingid=\"6001\"/><connection name=\"Director\" type=\"2\" address=\"192.0.2.50\" port=\"45000\" state=\"1\"/>",
        ..Default::default()
    }
}

/// Writes the session the page's tests and pictures use, from the made-up house above:
/// `cargo test -p c4-area-connections --test director -- --ignored write_the_example`
/// No real house is in it, so there is nothing to clean.
#[tokio::test]
#[ignore = "writes app/crates/ui-connections/tests/session.json"]
async fn write_the_example_session() {
    let l = lab("example", example()).await;
    let mut answers = Vec::new();
    let mut calls: Vec<(&str, Value)> = ["tree", "all", "rooms", "network", "available", "servers"].map(|o| (o, json!({}))).to_vec();
    let all = l.run("all", json!({})).await.unwrap();
    let mut nodes = std::collections::BTreeSet::new();
    for p in all["points"].as_array().unwrap() {
        nodes.insert(p["node_id"].as_i64().unwrap());
        if p["internal"] == false { calls.push(("candidates", json!({ "id": p["device_id"], "binding": p["binding_id"] }))) }
    }
    nodes.extend([60, 3]);
    for n in nodes { calls.push(("bindings", json!({ "id": n }))) }
    for d in [20, 22, 24] { calls.push(("network_device", json!({ "id": d }))) }
    for (op, args) in calls {
        let v = l.run(op, args.clone()).await.unwrap();
        answers.push(json!({ "area": "connections", "op": op, "args": args, "ok": v }));
    }
    let out = json!({ "status": { "state": "connected", "configured": true, "host": "192.0.2.10", "port": 5021, "director": { "name": "Demo Project", "version": "3.4.2" } }, "answers": answers });
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../app/crates/ui-connections/tests/session.json");
    std::fs::write(path, serde_json::to_string(&out).unwrap() + "\n").unwrap();
}
