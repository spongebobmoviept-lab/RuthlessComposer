//! A plan beside a stand-in controller on 127.0.0.1 that holds a small house: what loading takes along, a plan made of the
//! house, and the differences. It proves the logic only; what a real controller does with a load is proven elsewhere.
use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{json, AreaError, Ctx, CtxConfig, Target, Value};
use openssl::{asn1::Asn1Time, hash::MessageDigest, pkey::PKey, rsa::Rsa, ssl, x509::{X509NameBuilder, X509}};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

/// Where the house stands, who owns it, and the project it holds.
const DATA: &str = "<city_name>Denver</city_name><zipcode>80202</zipcode><latitude>39.7525</latitude><longitude>-104.9995</longitude><timezone>America/Denver</timezone><country_code>US</country_code><scale>CELSIUS</scale>";
const INFO: &str = "<project_info><tab name=\"owner\"><entry name=\"name\">Pat Example</entry></tab><tab name=\"notes\"><entry name=\"notes\">Gate code at the desk</entry></tab></project_info>";
fn project(info: &str) -> String {
    let item = |id: u32, ty: u32, name: &str, data: &str, kids: &str| format!("<item><id>{id}</id><name>{name}</name><type>{ty}</type><itemdata>{data}</itemdata><subitems>{kids}</subitems></item>");
    let rooms = item(10, 8, "Kitchen", "", "") + &item(11, 8, "Den", "", "");
    item(1, 1, "Hill House", &format!("{DATA}{info}"), &item(2, 2, "Home", "", &item(3, 3, "House", "", &item(4, 4, "Main", "", &rooms))))
}
fn answer(text: &str, info: &str, asked: &Mutex<Vec<String>>) -> String {
    let method = Element::parse(text.trim_end_matches('\0')).unwrap().attr("name").unwrap_or("").to_string();
    asked.lock().unwrap().push(method.clone());
    let body = match method.as_str() {
        "GetItems" => format!("<systemitems>{}</systemitems>", project(info)),
        "GetDirectorInfo" => "<directorinfo><name>Example</name><uuid>fake-1</uuid><devId>0</devId></directorinfo>".into(),
        "GetVersionInfo" => "<versions><version name=\"Director\" version=\"9.9.9\" buildtype=\"\" builddate=\"\" buildtime=\"\"/></versions>".into(),
        "Upload" => format!("<currentstate><systemitems>{}</systemitems><bindings/></currentstate>", project(info)),
        _ => "<success/>".into(),
    };
    format!("<c4soap name=\"{method}\" result=\"1\">{body}</c4soap>\0")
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
fn stand_in(dir: &std::path::Path, info: &'static str) -> (Ctx, Arc<Mutex<Vec<String>>>) {
    let (c, k) = cert();
    let mut b = ssl::SslAcceptor::mozilla_intermediate(ssl::SslMethod::tls_server()).unwrap();
    b.set_certificate(&c).unwrap();
    b.set_private_key(&k).unwrap();
    let tls = b.build();
    let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    let asked: Arc<Mutex<Vec<String>>> = Default::default();
    let all = asked.clone();
    std::thread::spawn(move || for tcp in door.incoming().flatten() {
        let (asked, Ok(mut s)) = (all.clone(), tls.accept(tcp)) else { continue };
        std::thread::spawn(move || {
            let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
            while let Ok(n @ 1..) = s.read(&mut buf) {
                frames.push(&buf[..n]);
                while let Some(f) = frames.next_frame() { if s.write_all(answer(&String::from_utf8_lossy(&f), info, &asked).as_bytes()).is_err() { return } }
            }
        });
    });
    std::fs::write(dir.join("c.pem"), c.to_pem().unwrap()).unwrap();
    std::fs::write(dir.join("k.pem"), k.private_key_to_pem_pkcs8().unwrap()).unwrap();
    let identity = Identity::new(dir.join("c.pem"), dir.join("k.pem"));
    (Ctx::new(CtxConfig { target: Some(Target { host: "127.0.0.1".into(), port, identity: identity.clone() }), default_identity: Some(identity), data_dir: dir.join("data"), ..CtxConfig::default() }), asked)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plan_beside_a_running_house() {
    let d = tempfile::tempdir().unwrap();
    // Nobody's own driver files and plans are looked at.
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let (ctx, asked) = stand_in(d.path(), INFO);
    let op = |op: &'static str, a: Value| { let ctx = ctx.clone(); async move { Box::pin(c4_area_plan::dispatch(op, a, &ctx)).await } };
    let ok = |name: &'static str, a: Value| { let f = op(name, a); async move { f.await.unwrap_or_else(|e: AreaError| panic!("{name}: {} {:?}", e.message, e.detail)) } };
    let told = |rows: &Value| rows.as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    ctx.director().await.unwrap();

    // A plan that says nothing about its place takes the one of the house, and says so before anything is sent.
    ok("keep", json!({ "name": "Bare", "plan": { "house": "Bare", "floors": [{ "name": "Main", "rooms": ["Kitchen", "Den", "Attic"] }] } })).await;
    let v = ok("place", json!({ "name": "Bare" })).await;
    assert_eq!((&v["set"]["latitude"], &v["set"]["longitude"], &v["set"]["timezone"], &v["set"]["zip"], &v["missing"]), (&json!("39.7525"), &json!("-104.9995"), &json!("America/Denver"), &json!("80202"), &json!([])), "{v}");
    assert_eq!(v["information"], json!(["notes", "owner"]), "what loading puts back has a name");
    assert_eq!(op("load", json!({ "name": "Bare" })).await.unwrap_err().code, "needs_confirm");
    assert!(!asked.lock().unwrap().iter().any(|m| m == "Download"));

    // The file that goes to the controller has it: not New York, and not 0, 0 in the ocean.
    let (file, run) = (ctx.data_dir("plan").unwrap().join("Bare.c4p"), tokio::spawn(op("load", json!({ "name": "Bare", "confirm": true }))));
    for _ in 0..600 { if file.is_file() || run.is_finished() { break } tokio::time::sleep(std::time::Duration::from_millis(50)).await }
    assert!(file.is_file(), "{:?}", std::fs::read_dir(ctx.data_dir("plan").unwrap()).unwrap().flatten().map(|e| e.path()).collect::<Vec<_>>());
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    run.abort();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&file).unwrap()).unwrap();
    let name = zip.file_names().flatten().find(|n| n.ends_with(".xml")).unwrap().to_string();
    let mut xml = String::new();
    zip.by_name(&name).unwrap().read_to_string(&mut xml).unwrap();
    for part in ["<latitude>39.7525</latitude>", "<longitude>-104.9995</longitude>", "<timezone>America/Denver</timezone>", "<zipcode>80202</zipcode>", "<scale>CELSIUS</scale>"] { assert!(xml.contains(part), "{part} is not in {}", &xml[..xml.len().min(3000)]) }

    // The plan and the house side by side, and one difference taken over.
    let v = ok("differences", json!({ "name": "Bare" })).await;
    assert_eq!((told(&v["rows"]), &v["house"]["name"]), (["house:name", "place:position", "place:city", "place:zip", "place:country", "place:timezone", "place:scale", "room:attic"].map(String::from).to_vec(), &json!("Hill House")));
    let attic = v["rows"].as_array().unwrap().iter().find(|r| r["id"] == "room:attic").unwrap();
    assert_eq!((&attic["send"][0]["op"], &attic["send"][0]["args"], &attic["takes"]), (&json!("add_location"), &json!({ "kind": "room", "parent": 4, "name": "Attic" }), &json!(false)));
    let t = ok("take", json!({ "name": "Bare", "rows": ["place:timezone", "place:position", "room:attic"] })).await;
    assert_eq!((&t["taken"], &t["left"][0]["id"]), (&json!(["place:position", "place:timezone"]), &json!("room:attic")));
    let plan = ok("open", json!({ "name": "Bare" })).await["plan"].clone();
    assert_eq!((&plan["timezone"], &plan["latitude"]), (&json!("America/Denver"), &json!("39.7525")));
    ok("keep", t["undo"][0]["args"].clone()).await;
    assert_eq!(ok("open", json!({ "name": "Bare" })).await["plan"]["timezone"], Value::Null);

    // A house that never had a plan gets one, under its own name, and says that it was made from this controller.
    let v = ok("from_house", json!({})).await;
    assert_eq!((&v["name"], &v["holds"]["rooms"]), (&json!("Hill House"), &json!(2)));
    let made = ok("open", json!({ "name": "Hill House" })).await;
    assert_eq!((&made["loaded"]["made"], &made["loaded"]["controller"], &made["loaded"]["same"]), (&json!(true), &json!("fake-1"), &json!(true)), "{}", made["loaded"]);
    assert_eq!(made["plan"]["floors"], json!([{ "name": "Main", "rooms": ["Kitchen", "Den"] }]));
    assert_eq!(told(&ok("differences", json!({ "name": "Hill House" })).await["rows"]), Vec::<String>::new());
    // Once more does not write over it.
    assert_eq!(ok("from_house", json!({})).await["name"], "Hill House 2");
    assert_eq!(ok("extras_state", json!({ "name": "Hill House" })).await["found"], false);

    // A plan that gets another name takes its house along, unless that has a name of its own.
    ok("rename", json!({ "name": "Hill House", "to": "Lake House" })).await;
    assert_eq!(ok("open", json!({ "name": "Lake House" })).await["plan"]["house"], "Lake House");
    let made = ok("open", json!({ "name": "Lake House" })).await["plan"].clone();
    ok("keep", json!({ "name": "Cabin", "plan": made, "copy_of": "Lake House" })).await;
    assert_eq!(ok("open", json!({ "name": "Cabin" })).await["plan"]["house"], "Cabin");

    // plan/save of a plan that carries programming says, through the op itself, that the saved .c4p does
    // not hold the programming — not only a count. (Regression: the note had been put on save_plan, not save.)
    let scripted = json!({ "house": "Scripted", "floors": [{ "name": "Main", "rooms": ["Kitchen"] }],
        "programming": [{ "on": "Kitchen", "device": 100111, "event": 1, "script": [{ "display": "on" }] }] });
    let saved = ok("save", json!({ "plan": scripted, "to": d.path().join("scripted.c4p").display().to_string(), "replace": true })).await;
    assert!(saved["file"].as_str().is_some(), "the .c4p is written: {saved}");
    assert!(saved["programming_not_in_file"].as_str().is_some_and(|s| s.contains("does NOT contain the house's programming")), "save must say the .c4p has no programming: {saved}");
    // A plain plan with no programming gets no such note.
    let plain = ok("save", json!({ "plan": { "house": "Plain", "floors": [{ "name": "Main", "rooms": ["Kitchen"] }] }, "to": d.path().join("plain.c4p").display().to_string(), "replace": true })).await;
    assert!(plain["programming_not_in_file"].is_null(), "no programming, no note: {plain}");
}

