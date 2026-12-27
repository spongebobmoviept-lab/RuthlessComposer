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
/// A house with a script: the Den turns the Lamp on.
const SCRIPTED: &str = "<project_info><tab name=\"notes\"><entry name=\"notes\">Scripted</entry></tab></project_info>";
const LAMP: &str = "<item><id>20</id><name>Lamp</name><type>6</type><itemdata/><subitems><item><id>21</id><name>Lamp</name><type>7</type><itemdata><config_data_file>lamp.c4i</config_data_file></itemdata></item></subitems></item>";
const SCRIPT: &str = "<event_mgr><event><deviceid>11</deviceid><eventid>1</eventid><codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem><codeitem><id>6</id><device>21</device><type>1</type><display>On</display><cmdcond></cmdcond><enabled>True</enabled></codeitem></event></event_mgr>";
fn project(info: &str) -> String {
    let item = |id: u32, ty: u32, name: &str, data: &str, kids: &str| format!("<item><id>{id}</id><name>{name}</name><type>{ty}</type><itemdata>{data}</itemdata><subitems>{kids}</subitems></item>");
    let rooms = item(10, 8, "Kitchen", "", "") + &item(11, 8, "Den", "", if info == SCRIPTED { LAMP } else { "" });
    item(1, 1, "Hill House", &format!("{DATA}{info}"), &item(2, 2, "Home", "", &item(3, 3, "House", "", &item(4, 4, "Main", "", &rooms))))
}
fn answer(text: &str, info: &str, asked: &Mutex<Vec<String>>) -> String {
    let method = Element::parse(text.trim_end_matches('\0')).unwrap().attr("name").unwrap_or("").to_string();
    asked.lock().unwrap().push(method.clone());
    let body = match method.as_str() {
        "GetItems" => format!("<systemitems>{}</systemitems>", project(info)),
        "GetDirectorInfo" => "<directorinfo><name>Example</name><uuid>fake-1</uuid><devId>0</devId></directorinfo>".into(),
        "GetVersionInfo" => "<versions><version name=\"Director\" version=\"9.9.9\" buildtype=\"\" builddate=\"\" buildtime=\"\"/></versions>".into(),
        "Upload" => format!("<currentstate><systemitems>{}</systemitems><bindings/>{}</currentstate>", project(info), if info == SCRIPTED { SCRIPT } else { "" }),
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

/// Build a `.c4p` on disk from a project.xml and a set of driver files.
fn make_c4p(path: &std::path::Path, project: &str, drivers: &[(&str, &[u8])]) {
    let how = zip::write::SimpleFileOptions::default();
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    z.start_file("project.xml", how).unwrap();
    z.write_all(project.as_bytes()).unwrap();
    for (name, bytes) in drivers {
        z.start_file(*name, how).unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap();
}

/// Read a result `.c4p`'s event_mgr and return every (deviceid, eventid) and the device ids each
/// event's steps act on, so a test can assert by number what landed where.
fn events_of(path: &std::path::Path) -> Vec<(i64, i64, Vec<i64>)> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut s = String::new();
    z.by_name("project.xml").unwrap().read_to_string(&mut s).unwrap();
    let root = Element::parse(&s).unwrap();
    root.child("event_mgr").into_iter().flat_map(|m| &m.children).filter(|e| e.name == "event").map(|e| {
        let num = |k: &str| e.child_text(k).and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
        let steps = e.iter("codeitem").filter_map(|c| c.child_text("device").and_then(|t| t.trim().parse::<i64>().ok()).filter(|d| *d != 0)).collect();
        (num("deviceid"), num("eventid"), steps)
    }).collect()
}

#[tokio::test]
async fn programming_writes_back_by_name_into_a_project_whose_numbers_are_shuffled() {
    // THE DECISIVE TEST (B1). The target has the SAME structure and names as the source, but every id
    // is a different one — a permutation. If write-back kept any source number, a step would land on
    // whatever item holds that number in the target (e.g. the Receiver's 21 is the Theater room in the
    // target). So we assert BY NAME that every written step, owner and event-trigger lands on the
    // RIGHT target item, and that NO source number survives. Read-back verification must pass.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });

    // Source: Theater(10) with Receiver(20>21, tv.c4i) and Amp(30>31, amp.c4i), a project variable
    // Level(50). A room event runs both devices; a variable event (triggered by Level) runs the Receiver.
    let source = "<project>\
        <systemitems><item><id>1</id><name>Hill House</name><type>1</type><itemdata/><subitems>\
            <item><id>10</id><name>Theater</name><type>8</type><subitems>\
                <item><id>20</id><name>Receiver</name><type>6</type><subitems>\
                    <item><id>21</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
                <item><id>30</id><name>Amp</name><type>6</type><subitems>\
                    <item><id>31</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
            </subitems></item></subitems></item></systemitems>\
        <variables><variable deviceid=\"100001\" variableid=\"50\" name=\"Level\" type=\"2\">0</variable></variables>\
        <event_mgr>\
            <event><deviceid>10</deviceid><eventid>1</eventid>\
                <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
                <codeitem><id>6</id><device>21</device><type>1</type><display>Receiver Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
                <codeitem><id>7</id><device>31</device><type>1</type><display>Amp Play</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            </event>\
            <event><deviceid>100001</deviceid><eventid>50</eventid>\
                <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
                <codeitem><id>8</id><device>21</device><type>1</type><display>Receiver Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            </event>\
        </event_mgr></project>";
    let src_file = d.path().join("source.c4p");
    make_c4p(&src_file, source, &[("drivers/tv.c4i", b"<devicedata><config></config></devicedata>"), ("drivers/amp.c4i", b"<devicedata><config></config></devicedata>")]);

    let v = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": src_file.to_str().unwrap() }), &ctx)).await
        .unwrap_or_else(|e: AreaError| panic!("from_file: {} {:?}", e.message, e.detail));
    let plan = v["plan"].clone();

    // Target: SAME names, a permutation of the ids. Theater=31, Receiver dev=50 part=10, Amp dev=21
    // part=30, Level=20. Its event_mgr is empty — we are writing programming into it.
    let target = "<project>\
        <systemitems><item><id>1</id><name>Hill House</name><type>1</type><itemdata/><subitems>\
            <item><id>31</id><name>Theater</name><type>8</type><subitems>\
                <item><id>50</id><name>Receiver</name><type>6</type><subitems>\
                    <item><id>10</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
                <item><id>21</id><name>Amp</name><type>6</type><subitems>\
                    <item><id>30</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
            </subitems></item></subitems></item></systemitems>\
        <variables><variable deviceid=\"100001\" variableid=\"20\" name=\"Level\" type=\"2\">0</variable></variables>\
        <event_mgr></event_mgr></project>";
    let tgt_file = d.path().join("target.c4p");
    make_c4p(&tgt_file, target, &[("drivers/tv.c4i", b"<devicedata><config></config></devicedata>"), ("drivers/amp.c4i", b"<devicedata><config></config></devicedata>")]);

    let out = d.path().join("target (with programming).c4p");
    let w = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": tgt_file.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await.unwrap_or_else(|e: AreaError| panic!("write_programming: {} {:?}", e.message, e.detail));

    assert_eq!(w["verified"], json!(true), "the result was read back and checked: {w:#}");
    assert_eq!(w["all_accounted"], json!(true), "every captured step is written or listed: {w:#}");
    assert!(w["not_mapped"].as_array().unwrap().is_empty(), "every name is in the target, so nothing is left: {w:#}");
    assert_eq!(w["written"].as_i64().unwrap(), 3, "all three steps written: {w:#}");

    // BY NAME: the room event is on the TARGET's Theater (31), not the source's 10; its steps act on
    // the TARGET's Receiver part (10) and Amp part (30), never on the source's 21/31.
    let evs = events_of(&out);
    let room = evs.iter().find(|(_, e, _)| *e == 1).expect("the room event is in the result");
    assert_eq!(room.0, 31, "owner is the target's Theater room (31), not the source's 10: {evs:?}");
    let mut steps = room.2.clone(); steps.sort();
    assert_eq!(steps, vec![10, 30], "steps land on the target's Receiver (10) and Amp (30), not 21/31: {evs:?}");

    // #3: the variable-triggered event's number is the TARGET's Level id (20), not the source's 50.
    let var_ev = evs.iter().find(|(d, _, _)| *d == 100001).expect("the variable event is in the result");
    assert_eq!(var_ev.1, 20, "the event is triggered by the target's Level variable (20), not 50: {evs:?}");
    assert_eq!(var_ev.2, vec![10], "its step acts on the target's Receiver (10): {evs:?}");

    // No source number may survive anywhere in the written events.
    for (dev, ev, steps) in &evs {
        assert_ne!(*dev, 10, "the source room id 10 must not be kept as an owner: {evs:?}");
        assert!(!(*dev == 100001 && *ev == 50), "the source variable id 50 must not be kept as an event: {evs:?}");
        assert!(!steps.contains(&21) && !steps.contains(&31), "no step may keep a source id (21/31): {evs:?}");
    }
}

#[tokio::test]
async fn write_back_leaves_out_a_step_whose_device_is_not_in_the_target_and_stays_honest() {
    // When a device the source uses is not in the target, its step is LEFT OUT (never forced onto a
    // wrong number), reported with its text, and the honest count still balances. The steps that do
    // resolve are still written.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });

    let source = "<project>\
        <systemitems><item><id>1</id><name>Hill House</name><type>1</type><itemdata/><subitems>\
            <item><id>10</id><name>Theater</name><type>8</type><subitems>\
                <item><id>20</id><name>Receiver</name><type>6</type><subitems>\
                    <item><id>21</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
                <item><id>30</id><name>Amp</name><type>6</type><subitems>\
                    <item><id>31</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
            </subitems></item></subitems></item></systemitems>\
        <event_mgr><event><deviceid>10</deviceid><eventid>1</eventid>\
            <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            <codeitem><id>6</id><device>21</device><type>1</type><display>Receiver Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            <codeitem><id>7</id><device>31</device><type>1</type><display>Amp Play</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
        </event></event_mgr></project>";
    let src_file = d.path().join("source.c4p");
    make_c4p(&src_file, source, &[("drivers/tv.c4i", b"<x/>"), ("drivers/amp.c4i", b"<x/>")]);
    let plan = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": src_file.to_str().unwrap() }), &ctx)).await.unwrap()["plan"].clone();

    // Target has the Theater and Receiver but NO Amp.
    let target = "<project>\
        <systemitems><item><id>1</id><name>Hill House</name><type>1</type><itemdata/><subitems>\
            <item><id>31</id><name>Theater</name><type>8</type><subitems>\
                <item><id>50</id><name>Receiver</name><type>6</type><subitems>\
                    <item><id>10</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
            </subitems></item></subitems></item></systemitems>\
        <event_mgr></event_mgr></project>";
    let tgt_file = d.path().join("target.c4p");
    make_c4p(&tgt_file, target, &[("drivers/tv.c4i", b"<x/>")]);

    let out = d.path().join("out.c4p");
    let w = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": tgt_file.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await.unwrap_or_else(|e: AreaError| panic!("write_programming: {} {:?}", e.message, e.detail));

    assert_eq!(w["written"].as_i64().unwrap(), 1, "only the Receiver step is written: {w:#}");
    assert_eq!(w["all_accounted"], json!(true), "the count balances: 2 captured = 1 written + 1 left out: {w:#}");
    let nm = w["not_mapped"].as_array().unwrap();
    assert_eq!(nm.len(), 1, "exactly one step left out: {w:#}");
    assert!(nm[0]["step"].as_str().unwrap_or("").contains("Amp"), "the left-out step carries its text: {w:#}");
    assert!(nm[0]["reason"].as_str().unwrap_or("").contains("Amp"), "and a plain reason naming what was missing: {w:#}");
    // The written step landed on the target's Receiver part (10), never the missing Amp.
    let evs = events_of(&out);
    let room = evs.iter().find(|(_, e, _)| *e == 1).expect("the room event is written");
    assert_eq!(room.2, vec![10], "only the Receiver step, on the target's 10: {evs:?}");
}

#[tokio::test]
async fn write_back_never_writes_over_the_original_or_an_existing_file() {
    // Data-loss guards: the original is never opened for writing (even by a differently-cased or
    // relative path to it), and an existing output is not clobbered without an explicit flag.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });

    let project = "<project>\
        <systemitems><item><id>1</id><name>Hill House</name><type>1</type><itemdata/><subitems>\
            <item><id>9</id><name>Theater</name><type>8</type><subitems>\
                <item><id>100</id><name>Receiver</name><type>6</type><subitems>\
                    <item><id>101</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
            </subitems></item></subitems></item></systemitems>\
        <event_mgr><event><deviceid>9</deviceid><eventid>1</eventid>\
            <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
            <codeitem><id>6</id><device>101</device><type>1</type><display>Press</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>\
        </event></event_mgr></project>";
    let file = d.path().join("Hill House.c4p");
    make_c4p(&file, project, &[("drivers/tv.c4i", b"<x/>")]);
    let before = std::fs::read(&file).unwrap();
    let plan = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": file.to_str().unwrap() }), &ctx)).await.unwrap()["plan"].clone();

    // out == into by a RELATIVE path to the same file: must refuse, original untouched.
    let rel = d.path().join("sub").join("..").join("Hill House.c4p");
    std::fs::create_dir_all(d.path().join("sub")).unwrap();
    let refused = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": file.to_str().unwrap(), "out": rel.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await;
    assert!(refused.is_err(), "writing over the original (via a relative path) must be refused");
    assert_eq!(std::fs::read(&file).unwrap(), before, "the original is byte-for-byte untouched");

    // An existing out is not overwritten without the flag, then is with it.
    let out = d.path().join("out.c4p");
    std::fs::write(&out, b"keep me").unwrap();
    let no = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": file.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await;
    assert!(no.is_err(), "an existing output must not be clobbered without overwrite:true");
    assert_eq!(std::fs::read(&out).unwrap(), b"keep me", "the existing file is left as it was");
    let yes = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": file.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true, "overwrite": true }),
        &ctx,
    )).await;
    assert!(yes.is_ok(), "with overwrite:true it may replace: {:?}", yes.err());
    assert_ne!(std::fs::read(&out).unwrap(), b"keep me", "the file was replaced with the result");
}

