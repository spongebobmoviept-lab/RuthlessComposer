//! All programming of a house with devices that do not answer, against a made-up controller on this computer.

#[path = "../../../c4-core/tests/common/tlskit.rs"]
#[allow(dead_code)]
mod tlskit;

use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::{json, Ctx, CtxConfig, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Four thermostats with a script each. None of them says what it can do.
const STATS: [i64; 4] = [21, 31, 41, 51];
/// A keypad that nobody has set up, an old light, and a siren with a command and a list of its own.
const MORE: &str = "<item><id>61</id><name>Keypad</name><type>7</type><itemdata><config_data_file>keypad_proxy.c4i</config_data_file></itemdata><devicedata><control>keypad_proxy</control></devicedata></item>\
    <item><id>71</id><name>Lamp</name><type>7</type><itemdata><config_data_file>light.c4i</config_data_file></itemdata><devicedata><control>light</control><conditionals><conditional><id>1</id><name>LEVEL</name><description>the NAME level is LOGIC VALUE</description></conditional></conditionals></devicedata></item>\
    <item><id>81</id><name>Siren</name><type>7</type><itemdata><config_data_file>siren.c4z</config_data_file></itemdata><devicedata><control>lua_gen</control><config><commands><command><name>Say</name><description>Say PARAM1</description><params><param><name>Voice</name><type>DYNAMIC_LIST</type></param></params></command></commands></config></devicedata></item>";
fn reply(asked: &Mutex<Vec<i64>>, text: &str) -> Option<String> {
    let root = Element::parse(text).unwrap();
    let name = root.attr("name").unwrap().to_string();
    let body = match name.as_str() {
        "GetDirectorInfo" => "<directorinfo><name>stand-in</name><uuid>u-2</uuid></directorinfo>".into(),
        "GetVersionInfo" => "<versions><version name=\"Director\" version=\"3.4.2.709892-res\"/></versions>".into(),
        "GetItems" => {
            let stats: String = STATS.iter().map(|id| format!("<item><id>{id}</id><name>Thermostat {id}</name><type>7</type><itemdata><config_data_file>thermostatV2.c4i</config_data_file></itemdata><devicedata><control>thermostatV2</control></devicedata></item>")).collect();
            format!("<systemitems><item><id>1</id><name>Lake House</name><type>1</type><subitems><item><id>10</id><name>Hall</name><type>8</type><subitems>{stats}{MORE}</subitems></item></subitems></item></systemitems>")
        }
        "GetAllCodeItems" | "GetCodeItems" => {
            let one = |id: &i64| format!("<event><deviceid>{id}</deviceid><eventid>1</eventid><codeitem><id>0</id><type>1</type><subitems><codeitem><id>1</id><type>5</type><device>100001</device><display>Note {id}</display><enabled>True</enabled></codeitem></subitems></codeitem></event>");
            format!("<codeitems>{}</codeitems>", STATS.iter().map(one).collect::<String>())
        }
        "SendToDevice" if STATS.iter().any(|id| text.contains(&format!(">{id}<"))) => { asked.lock().unwrap().push(*STATS.iter().find(|id| text.contains(&format!(">{id}<"))).unwrap()); return None }
        "SendToDevice" if text.contains("GET_COMMAND_PARAM_LIST") => if text.contains(">Say<") { "<list><item>Anna</item><item>Ben</item></list>".into() } else { "<list/>".into() },
        "GetZservers" => "<zservers><deviceid>21</deviceid></zservers>".into(),
        // The list itself comes after the answer, as a notice.
        "GetAllZigbeeNodes" => return Some(format!("<c4soap name=\"{name}\" result=\"1\"></c4soap>\0<c4soap async=\"1\" name=\"OnZigbeeNodesChanged\"><param name=\"id\">21</param><param name=\"znodes\"><znodes><x><id_>5</id_><rssi_>-81</rssi_><last_contact_>2026-12-01 10:00:00</last_contact_></x></znodes></param></c4soap>\0")),
        _ => String::new(),
    };
    Some(format!("<c4soap name=\"{name}\" result=\"1\">{body}</c4soap>\0"))
}

async fn house(asked: Arc<Mutex<Vec<i64>>>) -> (Ctx, tlskit::Files, tempfile::TempDir) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let files = tlskit::Files::new(&format!("tools-programming-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let (cert, key) = tlskit::make_cert("test-client", None, false);
    let id = Identity::new(files.write("c.pem", &cert.to_pem().unwrap()), files.write("k.pem", &key.private_key_to_pem_pkcs8().unwrap()));
    let (cert, key) = tlskit::make_cert("stand-in", None, false);
    let tls = tlskit::server_ctx(&cert, &key, true);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let all = asked;
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (mut s, asked) = (tokio_openssl::SslStream::new(openssl::ssl::Ssl::new(&tls).unwrap(), tcp).unwrap(), all.clone());
            tokio::spawn(async move {
                if std::pin::Pin::new(&mut s).accept().await.is_err() { return }
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
                while let Ok(n @ 1..) = s.read(&mut buf).await {
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() { if let Some(out) = reply(&asked, &String::from_utf8(doc).unwrap()) { if s.write_all(out.as_bytes()).await.is_err() { return } } }
                }
            });
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: dir.path().to_path_buf(), ..Default::default() });
    ctx.connect("127.0.0.1", Some(port), Some(id)).await.unwrap();
    (ctx, files, dir)
}