/// A load aimed at the virtual Director must refuse against a real (non-virtual) controller, before anything is sent.
/// The stand-in answers GetDirectorInfo with name "Example" (a real model), not "windows", so it is not virtual.
#[tokio::test(flavor = "multi_thread")]
async fn a_virtual_target_load_refuses_a_real_controller() {
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let (ctx, asked) = stand_in(d.path(), INFO);
    let op = |op: &'static str, a: Value| { let ctx = ctx.clone(); async move { Box::pin(c4_area_plan::dispatch(op, a, &ctx)).await } };
    ctx.director().await.unwrap();
    op("keep", json!({ "name": "Bare", "plan": { "house": "Bare", "floors": [{ "name": "Main", "rooms": ["Kitchen"] }] } })).await.unwrap();

    // target "virtual" against this real controller is refused, even with confirm, and nothing is downloaded.
    let e = op("load", json!({ "name": "Bare", "target": "virtual", "confirm": true })).await.unwrap_err();
    assert_eq!(e.code, "not_virtual", "{}", e.message);
    // A different case is matched the same way — it does NOT fall through to a real load.
    assert_eq!(op("load", json!({ "name": "Bare", "target": "Virtual", "confirm": true })).await.unwrap_err().code, "not_virtual");
    // An unknown target is refused outright, never treated as a real load.
    assert_eq!(op("load", json!({ "name": "Bare", "target": "vrtual", "confirm": true })).await.unwrap_err().code, "bad_target");
    // Not one of those attempts sent a project to the controller.
    assert!(!asked.lock().unwrap().iter().any(|m| m == "Download"), "a refused virtual load must send nothing");

    // A real-controller load (target "real", or none) is NOT blocked by the guard: it reaches the normal confirm stop.
    assert_eq!(op("load", json!({ "name": "Bare", "target": "real" })).await.unwrap_err().code, "needs_confirm");
    assert_eq!(op("load", json!({ "name": "Bare" })).await.unwrap_err().code, "needs_confirm");
}