// A command step on a device, as a project.xml codeitem (siblings of the shell).
fn cmd(id: i64, device: i64, display: &str) -> String {
    format!("<codeitem><id>{id}</id><device>{device}</device><type>1</type><display>{display}</display><cmdcond></cmdcond><enabled>True</enabled></codeitem>")
}

#[tokio::test]
async fn the_else_of_a_dropped_if_is_listed_not_lost() {
    // Honesty: when an If is left out because its condition points at a device the target lacks, the
    // Else that goes with it (and everything inside both) is counted as left out — never silently
    // dropped. captured must equal written + listed, Else included.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });

    // Source: Receiver, Amp and Fan. The event runs the Receiver, then "If Fan ... else ...".
    let shell = "<codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>";
    let iff = format!("<codeitem><id>5</id><device>41</device><type>2</type><display>If Fan is on</display><cmdcond></cmdcond><enabled>True</enabled><subitems>{}</subitems></codeitem>", cmd(6, 21, "Then Receiver"));
    let els = format!("<codeitem><id>7</id><device>0</device><type>4</type><display>Else</display><cmdcond></cmdcond><enabled>True</enabled><subitems>{}</subitems></codeitem>", cmd(8, 31, "Else Amp"));
    let source = format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>10</id><name>Theater</name><type>8</type><subitems>\
            <item><id>20</id><name>Receiver</name><type>6</type><subitems><item><id>21</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
            <item><id>30</id><name>Amp</name><type>6</type><subitems><item><id>31</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
            <item><id>40</id><name>Fan</name><type>6</type><subitems><item><id>41</id><name>Fan</name><type>7</type><itemdata><config_data_file>fan.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item></subitems></item></systemitems>\
        <event_mgr><event><deviceid>10</deviceid><eventid>1</eventid>{shell}{}{iff}{els}</event></event_mgr></project>", cmd(4, 21, "Receiver on"));
    let src_file = d.path().join("source.c4p");
    make_c4p(&src_file, &source, &[("drivers/tv.c4i", b"<x/>"), ("drivers/amp.c4i", b"<x/>"), ("drivers/fan.c4i", b"<x/>")]);
    let plan = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": src_file.to_str().unwrap() }), &ctx)).await.unwrap()["plan"].clone();

    // Target has the Receiver and Amp but NO Fan, so the If (and its Else) cannot be placed.
    let target = "<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>31</id><name>Theater</name><type>8</type><subitems>\
            <item><id>50</id><name>Receiver</name><type>6</type><subitems><item><id>10</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
            <item><id>21</id><name>Amp</name><type>6</type><subitems><item><id>30</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item></subitems></item></systemitems><event_mgr></event_mgr></project>";
    let tgt_file = d.path().join("target.c4p");
    make_c4p(&tgt_file, target, &[("drivers/tv.c4i", b"<x/>"), ("drivers/amp.c4i", b"<x/>")]);

    let out = d.path().join("out.c4p");
    let w = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": tgt_file.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await.unwrap_or_else(|e: AreaError| panic!("write_programming: {} {:?}", e.message, e.detail));

    assert_eq!(w["captured"].as_i64().unwrap(), 5, "1 command + If(+then) + Else(+step) = 5 steps: {w:#}");
    assert_eq!(w["written"].as_i64().unwrap(), 1, "only the first command survives: {w:#}");
    assert_eq!(w["all_accounted"], json!(true), "captured == written + listed, Else included: {w:#}");
    let nm = w["not_mapped"].as_array().unwrap();
    let listed: i64 = nm.iter().map(|n| n["steps"].as_i64().unwrap_or(0)).sum();
    assert_eq!(listed, 4, "the If AND its Else AND both their steps are listed (4): {w:#}");
}