#[tokio::test(flavor = "multi_thread")]
async fn silent_devices_do_not_hold_up_all_programming() {
    let asked = Arc::new(Mutex::new(vec![]));
    let (ctx, _files, _dir) = house(asked.clone()).await;
    let lines = |v: &Value| v["events"].as_array().unwrap().iter().map(|e| e["steps"][0]["display"].as_str().unwrap().to_string()).collect::<Vec<_>>();

    // The first look asks no device at all.
    let from = Instant::now();
    let quick = c4_area_tools::dispatch("programming", json!({ "quick": true }), &ctx).await.unwrap();
    assert_eq!((lines(&quick).len(), &quick["quick"]), (4, &json!(true)), "{quick}");
    assert!(asked.lock().unwrap().is_empty() && from.elapsed() < Duration::from_secs(5));

    // The whole one gives up after the first silent device, not after each of them. One takes 15 seconds.
    let from = Instant::now();
    let full = Box::pin(c4_area_tools::dispatch("programming", json!({}), &ctx)).await.unwrap();
    assert_eq!((lines(&full).len(), &full["quick"]), (4, &json!(false)));
    assert!(from.elapsed() < Duration::from_secs(25), "{:?}", from.elapsed());
}

/// #56: on an older controller the list was refused as a change, though it only asks.
#[tokio::test(flavor = "multi_thread")]
async fn zigbee_devices_are_told_in_look_only() {
    let (ctx, _files, _dir) = house(Default::default()).await;
    ctx.set_read_only(true).unwrap();
    let v = Box::pin(c4_area_tools::dispatch("zigbee_nodes", json!({ "seconds": 5 }), &ctx)).await.unwrap_or_else(|e| panic!("{} [{}]", e.message, e.code));
    assert_eq!((&v["count"], &v["nodes"][0]["mesh"]), (&json!(1), &json!("Thermostat 21")), "{v:#}");
    // The rest of that module stays shut.
    assert_eq!(ctx.call("RemoveAllZigbeeNodes", &[c4_ctx::c4_core::Param::number("iddevice", 21)]).await.unwrap_err().code, "read_only");
}

async fn programming(ctx: &Ctx, op: &str, a: Value) -> Result<Value, c4_ctx::AreaError> { Box::pin(c4_area_programming::dispatch(op, a, ctx)).await }