/// Connecting to a house that was loaded from the example must not put a plan without rooms in front of the example.
/// What any other house carries is kept, as before.
#[tokio::test(flavor = "multi_thread")]
async fn the_example_is_not_hidden_by_what_its_controller_carries() {
    macro_rules! carries { ($name:literal) => { concat!("<project_info><tab name=\"C4XTRAS\"><entry name=\"data\">{\"c4xtras\":1,\"plan\":{\"name\":\"", $name, "\",\"house\":\"", $name, "\"},\"racks\":[{\"name\":\"A\"}]}</entry></tab></project_info>") } }
    for (info, name) in [(carries!("Example House"), None), (carries!("Hill House"), Some("Hill House"))] {
        let dir = tempfile::tempdir().unwrap();
        let (ctx, _) = stand_in(dir.path(), info);
        let call = |op: &'static str, a: Value| { let ctx = ctx.clone(); async move { Box::pin(c4_area_plan::dispatch(op, a, &ctx)).await.unwrap() } };
        let got = call("pull_extras", json!({})).await;
        assert_eq!((&got["found"], &got["kept_as"]), (&json!(true), &json!(name)), "{got}");
        assert_eq!(got["name"], json!(name));
        // The second time it is here already, and the program still learns which plan to compare.
        let again = call("pull_extras", json!({})).await;
        assert_eq!((&again["name"], &again["kept_as"]), (&json!(name), &json!(null)));
        assert_eq!(call("plans", json!({})).await["plans"].as_array().unwrap().len(), usize::from(name.is_some()));
        assert_eq!(call("open", json!({ "name": "Example House" })).await["plan"]["devices"].as_array().unwrap().len(), 39);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plan_from_a_saved_file_needs_no_controller() {
    // #54: from_file reads a saved project (.c4p) by its path and makes the same kind of plan from_house
    // makes from a connected house — no controller, nothing sent anywhere. The .c4p is a zip: its
    // project.xml and driver files are unpacked by their own name only, so a booby-trapped entry whose
    // name climbs out of the folder cannot be written outside it.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });

    let project = "<project>\
        <systemitems><item><id>1</id><name>Hill House</name><type>1</type><itemdata/>\
            <subitems><item><id>9</id><name>Theater</name><type>8</type>\
                <subitems><item><id>100</id><name>Receiver</name><type>6</type>\
                    <subitems><item><id>101</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems>\
                </item></subitems></item></subitems></item></systemitems>\
        <event_mgr><event><deviceid>100111</deviceid><eventid>4</eventid>\
            <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            <codeitem><id>6</id><device>101</device><type>1</type><display>Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
        </event></event_mgr></project>";
    let file = d.path().join("Hill House.c4p");
    {
        let how = zip::write::SimpleFileOptions::default();
        let mut z = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
        z.start_file("project.xml", how).unwrap();
        z.write_all(project.as_bytes()).unwrap();
        // A driver file in a sub-folder: it is used only if it is unpacked by its base name (tv.c4i).
        z.start_file("drivers/tv.c4i", how).unwrap();
        z.write_all(b"<devicedata><config></config></devicedata>").unwrap();
        // Booby-trapped names that must never be written outside the unpack folder: directory climbs,
        // a leading slash, a reserved device name, and the Windows drive-relative `C:` form (which
        // drops the folder when joined on Windows). None may escape, and none may stop project.xml or
        // tv.c4i from being read.
        for bad in ["../zz_c4p_probe_up.c4i", "..\\..\\zz_c4p_probe_up2.c4i", "/zz_c4p_probe_root.c4i",
                    "C:zz_c4p_probe_drv.c4i", "C:zz_c4p_probe_drv.c4z", "drivers/C:zz_c4p_probe_sub.c4z", "CON.c4i"] {
            z.start_file(bad, how).unwrap();
            z.write_all(b"<devicedata></devicedata>").unwrap();
        }
        z.finish().unwrap();
    }

    let v = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": file.to_str().unwrap() }), &ctx)).await
        .unwrap_or_else(|e: AreaError| panic!("from_file: {} {:?}", e.message, e.detail));
    // A plan was made and kept on this computer, with the house's room and its one captured script.
    assert_eq!(v["holds"]["rooms"], json!(1), "{v:#}");
    assert!(v["name"].as_str().is_some_and(|n| !n.is_empty()), "the plan is kept under a name: {v:#}");
    assert!(v["plan"]["programming"].as_array().is_some_and(|a| !a.is_empty()), "the programming was read from the file: {v:#}");
    // The script's owner is in the names block even though no step refers to it (Task B, end to end).
    assert_eq!(v["plan"]["programming names"]["item:100111"]["agent_owner"], json!(true), "{v:#}");
    // Nothing climbed out of the unpack folder. It is a fresh tempdir under the system temp folder, so
    // a successful "../" escape would land one level up, right in the temp folder.
    for leaked in ["zz_c4p_probe_up.c4i", "zz_c4p_probe_up2.c4i", "zz_c4p_probe_root.c4i",
                   "zz_c4p_probe_drv.c4i", "zz_c4p_probe_drv.c4z", "C:zz_c4p_probe_drv.c4i"] {
        assert!(!std::env::temp_dir().join(leaked).exists(), "an entry escaped the unpack folder: {leaked}");
        assert!(!d.path().parent().unwrap().join(leaked).exists(), "an entry escaped above HOME: {leaked}");
    }
    // It is kept, so the ordinary read ops find it by name without a controller.
    let name = v["name"].as_str().unwrap().to_string();
    let open = Box::pin(c4_area_plan::dispatch("open", json!({ "name": name }), &ctx)).await.unwrap();
    assert_eq!(open["plan"]["house"], json!("Hill House"), "the kept plan opens by name: {open:#}");
}

#[tokio::test]
async fn programming_writes_back_into_a_copy_of_a_project() {
    // B1: write a plan's captured programming INTO a copy of a saved project, every reference
    // remapped to that project's own items by name. Here the source and target are the same
    // project (the undo/round-trip case), so every id is found as itself and every step is written,
    // nothing left unmapped. The original file is never changed; a new .c4p is written and re-reads.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });

    // The one event is owned by a real room (Theater, 9) and its step acts on a device the project
    // has (the Receiver part, 101) — so the owner and the step both resolve by name.
    let project = "<project>\
        <systemitems><item><id>1</id><name>Hill House</name><type>1</type><itemdata/>\
            <subitems><item><id>9</id><name>Theater</name><type>8</type>\
                <subitems><item><id>100</id><name>Receiver</name><type>6</type>\
                    <subitems><item><id>101</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems>\
                </item></subitems></item></subitems></item></systemitems>\
        <event_mgr><event><deviceid>9</deviceid><eventid>1</eventid>\
            <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            <codeitem><id>6</id><device>101</device><type>1</type><display>Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
        </event></event_mgr></project>";
    let file = d.path().join("Hill House.c4p");
    {
        let how = zip::write::SimpleFileOptions::default();
        let mut z = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
        z.start_file("project.xml", how).unwrap();
        z.write_all(project.as_bytes()).unwrap();
        z.start_file("drivers/tv.c4i", how).unwrap();
        z.write_all(b"<devicedata><config></config></devicedata>").unwrap();
        z.finish().unwrap();
    }

    let v = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": file.to_str().unwrap() }), &ctx)).await
        .unwrap_or_else(|e: AreaError| panic!("from_file: {} {:?}", e.message, e.detail));
    let plan = v["plan"].clone();
    assert!(plan["programming"].as_array().is_some_and(|a| !a.is_empty()), "the plan carries programming: {v:#}");

    let out = d.path().join("Hill House (with programming).c4p");
    let w = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": file.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await.unwrap_or_else(|e: AreaError| panic!("write_programming: {} {:?}", e.message, e.detail));

    // The honesty line, and that same-project mapping writes every step and leaves none.
    assert_eq!(w["all_accounted"], json!(true), "every captured step is written or listed: {w:#}");
    assert!(w["written"].as_i64().unwrap_or(0) >= 1, "the Receiver step is written: {w:#}");
    assert!(w["not_mapped"].as_array().unwrap().is_empty(), "same project: nothing should be unmapped: {w:#}");
    assert_eq!(out.to_str().unwrap(), w["result_path"].as_str().unwrap());

    // confirm must be set.
    let refused = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": v["plan"], "into": file.to_str().unwrap(), "out": d.path().join("x.c4p").to_str().unwrap() }),
        &ctx,
    )).await;
    assert!(refused.is_err(), "without confirm it must refuse");

    // The result is a valid .c4p whose event_mgr carries the written event; the original is untouched.
    let read_project = |p: &std::path::Path| -> String {
        let mut z = zip::ZipArchive::new(std::fs::File::open(p).unwrap()).unwrap();
        let mut f = z.by_name("project.xml").unwrap();
        let mut s = String::new();
        f.read_to_string(&mut s).unwrap();
        s
    };
    let root = Element::parse(&read_project(&out)).unwrap();
    let mgr = root.child("event_mgr").expect("result has an event_mgr");
    let ev = mgr.children.iter().find(|e| e.name == "event" && e.child_text("deviceid").map(str::trim) == Some("9") && e.child_text("eventid").map(str::trim) == Some("1"))
        .expect("the Theater event is in the result");
    assert!(ev.iter("codeitem").any(|c| c.child_text("device").map(str::trim) == Some("101")), "the remapped step acts on the Receiver (101): {}", ev.to_xml());
    // The driver file beside project.xml is kept in the copy.
    assert!(zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap().by_name("drivers/tv.c4i").is_ok(), "the other files are kept in the copy");
}