#[tokio::test]
async fn agent_and_variable_programming_maps_by_name_across_a_shuffled_project() {
    // #1 + #2 + variable target: an agent (the Scheduler) is matched to the target's agent of the same
    // KIND by its driver, a schedule ENTRY is matched by name, and a step that sets a project variable
    // is pointed at that variable in the target — all across a project whose ids are different.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });

    let sched = |id: i64, entry: i64| format!("<item><id>{id}</id><name>Scheduler</name><type>9</type><itemdata><config_data_file>control4_agent_scheduler.c4i</config_data_file></itemdata>\
        <state_values><state_value name=\"entry_data\"><schedule><entry><eventid>{entry}</eventid><description>Sunset</description></entry></schedule></state_value></state_values></item>");
    let setvar = |id: i64, var: i64| format!("<codeitem><id>{id}</id><device>100001</device><type>1</type><display>Set Level</display><cmdcond><devicecommand owneridtype=\"variable\" owneriditem=\"{var}\"><command>SET</command><params></params></devicecommand></cmdcond><enabled>True</enabled></codeitem>");
    let shell = "<codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>";

    // Source: Theater>Receiver, a Scheduler (71) with a "Sunset" entry (eventid 5), variable Level (401).
    // The schedule event runs the Receiver and sets Level.
    let source = format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>10</id><name>Theater</name><type>8</type><subitems>\
            <item><id>20</id><name>Receiver</name><type>6</type><subitems><item><id>21</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item>{}</subitems></item></systemitems>\
        <variables><variable deviceid=\"100001\" variableid=\"401\" name=\"Level\" type=\"2\">0</variable></variables>\
        <event_mgr><event><deviceid>71</deviceid><eventid>5</eventid>{shell}{}{}</event></event_mgr></project>", sched(71, 5), cmd(6, 21, "Receiver on"), setvar(9, 401));
    let src_file = d.path().join("source.c4p");
    make_c4p(&src_file, &source, &[("drivers/tv.c4i", b"<x/>")]);
    let plan = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": src_file.to_str().unwrap() }), &ctx)).await
        .unwrap_or_else(|e: AreaError| panic!("from_file: {} {:?}", e.message, e.detail))["plan"].clone();

    // Target: SAME names, shuffled ids. Scheduler 99 with its "Sunset" entry at eventid 77, Level 402.
    let target = format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>31</id><name>Theater</name><type>8</type><subitems>\
            <item><id>50</id><name>Receiver</name><type>6</type><subitems><item><id>10</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item>{}</subitems></item></systemitems>\
        <variables><variable deviceid=\"100001\" variableid=\"402\" name=\"Level\" type=\"2\">0</variable></variables>\
        <event_mgr></event_mgr></project>", sched(99, 77));
    let tgt_file = d.path().join("target.c4p");
    make_c4p(&tgt_file, &target, &[("drivers/tv.c4i", b"<x/>")]);

    let out = d.path().join("out.c4p");
    let w = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": tgt_file.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await.unwrap_or_else(|e: AreaError| panic!("write_programming: {} {:?}", e.message, e.detail));

    assert_eq!(w["verified"], json!(true), "read back and checked: {w:#}");
    assert_eq!(w["all_accounted"], json!(true), "{w:#}");
    assert!(w["not_mapped"].as_array().unwrap().is_empty(), "every agent, entry and variable is in the target: {w:#}");
    assert_eq!(w["written"].as_i64().unwrap(), 2, "the Receiver step and the Set-Level step: {w:#}");

    let evs = events_of(&out);
    let ev = evs.iter().find(|(dev, _, _)| *dev == 99).expect("the event is owned by the target's Scheduler (99)");
    assert_eq!(ev.1, 77, "its trigger is the 'Sunset' entry at the target's id (77), not 5: {evs:?}");
    assert!(ev.2.contains(&10), "a step runs the target's Receiver (10): {evs:?}");
    // The set-variable step points at Level's target number (402), never the source's 401.
    let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
    let mut s = String::new();
    z.by_name("project.xml").unwrap().read_to_string(&mut s).unwrap();
    assert!(s.contains("owneriditem=\"402\""), "the Set-Level step uses the target variable 402");
    assert!(!s.contains("owneriditem=\"401\""), "no source variable number 401 survives");
}