/// #26: the list of events said why there is none to put a script on, and the edit only that it "is not an event".
#[tokio::test(flavor = "multi_thread")]
async fn a_keypad_without_buttons_says_the_same_everywhere() {
    let (ctx, _files, _dir) = house(Default::default()).await;
    let v = programming(&ctx, "events", json!({ "id": 61 })).await.unwrap();
    let list = v["events"].as_array().or(v.as_array()).unwrap_or_else(|| panic!("{v:#}"));
    let why = list.iter().find(|e| e["id"] == -1).unwrap_or_else(|| panic!("{v:#}"))["disabled"].as_str().unwrap().to_string();
    assert!(why.contains("no buttons yet"), "{why}");
    let step = json!({ "key": "comment", "values": { "text": "x" } });
    let e = programming(&ctx, "add_step", json!({ "device": 61, "event": -1, "action": step })).await.unwrap_err();
    assert_eq!((e.status, e.message), (400, why));
    // Anything else below zero is no event, here and there.
    for (device, event) in [(61, -2), (71, -1)] { assert_eq!(programming(&ctx, "add_step", json!({ "device": device, "event": event, "action": step })).await.unwrap_err().message, "That is not an event.") }
}

/// #58: a command that is not there was answered with an empty list, as if there were nothing to pick.
#[tokio::test(flavor = "multi_thread")]
async fn the_list_of_a_command_that_is_not_there_is_an_error() {
    let (ctx, _files, _dir) = house(Default::default()).await;
    let list = |command: &'static str| programming(&ctx, "param_list", json!({ "device": 81, "command": command, "param": "Voice" }));
    assert_eq!(list("Say").await.unwrap()["items"], json!(["Anna", "Ben"]));
    let e = list("Sey").await.unwrap_err();
    assert!(e.status == 404 && e.message.contains("no command \"Sey\""), "{} {}", e.status, e.message);
    assert_eq!(programming(&ctx, "param_list", json!({ "device": 999, "command": "Say", "param": "Voice" })).await.unwrap_err().status, 404);
}

/// #57: the message named the value by the word beside it on the screen, and this one has none.
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_value_is_named_by_what_has_to_be_sent() {
    let (ctx, _files, _dir) = house(Default::default()).await;
    let v = programming(&ctx, "actions", json!({ "id": 71 })).await.unwrap();
    let row = find(&v, "light.bright").unwrap_or_else(|| panic!("{v:#}"));
    let param = row["fields"].as_array().unwrap_or_else(|| panic!("{row:#}")).iter().find(|p| p["label"] == "").unwrap_or_else(|| panic!("{row:#}"));
    let name = param["name"].as_str().unwrap();
    let ask = |values: Value| programming(&ctx, "preview", json!({ "action": { "key": "light.bright", "device": 71, "kind": "if", "values": values } }));
    let e = ask(json!({ "logic": "EQUAL" })).await.unwrap_err();
    assert_eq!(e.message, format!("The value \"{name}\" is missing."));
    let e = ask(json!({ "logic": "EQUAL", name: 200 })).await.unwrap_err();
    assert!(e.message.starts_with(&format!("{name} must be between")), "{}", e.message);
}
fn find<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v { Value::Object(o) if o.get("key").is_some_and(|k| k == key) => Some(v), Value::Object(o) => o.values().find_map(|x| find(x, key)), Value::Array(a) => a.iter().find_map(|x| find(x, key)), _ => None }
}

/// #69: the help said the step may be left out, and the call without it is refused.
#[tokio::test(flavor = "multi_thread")]
async fn the_help_of_set_owner_says_that_it_needs_a_step() {
    let (ctx, _files, _dir) = house(Default::default()).await;
    assert_eq!(programming(&ctx, "set_owner", json!({ "device": 21, "event": 1, "owner": "dealer" })).await.unwrap_err().status, 400);
    let help = c4_area_programming::OPS.iter().find(|o| o.name == "set_owner").unwrap().args;
    assert!(!help.contains("step?:") && help.contains("one of the two is needed"), "{help}");
}