#[tokio::test]
async fn same_house_write_back_leaves_nothing_out() {
    // Vitrea's gate: writing a house's programming back into the SAME house must leave NOTHING out —
    // every device, agent, entry and variable is present, so every step must write.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });

    let sched = "<item><id>71</id><name>Scheduler</name><type>9</type><itemdata><config_data_file>control4_agent_scheduler.c4i</config_data_file></itemdata>\
        <state_values><state_value name=\"entry_data\"><schedule><entry><eventid>5</eventid><description>Sunset</description></entry></schedule></state_value></state_values></item>";
    let shell = "<codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>";
    let setvar = "<codeitem><id>9</id><device>100001</device><type>1</type><display>Set Level</display><cmdcond><devicecommand owneridtype=\"variable\" owneriditem=\"401\"><command>SET</command><params></params></devicecommand></cmdcond><enabled>True</enabled></codeitem>";
    let project = format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>10</id><name>Theater</name><type>8</type><subitems>\
            <item><id>20</id><name>Receiver</name><type>6</type><subitems><item><id>21</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item>{sched}</subitems></item></systemitems>\
        <variables><variable deviceid=\"100001\" variableid=\"401\" name=\"Level\" type=\"2\">0</variable></variables>\
        <event_mgr>\
            <event><deviceid>10</deviceid><eventid>1</eventid>{shell}{}</event>\
            <event><deviceid>71</deviceid><eventid>5</eventid>{shell}{}{setvar}</event>\
        </event_mgr></project>", cmd(4, 21, "Receiver on"), cmd(6, 21, "Receiver on"));
    let file = d.path().join("house.c4p");
    make_c4p(&file, &project, &[("drivers/tv.c4i", b"<x/>")]);
    let plan = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": file.to_str().unwrap() }), &ctx)).await
        .unwrap_or_else(|e: AreaError| panic!("from_file: {} {:?}", e.message, e.detail))["plan"].clone();

    // Write back into a byte-identical copy of the same house.
    let into = d.path().join("house-copy.c4p");
    std::fs::copy(&file, &into).unwrap();
    let out = d.path().join("house-out.c4p");
    let w = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": into.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await.unwrap_or_else(|e: AreaError| panic!("write_programming: {} {:?}", e.message, e.detail));

    assert!(w["not_mapped"].as_array().unwrap().is_empty(), "same house: NOTHING may be left out: {w:#}");
    assert_eq!(w["written"], w["captured"], "every captured step is written: {w:#}");
    assert_eq!(w["all_accounted"], json!(true), "{w:#}");
}

/// A custom-buttons agent with two buttons of the SAME leaf name on different screens.
fn buttons(id: i64, a_screen: &str, a_id: i64, a_name: &str, b_screen: &str, b_id: i64, b_name: &str) -> String {
    format!("<item><id>{id}</id><name>Custom Buttons</name><type>9</type><itemdata><config_data_file>control4_agent_custombuttons.c4i</config_data_file></itemdata>\
        <state>\
            <screen><name>{a_screen}</name><button><id>{a_id}</id><name>{a_name}</name></button></screen>\
            <screen><name>{b_screen}</name><button><id>{b_id}</id><name>{b_name}</name></button></screen>\
        </state></item>")
}

#[tokio::test]
async fn two_custom_buttons_of_one_name_land_on_the_right_screens() {
    // FIX 1a: two Custom Buttons both named "Normal" on different screens. The leaf name alone cannot
    // tell them apart (that is how one once spliced over the other); SCREEN + name makes each unique,
    // so each button event must land on the RIGHT target button, and nothing collapses.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });
    let shell = "<codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>";

    // Source: Receiver + Amp, a buttons agent (60) with Living/Normal (11) and Kitchen/Normal (12).
    // The Living button runs the Receiver; the Kitchen button runs the Amp.
    let source = format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>10</id><name>Theater</name><type>8</type><subitems>\
            <item><id>20</id><name>Receiver</name><type>6</type><subitems><item><id>21</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
            <item><id>30</id><name>Amp</name><type>6</type><subitems><item><id>31</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item>{}</subitems></item></systemitems>\
        <event_mgr>\
            <event><deviceid>60</deviceid><eventid>11</eventid>{shell}{}</event>\
            <event><deviceid>60</deviceid><eventid>12</eventid>{shell}{}</event>\
        </event_mgr></project>", buttons(60, "Living", 11, "Normal", "Kitchen", 12, "Normal"), cmd(6, 21, "Receiver"), cmd(7, 31, "Amp"));
    let src_file = d.path().join("source.c4p");
    make_c4p(&src_file, &source, &[("drivers/tv.c4i", b"<x/>"), ("drivers/amp.c4i", b"<x/>")]);
    let plan = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": src_file.to_str().unwrap() }), &ctx)).await
        .unwrap_or_else(|e: AreaError| panic!("from_file: {} {:?}", e.message, e.detail))["plan"].clone();

    // Target: SAME names and screens, all ids shuffled. Buttons agent 90: Living/Normal=500, Kitchen/Normal=600.
    let target = format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>31</id><name>Theater</name><type>8</type><subitems>\
            <item><id>50</id><name>Receiver</name><type>6</type><subitems><item><id>10</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
            <item><id>21</id><name>Amp</name><type>6</type><subitems><item><id>30</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item>{}</subitems></item></systemitems><event_mgr></event_mgr></project>", buttons(90, "Living", 500, "Normal", "Kitchen", 600, "Normal"));
    let tgt_file = d.path().join("target.c4p");
    make_c4p(&tgt_file, &target, &[("drivers/tv.c4i", b"<x/>"), ("drivers/amp.c4i", b"<x/>")]);

    let out = d.path().join("out.c4p");
    let w = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": tgt_file.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await.unwrap_or_else(|e: AreaError| panic!("write_programming: {} {:?}", e.message, e.detail));

    assert_eq!(w["verified"], json!(true), "read back and checked: {w:#}");
    assert_eq!(w["all_accounted"], json!(true), "{w:#}");
    assert!(w["not_mapped"].as_array().unwrap().is_empty(), "both buttons disambiguate, so nothing is left out: {w:#}");
    assert_eq!(w["written"].as_i64().unwrap(), 2, "both button events written, neither collapsed: {w:#}");

    let evs = events_of(&out);
    // Living/Normal (target 500) runs the Receiver (target part 10); Kitchen/Normal (600) runs the Amp (30).
    let living = evs.iter().find(|(dev, ev, _)| *dev == 90 && *ev == 500).expect("the Living/Normal button is at the target's id 500");
    assert_eq!(living.2, vec![10], "Living/Normal runs the target Receiver (10): {evs:?}");
    let kitchen = evs.iter().find(|(dev, ev, _)| *dev == 90 && *ev == 600).expect("the Kitchen/Normal button is at the target's id 600");
    assert_eq!(kitchen.2, vec![30], "Kitchen/Normal runs the target Amp (30): {evs:?}");
    // No source button id survives as an event number.
    for (dev, ev, _) in &evs { assert!(!(*dev == 90 && (*ev == 11 || *ev == 12)), "no source button id (11/12) is kept: {evs:?}"); }
}

#[tokio::test]
async fn truly_ambiguous_custom_buttons_are_listed_not_guessed() {
    // FIX 1b + 1c: when SCREEN + name is STILL not unique in the target (two "Normal" buttons on one
    // "Main" screen), write-back must NOT guess which one — it lists both events, writes neither, and
    // stays honest. No step is silently overwritten.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });
    let shell = "<codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>";

    // Source: two buttons on DIFFERENT screens (so capture tells them apart), each runs a device.
    let source = format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>10</id><name>Theater</name><type>8</type><subitems>\
            <item><id>20</id><name>Receiver</name><type>6</type><subitems><item><id>21</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
            <item><id>30</id><name>Amp</name><type>6</type><subitems><item><id>31</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item>{}</subitems></item></systemitems>\
        <event_mgr>\
            <event><deviceid>60</deviceid><eventid>11</eventid>{shell}{}</event>\
            <event><deviceid>60</deviceid><eventid>12</eventid>{shell}{}</event>\
        </event_mgr></project>", buttons(60, "Living", 11, "Normal", "Kitchen", 12, "Normal"), cmd(6, 21, "Receiver"), cmd(7, 31, "Amp"));
    let src_file = d.path().join("source.c4p");
    make_c4p(&src_file, &source, &[("drivers/tv.c4i", b"<x/>"), ("drivers/amp.c4i", b"<x/>")]);
    let plan = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": src_file.to_str().unwrap() }), &ctx)).await
        .unwrap_or_else(|e: AreaError| panic!("from_file: {} {:?}", e.message, e.detail))["plan"].clone();

    // Target: BOTH buttons on the SAME "Main" screen, both named "Normal" — genuinely ambiguous.
    let target = format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>31</id><name>Theater</name><type>8</type><subitems>\
            <item><id>50</id><name>Receiver</name><type>6</type><subitems><item><id>10</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
            <item><id>21</id><name>Amp</name><type>6</type><subitems><item><id>30</id><name>Amp</name><type>7</type><itemdata><config_data_file>amp.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item>{}</subitems></item></systemitems><event_mgr></event_mgr></project>", buttons(90, "Main", 500, "Normal", "Main", 600, "Normal"));
    let tgt_file = d.path().join("target.c4p");
    make_c4p(&tgt_file, &target, &[("drivers/tv.c4i", b"<x/>"), ("drivers/amp.c4i", b"<x/>")]);

    let out = d.path().join("out.c4p");
    let w = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": tgt_file.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await.unwrap_or_else(|e: AreaError| panic!("write_programming: {} {:?}", e.message, e.detail));

    assert_eq!(w["verified"], json!(true), "{w:#}");
    assert_eq!(w["all_accounted"], json!(true), "ambiguous entries are listed, so the count still balances: {w:#}");
    assert_eq!(w["written"].as_i64().unwrap(), 0, "neither ambiguous button is guessed at: {w:#}");
    let nm = w["not_mapped"].as_array().unwrap();
    assert_eq!(nm.len(), 2, "BOTH ambiguous button events are listed, not silently dropped: {w:#}");
    assert!(events_of(&out).iter().all(|(dev, _, _)| *dev != 90), "no button event is written to the ambiguous target agent: {w:#}");
}

#[tokio::test]
async fn a_timer_triggered_event_remaps_its_number_by_name() {
    // FIX 2: a timer-triggered event carries 100000 + the timer id (timer 1 -> event 100001). Write-back
    // must strip the offset, find the timer BY NAME in the target, and re-add the offset with the
    // target timer's id — across different timer ids.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });
    let shell = "<codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>";
    let timer = |id: i64, tid: i64, name: &str| format!("<item><id>{id}</id><name>Timers</name><type>9</type><itemdata><config_data_file>control4_agent_timer.c4i</config_data_file></itemdata>\
        <state><timer id=\"{tid}\" name=\"{name}\"></timer></state></item>");

    // Source: a timer agent (70) whose "Morning" timer has id 1, so its event is 100001; it runs the Receiver.
    let source = format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>10</id><name>Theater</name><type>8</type><subitems>\
            <item><id>20</id><name>Receiver</name><type>6</type><subitems><item><id>21</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item>{}</subitems></item></systemitems>\
        <event_mgr><event><deviceid>70</deviceid><eventid>100001</eventid>{shell}{}</event></event_mgr></project>", timer(70, 1, "Morning"), cmd(6, 21, "Receiver"));
    let src_file = d.path().join("source.c4p");
    make_c4p(&src_file, &source, &[("drivers/tv.c4i", b"<x/>")]);
    let plan = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": src_file.to_str().unwrap() }), &ctx)).await
        .unwrap_or_else(|e: AreaError| panic!("from_file: {} {:?}", e.message, e.detail))["plan"].clone();

    // Target: SAME names, shuffled ids. Timer agent 88, its "Morning" timer has id 7 -> event 100007.
    let target = format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>31</id><name>Theater</name><type>8</type><subitems>\
            <item><id>50</id><name>Receiver</name><type>6</type><subitems><item><id>10</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item>{}</subitems></item></systemitems><event_mgr></event_mgr></project>", timer(88, 7, "Morning"));
    let tgt_file = d.path().join("target.c4p");
    make_c4p(&tgt_file, &target, &[("drivers/tv.c4i", b"<x/>")]);

    let out = d.path().join("out.c4p");
    let w = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": tgt_file.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await.unwrap_or_else(|e: AreaError| panic!("write_programming: {} {:?}", e.message, e.detail));

    assert_eq!(w["verified"], json!(true), "read back and checked: {w:#}");
    assert_eq!(w["all_accounted"], json!(true), "{w:#}");
    assert!(w["not_mapped"].as_array().unwrap().is_empty(), "the timer is in the target, so nothing is left out: {w:#}");

    let evs = events_of(&out);
    let ev = evs.iter().find(|(dev, _, _)| *dev == 88).expect("the event is owned by the target's timer agent (88)");
    assert_eq!(ev.1, 100007, "100000 + the TARGET 'Morning' timer id (7), not the source's 100001: {evs:?}");
    assert_eq!(ev.2, vec![10], "the timer step runs the target Receiver (10): {evs:?}");
    for (_, e, _) in &evs { assert_ne!(*e, 100001, "the source timer event number 100001 must not survive: {evs:?}"); }
}

#[tokio::test]
async fn a_driver_variable_is_recovered_by_name_when_the_target_has_no_driver_files() {
    // FIX 3: a driver's own variable is re-found BY NAME at the same device/part. The old file-identity
    // check lost it entirely when the target carried no driver files; the project still lists the
    // variable, so a name match recovers it with the target's own number.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });
    let shell = "<codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem>";
    // A step that sets the driver variable "Volume" (id {var}) on the Receiver part ({part}).
    let setvar = |id: i64, part: i64, var: i64| format!("<codeitem><id>{id}</id><device>{part}</device><type>1</type><display>Set Volume</display><cmdcond><devicecommand owneridtype=\"variable\" owneriditem=\"{var}\"><command>SET</command><params></params></devicecommand></cmdcond><enabled>True</enabled></codeitem>");

    // Source: Receiver part 21 with a driver variable "Volume" (300). The room event sets it.
    let source = format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>10</id><name>Theater</name><type>8</type><subitems>\
            <item><id>20</id><name>Receiver</name><type>6</type><subitems><item><id>21</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item></subitems></item></systemitems>\
        <variables><variable deviceid=\"21\" variableid=\"300\" name=\"Volume\" type=\"2\">0</variable></variables>\
        <event_mgr><event><deviceid>10</deviceid><eventid>1</eventid>{shell}{}</event></event_mgr></project>", setvar(6, 21, 300));
    let src_file = d.path().join("source.c4p");
    make_c4p(&src_file, &source, &[("drivers/tv.c4i", b"<x/>")]);
    let plan = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": src_file.to_str().unwrap() }), &ctx)).await
        .unwrap_or_else(|e: AreaError| panic!("from_file: {} {:?}", e.message, e.detail))["plan"].clone();

    // Target: SAME names, shuffled ids. Receiver part is 10, its "Volume" variable is 777. NO driver
    // files are in the .c4p — the variable lives only in project.xml, so only a name match can find it.
    let target = "<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems>\
        <item><id>31</id><name>Theater</name><type>8</type><subitems>\
            <item><id>50</id><name>Receiver</name><type>6</type><subitems><item><id>10</id><name>Receiver</name><type>7</type><itemdata><config_data_file>tv.c4i</config_data_file></itemdata></item></subitems></item>\
        </subitems></item></subitems></item></systemitems>\
        <variables><variable deviceid=\"10\" variableid=\"777\" name=\"Volume\" type=\"2\">0</variable></variables>\
        <event_mgr></event_mgr></project>";
    let tgt_file = d.path().join("target.c4p");
    make_c4p(&tgt_file, target, &[]); // NO driver files

    let out = d.path().join("out.c4p");
    let w = Box::pin(c4_area_plan::dispatch(
        "write_programming",
        json!({ "plan": plan, "into": tgt_file.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true }),
        &ctx,
    )).await.unwrap_or_else(|e: AreaError| panic!("write_programming: {} {:?}", e.message, e.detail));

    assert_eq!(w["verified"], json!(true), "read back and checked: {w:#}");
    assert_eq!(w["all_accounted"], json!(true), "{w:#}");
    assert!(w["not_mapped"].as_array().unwrap().is_empty(), "the variable is found by name though no driver files are present: {w:#}");

    // The step points at the TARGET's Volume number (777), never the source's 300.
    let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
    let mut s = String::new();
    z.by_name("project.xml").unwrap().read_to_string(&mut s).unwrap();
    assert!(s.contains("owneriditem=\"777\""), "the Set-Volume step uses the target variable 777: {s}");
    assert!(!s.contains("owneriditem=\"300\""), "no source variable number 300 survives: {s}");
}

/// Every place on this computer that a text names. Temporary folders of a test lie below one of these.
fn paths(v: &Value, dir: &std::path::Path) -> bool { let t = v.to_string(); t.contains("programming source") || t.contains(&dir.display().to_string()) }

/// The worker threads of the program have 16 MB each, and a house that is read with its driver files needs more than the 2 MB of a test.
#[test]
fn plans_with_programming_go_through_check_save_compare_and_differences() {
    let run = || tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(checked_saved_compared());
    std::thread::Builder::new().stack_size(16 << 20).spawn(run).unwrap().join().unwrap();
}
async fn checked_saved_compared() {
    // 0.2.24 wrote the path of the saved project into the plan, and then its own ops refused the plan for it.
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let (ctx, asked) = stand_in(d.path(), SCRIPTED);
    let op = |op: &'static str, a: Value| { let ctx = ctx.clone(); async move { Box::pin(c4_area_plan::dispatch(op, a, &ctx)).await } };
    let ok = |name: &'static str, a: Value| { let f = op(name, a); Box::pin(async move { f.await.unwrap_or_else(|e: AreaError| panic!("{name}: {} {:?}", e.message, e.detail)) }) };
    ctx.director().await.unwrap();
    let file = d.path().join("Lake.c4p");
    make_c4p(&file, &format!("<project><systemitems>{}</systemitems>{SCRIPT}</project>", project(SCRIPTED)), &[("drivers/lamp.c4i", b"<devicedata><config></config></devicedata>")]);
    let path = file.to_str().unwrap();

    for (which, v) in [("from_file", ok("from_file", json!({ "path": path, "name": "Lake" })).await), ("from_house", ok("from_house", json!({ "name": "Hill" })).await)] {
        let name = v["name"].clone();
        let plan = ok("open", json!({ "name": name })).await["plan"].clone();
        assert!(plan["programming names"].is_object(), "{which} carries the programming: {plan:#}");
        assert!(!paths(&plan, d.path()) && !paths(&v["plan"], d.path()), "{which}: a plan names no place on this computer: {plan:#}");
        let kept = std::fs::read_to_string(find(d.path(), &format!("{}.json", name.as_str().unwrap()))).unwrap();
        assert!(!kept.contains("programming source") && !kept.contains(path), "{kept}");
        // By its name, and given as it is.
        for a in [json!({ "name": name }), json!({ "plan": plan })] {
            let c = ok("check", a.clone()).await;
            // What it does say is meant: loading it would take the scripts of the house away.
            assert!(c["problems"].as_array().unwrap().iter().all(|p| p.as_str().unwrap().starts_with("Programming: ")), "{which} check: {c:#}");
            let to = d.path().join(format!("{which}.c4p"));
            let mut s = a.clone();
            (s["to"], s["replace"]) = (json!(to.to_str().unwrap()), json!(true));
            assert!(ok("save", s).await["file"].is_string());
            assert!(!read_xml(&to).contains(path) && !read_xml(&to).contains("programming source"));
            assert!(ok("compare", a.clone()).await.is_object());
            let x = ok("differences", a).await;
            assert_eq!((&x["ok"], &x["problems"]), (&json!(true), &json!([])), "{which} differences: {x:#}");
        }
    }
    assert!(!asked.lock().unwrap().iter().any(|m| m == "Download"));
}

#[tokio::test]
async fn a_plan_of_an_older_version_loses_its_path_and_still_finds_its_source() {
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });
    let op = |op: &'static str, a: Value| { let ctx = ctx.clone(); async move { Box::pin(c4_area_plan::dispatch(op, a, &ctx)).await } };
    let ok = |name: &'static str, a: Value| { let f = op(name, a); async move { f.await.unwrap_or_else(|e: AreaError| panic!("{name}: {} {:?}", e.message, e.detail)) } };
    // The driver file is the same in both, and the variable has no name: it can be written only with the source at hand.
    let light: &[u8] = b"<devicedata><config></config></devicedata>";
    let (file, into) = (d.path().join("Lake.c4p"), d.path().join("into.c4p"));
    make_c4p(&file, &light_house("", LEVEL), &[("drivers/lamp.c4i", light)]);
    make_c4p(&into, &light_house("", ""), &[("drivers/lamp.c4i", light)]);
    let path = file.to_str().unwrap();
    let write = |name: &'static str, out: &'static str| ok("write_programming", json!({ "name": name, "into": into.to_str().unwrap(), "out": d.path().join(out).to_str().unwrap(), "confirm": true }));

    ok("from_file", json!({ "path": path, "name": "Lake" })).await;
    let w = write("Lake", "1.c4p").await;
    assert_eq!((&w["not_mapped"], &w["written"]), (&json!([]), &json!(1)), "the path is known without being given: {w:#}");

    // As 0.2.24 and 0.2.25 left it on the disk: the path in the plan, nothing beside it.
    let kept = find(d.path(), "Lake.json");
    let old = |kept: &std::path::Path| { let mut p: Value = serde_json::from_str(&std::fs::read_to_string(kept).unwrap()).unwrap(); p["programming source"] = json!(path); std::fs::write(kept, serde_json::to_string_pretty(&p).unwrap()).unwrap(); };
    old(&kept);
    forget(d.path(), "source");
    let o = ok("open", json!({ "name": "Lake" })).await;
    assert!(!o.to_string().contains("programming source") && !o["plan"].to_string().contains(path), "{o:#}");
    assert!(!ok("check", json!({ "name": "Lake" })).await["problems"].to_string().contains("source"));
    assert_eq!(write("Lake", "2.c4p").await["not_mapped"], json!([]), "read out of the old plan");
    // Kept again, renamed, copied: the plan is clean and the source goes along beside it.
    ok("keep", json!({ "name": "Lake", "plan": o["plan"] })).await;
    assert!(!std::fs::read_to_string(&kept).unwrap().contains("programming source"));
    assert_eq!(write("Lake", "3.c4p").await["not_mapped"], json!([]));
    ok("rename", json!({ "name": "Lake", "to": "Shore" })).await;
    assert_eq!(write("Shore", "4.c4p").await["not_mapped"], json!([]));
    ok("keep", json!({ "name": "Cabin", "plan": o["plan"], "copy_of": "Shore" })).await;
    assert_eq!(write("Cabin", "5.c4p").await["not_mapped"], json!([]));
    // Other scripts under the same name did not come from that file.
    let mut other = o["plan"].clone();
    other["programming"][0]["on"] = json!("Somewhere else");
    ok("keep", json!({ "name": "Cabin", "plan": other })).await;
    assert_eq!(write("Cabin", "7.c4p").await["written"], 0, "without its source nothing says that the drivers are the same");
    // Taken away and brought back by its own undo.
    let gone = ok("remove", json!({ "name": "Shore" })).await;
    ok("keep", gone["undo"][0]["args"].clone()).await;
    assert_eq!(write("Shore", "6.c4p").await["not_mapped"], json!([]));
}

/// The one file of this name somewhere below `dir`.
fn find(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let mut to_see = vec![dir.to_path_buf()];
    while let Some(d) = to_see.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() { if !["source", "loaded", "from"].contains(&e.file_name().to_str().unwrap()) { to_see.push(e.path()) } }
            else if e.file_name() == name { return e.path() }
        }
    }
    panic!("no {name}")
}
/// Empties the folder of this name that a test itself had made below `dir`.
fn forget(dir: &std::path::Path, name: &str) {
    let mut to_see = vec![dir.to_path_buf()];
    while let Some(d) = to_see.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten().filter(|e| e.path().is_dir()) {
            if e.file_name() == name { std::fs::remove_dir_all(e.path()).unwrap(); return }
            to_see.push(e.path())
        }
    }
    panic!("no {name}")
}
fn read_xml(c4p: &std::path::Path) -> String {
    let mut z = zip::ZipArchive::new(std::fs::File::open(c4p).unwrap()).unwrap();
    let name = z.file_names().flatten().find(|n| n.ends_with(".xml")).unwrap().to_string();
    let mut s = String::new();
    z.by_name(&name).unwrap().read_to_string(&mut s).unwrap();
    s
}

/// One script of the room Den that sets variable 1006 of the Lamp there, part 21.
const LEVEL: &str = "<event><deviceid>10</deviceid><eventid>1</eventid><codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond></cmdcond><enabled>True</enabled></codeitem><codeitem><id>6</id><device>21</device><type>1</type><display>Set</display><cmdcond><devicecommand owneridtype=\"variable\" owneriditem=\"1006\"><command>SET</command><params></params></devicecommand></cmdcond><enabled>True</enabled></codeitem></event>";
/// A Den with a Lamp of lamp.c4i, whose only part is of lamp.c4i too.
fn light_house(variables: &str, events: &str) -> String { lights(&[("Lamp", 20, "lamp.c4i", "lamp.c4i")], variables, events) }
/// A Den with these devices: name, number (the part has the next one), driver and driver of the part.
fn lights(all: &[(&str, i64, &str, &str)], variables: &str, events: &str) -> String {
    let all: String = all.iter().map(|(name, id, file, part)| format!("<item><id>{id}</id><name>{name}</name><type>6</type><itemdata><config_data_file>{file}</config_data_file></itemdata><subitems><item><id>{}</id><name>{name}</name><type>7</type><itemdata><config_data_file>{part}</config_data_file></itemdata></item></subitems></item>", id + 1)).collect();
    format!("<project><systemitems><item><id>1</id><name>H</name><type>1</type><itemdata/><subitems><item><id>10</id><name>Den</name><type>8</type><subitems>{all}</subitems></item></subitems></item></systemitems><variables>{variables}</variables><event_mgr>{events}</event_mgr></project>")
}
fn variable(item: i64, id: i64, name: &str) -> String { format!("<variable deviceid=\"{item}\" variableid=\"{id}\"{} type=\"2\">0</variable>", if name.is_empty() { String::new() } else { format!(" name=\"{name}\"") }) }
type Files<'a> = &'a [(&'a str, &'a [u8])];
/// Writes the programming of one project into another. Both are made here.
async fn write_over(from: (&str, Files<'_>), to: (&str, Files<'_>), map: Value) -> (Result<Value, AreaError>, Option<String>) {
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });
    let (src, into, out) = (d.path().join("src.c4p"), d.path().join("into.c4p"), d.path().join("out.c4p"));
    make_c4p(&src, from.0, from.1);
    make_c4p(&into, to.0, to.1);
    let v = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": src.to_str().unwrap(), "name": "Src" }), &ctx)).await.unwrap_or_else(|e: AreaError| panic!("from_file: {} {:?}", e.message, e.detail));
    let mut a = json!({ "name": v["name"], "into": into.to_str().unwrap(), "out": out.to_str().unwrap(), "confirm": true });
    if !map.is_null() { a["map"] = map }
    let w = Box::pin(c4_area_plan::dispatch("write_programming", a, &ctx)).await;
    (w, out.is_file().then(|| read_xml(&out)))
}

#[tokio::test]
async fn a_driver_variable_keeps_its_number_only_where_nothing_speaks_against_it() {
    let same: Files = &[("drivers/lamp.c4i", b"<devicedata><config></config></devicedata>")];
    let (named, bare) = (light_house(&variable(21, 1006, "Volume"), LEVEL), light_house("", LEVEL));
    let row = |w: &Value| w["not_mapped"][0]["reason"].as_str().unwrap_or("").to_string();
    // No name anywhere, the same driver file on both sides: written. It is what most saved projects look like.
    let (w, x) = write_over((&bare, same), (&light_house("", ""), same), Value::Null).await;
    let w = w.unwrap();
    assert_eq!((&w["written"], &w["not_mapped"], &w["all_accounted"]), (&json!(1), &json!([]), &json!(true)), "{w:#}");
    assert!(x.unwrap().contains("owneriditem=\"1006\""));
    // Only one of the two sides has a name for it: written as well.
    for (a, b) in [(&named, light_house("", "")), (&named, light_house(&variable(21, 1006, ""), "")), (&bare, light_house(&variable(21, 1006, "Volume"), "")), (&bare, light_house(&variable(21, 1006, ""), ""))] {
        let w = write_over((a, same), (&b, same), Value::Null).await.0.unwrap_or_else(|e| panic!("{} {b}", e.message));
        assert_eq!((&w["written"], &w["not_mapped"]), (&json!(1), &json!([])), "{b} {w:#}");
    }
    // The number is another variable there, or is none there: listed, never written, also with the same driver file.
    for b in [variable(21, 1006, "Mute"), variable(21, 1001, "Mute")] {
        let (w, x) = write_over((&named, same), (&light_house(&b, ""), same), Value::Null).await;
        let w = w.unwrap_or_else(|e| panic!("{}", e.message));
        assert_eq!((&w["written"], &w["all_accounted"]), (&json!(0), &json!(true)), "{w:#}");
        assert!(row(&w).contains("none of that name"), "{w:#}");
        assert!(!x.unwrap().contains("owneriditem=\"1006\""));
    }
    let w = write_over((&bare, same), (&light_house(&variable(21, 1001, ""), ""), same), Value::Null).await.0.unwrap();
    assert!(w["written"] == 0 && row(&w).contains("has no variable 1006"), "{w:#}");
    // Without a name and with another driver file nothing says that it is the same.
    let w = write_over((&bare, same), (&light_house("", ""), &[("drivers/lamp.c4i", b"<devicedata/>")]), Value::Null).await.0.unwrap();
    assert!(w["written"] == 0 && row(&w).contains("could not be confirmed identical"), "{w:#}");
}

#[tokio::test]
async fn the_preset_level_does_not_go_onto_a_light_that_does_not_dim() {
    // Two drivers with the very same light part. That one of them does not dim its own file says.
    let (dims, flat): (&[u8], &[u8]) = (b"<devicedata><capabilities><dimmer>True</dimmer></capabilities></devicedata>", b"<devicedata><capabilities><dimmer>False</dimmer></capabilities></devicedata>");
    let files: Files = &[("drivers/dims.c4i", dims), ("drivers/dims2.c4i", dims), ("drivers/flat.c4i", flat), ("drivers/light_v2.c4i", b"<devicedata><proxy/></devicedata>")];
    let of = |file: &str, events: &str| lights(&[("Lamp", 20, file, "light_v2.c4i")], "", events);
    // The Den takes the level of the Lamp: the step is about the variable only, not about the Lamp itself.
    let takes = |variable: &str| LEVEL.replace("<device>21</device>", "<device>10</device>").replace("owneridtype=\"variable\" owneriditem=\"1006\"", "")
        .replace("<params></params>", &format!("<params><param><name>LEVEL</name><value type=\"INT\"><variable><deviceid>21</deviceid><variableid>{variable}</variableid></variable></value></param></params>"));
    for (variable, to, written) in [("1006", "dims2.c4i", 1), ("1006", "flat.c4i", 0), ("1000", "flat.c4i", 1)] {
        let (w, x) = write_over((&of("dims.c4i", &takes(variable)), files), (&of(to, ""), files), Value::Null).await;
        let w = w.unwrap_or_else(|e| panic!("{variable} {to}: {}", e.message));
        assert_eq!((&w["written"], w["not_mapped"].to_string().contains("does not dim")), (&json!(written), written == 0), "{variable} {to} {w:#}");
        assert_eq!(x.unwrap().contains(&format!("<variableid>{variable}</variableid>")), written == 1);
    }
    // A step on the Lamp itself never goes to a device of another driver, whatever the variable.
    let w = write_over((&of("dims.c4i", LEVEL), files), (&of("flat.c4i", ""), files), Value::Null).await.0.unwrap();
    assert!(w["written"] == 0 && w["not_mapped"][0]["reason"].as_str().unwrap().contains("another driver"), "{w:#}");
}

#[tokio::test]
async fn devices_that_are_called_differently_are_suggested_and_mapped() {
    let files: Files = &[("drivers/lamp.c4i", b"<devicedata><config></config></devicedata>"), ("drivers/fan.c4i", b"<devicedata/>")];
    let step = LEVEL.replace("owneridtype=\"variable\" owneriditem=\"1006\"", "");
    let from = lights(&[("Lamp", 20, "lamp.c4i", "lamp.c4i"), ("Fan", 40, "fan.c4i", "fan.c4i"), ("Night", 60, "lamp.c4i", "lamp.c4i")], "", &step);
    let to = |more: &[(&str, i64, &str, &str)]| { let mut all = vec![("Fan", 40, "fan.c4i", "fan.c4i"), ("Night", 60, "lamp.c4i", "lamp.c4i"), ("Floor Lamp", 80, "lamp.c4i", "lamp.c4i")]; all.extend_from_slice(more); lights(&all, "", "") };
    // One without a match has the same driver: suggested, and not a thing is written.
    let (w, x) = write_over((&from, files), (&to(&[]), files), Value::Null).await;
    let w = w.unwrap();
    assert_eq!((&w["written"], &w["not_mapped"][0]["suggestion"]), (&json!(0), &json!({ "Den->Lamp": "Den->Floor Lamp" })), "{w:#}");
    assert!(!x.unwrap().contains("<device>81</device>"));
    // Two that it could be: nobody knows.
    let w = write_over((&from, files), (&to(&[("Desk Lamp", 90, "lamp.c4i", "lamp.c4i")]), files), Value::Null).await.0.unwrap();
    assert!(w["not_mapped"][0]["suggestion"].is_null(), "{w:#}");
    // Told, it is written there, read back, and said.
    let (w, x) = write_over((&from, files), (&to(&[]), files), json!({ "Den->Lamp": "Den->Floor Lamp", "Den->Night": "Den->Night" })).await;
    let w = w.unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!((&w["written"], &w["not_mapped"], &w["all_accounted"], &w["verified"]), (&json!(1), &json!([]), &json!(true), &json!(true)), "{w:#}");
    assert!(w["mappings"].as_array().unwrap().contains(&json!({ "from": "Den->Lamp", "to": "Den->Floor Lamp", "used": true })) && w["mappings"].as_array().unwrap().contains(&json!({ "from": "Den->Night", "to": "Den->Night", "used": false })), "{w:#}");
    assert!(x.unwrap().contains("<device>81</device>"));
    // The checks stay: a device of another driver does not take the step.
    let w = write_over((&from, files), (&lights(&[("Floor Lamp", 80, "fan.c4i", "fan.c4i")], "", ""), files), json!({ "Den->Lamp": "Den->Floor Lamp" })).await.0.unwrap();
    assert!(w["written"] == 0 && w["not_mapped"][0]["reason"].as_str().unwrap().contains("another driver"), "{w:#}");
    // What cannot be right is refused with its reason, and no file is made.
    let twice = to(&[("Floor Lamp", 90, "lamp.c4i", "lamp.c4i")]);
    for (target, map, says) in [
        (to(&[]), json!({ "Den->Lmp": "Den->Floor Lamp" }), "the source has no device \"Den->Lmp\""),
        (to(&[]), json!({ "Den->Lamp": "Den->Flor Lamp" }), "the target has no device \"Den->Flor Lamp\""),
        (twice, json!({ "Den->Lamp": "Den->Floor Lamp" }), "more than one device of the target"),
        (to(&[]), json!({ "Den->Lamp": "Den->Floor Lamp", "Den->Night": "Den->Floor Lamp" }), "cannot both become"),
        (to(&[]), json!({ "Den->Lamp": "Den->Night" }), "the source has a \"Den->Night\" of its own"),
        (to(&[]), json!(["Den->Lamp"]), "map says which device"),
    ] {
        let (w, x) = write_over((&from, files), (&target, files), map).await;
        let e = w.unwrap_err();
        assert!(e.message.contains(says), "{} / {says}", e.message);
        assert!(x.is_none());
    }
}

/// #12 and Look Only: every call from_house makes only asks, so it runs where nothing may be changed. The guard on the line refuses all else.
#[tokio::test(flavor = "multi_thread")]
async fn a_house_becomes_a_plan_in_look_only_and_says_why_there_are_no_drawings() {
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let (ctx, asked) = stand_in(d.path(), INFO);
    // What an AI that may only look is held to: the op says of itself that it changes nothing, and works on this computer.
    let info = c4_area_plan::OPS.iter().find(|o| o.name == "from_house").unwrap();
    assert!(!info.write && info.is_local());
    ctx.director().await.unwrap();
    ctx.set_read_only(true).unwrap();
    asked.lock().unwrap().clear();
    let v = Box::pin(c4_area_plan::dispatch("from_house", json!({}), &ctx)).await.unwrap_or_else(|e: AreaError| panic!("{} [{}]", e.message, e.code));
    ctx.set_read_only(false).unwrap();
    assert_eq!(v["name"], "Hill House");
    let asked = asked.lock().unwrap().clone();
    assert!(asked.iter().any(|m| m == "Upload"));
    for m in &asked { assert!(!c4_ctx::c4_core::guard::changes_something(m, &[]), "{m}") }
    assert!(v["drawings"].is_null() && v["drawings_note"].as_str().unwrap().contains("carries no drawings"), "{v:#}");
}

/// #61: a saved project does not always hold the driver files. What is on this computer is used, and the rest is named.
#[tokio::test]
async fn a_saved_project_without_its_drivers_says_which_are_missing() {
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", d.path());
    std::env::set_var("XDG_CONFIG_HOME", d.path().join("config"));
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..CtxConfig::default() });
    let file = d.path().join("bare.c4p");
    // The example house brings its drivers along with the program: those are on every computer.
    let known = "pretend_alarm.c4z";
    make_c4p(&file, &lights(&[("Lamp", 20, "made_up.c4z", "made_up_part.c4i"), ("Other", 40, known, known)], "", ""), &[("drivers/made_up_part.c4i", b"<devicedata/>")]);
    let v = Box::pin(c4_area_plan::dispatch("from_file", json!({ "path": file.to_str().unwrap() }), &ctx)).await.unwrap_or_else(|e: AreaError| panic!("{} {:?}", e.message, e.detail));
    let said = v["left"].as_array().unwrap().iter().filter_map(Value::as_str).find(|l| l.starts_with("Driver files that are not")).unwrap_or_else(|| panic!("{v:#}"));
    assert!(said.contains(": made_up.c4z."), "{said}");
}
