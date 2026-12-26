//! Account Services the whole way: the ops as the program runs them for a person and for an AI, against a made-up
//! controller on this computer. Nothing here reaches a real one, or Control4.

#[path = "../../../c4-core/tests/common/tlskit.rs"]
#[allow(dead_code)]
mod tlskit;

use c4_ctx::c4_core::{Element, FrameBuffer, Identity};
use c4_ctx::log::{log, Filter};
use c4_ctx::{json, AreaError, BatchStep, Ctx, CtxConfig, Program, Run, Value};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const NAME: &str = "control4_test_000FFF000001";

/// The made-up controller: is it registered, is it silent, what is it called, does it have the agent; and every
/// request it got, whole.
struct House {
    registered: bool,
    silent: bool,
    name: String,
    agent: bool,
    /// What a code leads to.
    takes: bool,
    got: Vec<String>,
}

type Shared = Arc<Mutex<House>>;

fn notice(h: &House, status: &str) -> String {
    format!(
        "<c4soap async=\"1\" name=\"OnDataToUI\" result=\"0\"><param name=\"iddevice\" type=\"ulong\">100117</param><param name=\"data\" type=\"xml\"><GetState><Status>{status}</Status><ClientSideCertExists>{}</ClientSideCertExists><GetServiceList/></GetState></param></c4soap>\0",
        h.registered
    )
}

fn reply(h: &Shared, text: &str) -> String {
    let root = Element::parse(text).unwrap();
    let name = root.attr("name").unwrap().to_string();
    let mut h = h.lock().unwrap();
    h.got.push(text.to_string());
    let mut after = String::new();
    let body = match name.as_str() {
        "GetCommonName" => h.name.clone(),
        "GetDirectorInfo" => format!("<directorinfo><name>control4_test</name><uuid>uuid-{}</uuid></directorinfo>", h.name),
        "GetVersionInfo" => "<versions><version name=\"Director\" version=\"3.4.2.709892-res\"/></versions>".into(),
        "GetItems" => {
            let agent = if h.agent { "<item><id>100117</id><name>Remote Access</name><type>9</type></item>" } else { "" };
            format!("<systemitems><item><id>1</id><name>Lake House</name><type>1</type><subitems>{agent}</subitems></item></systemitems>")
        }
        "SendToDeviceAsync" => {
            if h.silent { return String::new() }
            return notice(&h, "Connected");
        }
        "SendToDevice" if text.contains("GenerateCert") => {
            // As a real one: what is there goes first.
            h.registered = false;
            after = notice(&h, "Registering controller...");
            if h.takes {
                h.registered = true;
                after += &notice(&h, "Obtained credentials.");
                after += &notice(&h, "Check in successful");
                "<success/>".into()
            } else {
                "<fail>Connections for Director are still being established. Code 0123456789.</fail>".into()
            }
        }
        "SendToDevice" if text.contains("RemoveCert") => {
            h.registered = false;
            after = notice(&h, "Credentials revoked.");
            "<success/>".into()
        }
        "SendToDevice" if text.contains("CheckIn") => {
            after = notice(&h, "Check in successful");
            "<success/>".into()
        }
        _ => String::new(),
    };
    format!("<c4soap name=\"{name}\" result=\"1\">{body}</c4soap>\0{after}")
}

struct Stage {
    program: Program,
    house: Shared,
    _keep: (tempfile::TempDir, tlskit::Files),
}

async fn stage(tag: &str, registered: bool) -> Stage {
    let house = Arc::new(Mutex::new(House { registered, silent: false, name: NAME.into(), agent: true, takes: true, got: vec![] }));
    let files = tlskit::Files::new(&format!("tools-account-{tag}"));
    let (cert, key) = tlskit::make_cert("test-client", None, false);
    let id = Identity::new(files.write("c.pem", &cert.to_pem().unwrap()), files.write("k.pem", &key.private_key_to_pem_pkcs8().unwrap()));
    let (cert, key) = tlskit::make_cert("stand-in", None, false);
    let tls = tlskit::server_ctx(&cert, &key, true);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let h = house.clone();
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let mut s = tokio_openssl::SslStream::new(openssl::ssl::Ssl::new(&tls).unwrap(), tcp).unwrap();
            let h = h.clone();
            tokio::spawn(async move {
                if std::pin::Pin::new(&mut s).accept().await.is_err() { return }
                let (mut frames, mut buf) = (FrameBuffer::new(), vec![0u8; 65536]);
                while let Ok(n @ 1..) = s.read(&mut buf).await {
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() {
                        let out = reply(&h, &String::from_utf8(doc).unwrap());
                        if s.write_all(out.as_bytes()).await.is_err() { return }
                    }
                }
            });
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: dir.path().to_path_buf(), ..Default::default() });
    ctx.connect("127.0.0.1", Some(port), Some(id)).await.unwrap();
    Stage { program: Program::new(ctx, vec![c4_ctx::op_set!(c4_area_tools)]), house, _keep: (dir, files) }
}

impl Stage {
    async fn person(&self, op: &str, args: Value) -> Result<Value, AreaError> {
        self.program.run("tools", op, args, Run::person(0)).await
    }
    async fn ai(&self, op: &str, args: Value) -> Result<Value, AreaError> {
        self.program.run("tools", op, args, Run::ai(0)).await
    }
    /// Ask, and get the word as the window does.
    async fn word(&self, job: &str) -> String {
        self.person("account_ask", json!({ "do": job })).await.unwrap();
        let q = self.person("account_questions", json!({})).await.unwrap();
        q["questions"].as_array().unwrap().iter().find(|q| q["do"] == job).unwrap()["ask"].as_str().unwrap().to_string()
    }
    /// Changes that went out.
    fn sent(&self) -> Vec<String> {
        self.house.lock().unwrap().got.iter().filter(|t| t.contains("name=\"SendToDevice\"")).cloned().collect()
    }
}

fn code(r: Result<Value, AreaError>) -> String {
    r.unwrap_err().code
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_registers_checks_in_and_unregisters() {
    c4_ctx::log::install();
    let s = stage("all", false).await;
    let v = s.person("account_state", json!({})).await.unwrap();
    assert_eq!((&v["controller"], &v["project"], &v["os"], &v["registered"], &v["can"]["register"]), (&json!(NAME), &json!("Lake House"), &json!("3.4.2"), &json!("no"), &json!(true)));
    assert_eq!(v["code_worked_before"], false);

    let ask = s.word("register").await;
    assert!(s.sent().is_empty(), "asking sends no change");
    // Nine digits, and an answer without the code: the question stays open.
    for bad in [json!({ "ask": ask, "yes": true, "code_secret": "012345678" }), json!({ "ask": ask, "yes": true })] {
        assert_eq!(code(s.person("account_answer", bad).await), "bad_request");
    }
    // A practice run sends nothing and does not use the question up.
    let p = s.program.run("tools", "account_answer", json!({ "ask": ask, "yes": true, "code_secret": "0123456789" }), Run::person(0).practice(true)).await.unwrap();
    assert!(p["practice"] == true && !p.to_string().contains("0123456789"), "{p}");
    assert!(s.sent().is_empty());
    let v = s.person("account_answer", json!({ "ask": ask, "yes": true, "code_secret": "01234 567-89" })).await.unwrap();
    assert_eq!((&v["sent"], &v["outcome"], &v["checked_in"], &v["state"]["registered"]), (&json!(true), &json!("registered"), &json!(true), &json!("yes")));
    assert!(!v.to_string().contains("0123456789"));
    // The form that went out, letter for letter.
    let sent = s.sent();
    assert_eq!(sent.len(), 1);
    let root = Element::parse(&sent[0]).unwrap();
    assert_eq!(root.attr("async"), Some("False"));
    let data = root.children_named("param").find(|p| p.attr("name") == Some("data")).unwrap();
    let inner = if data.children.is_empty() { data.text.clone() } else { data.inner_xml() };
    assert!(inner.contains("<command>GenerateCert</command><params><param><name>Key</name><value type=\"STRING\"><static>0123456789</static></value></param></params>"), "{inner}");
    // Good once.
    assert_eq!(code(s.person("account_answer", json!({ "ask": ask, "yes": true, "code_secret": "0123456789" })).await), "question_over");
    // Registered now: no second code goes out, not even a question.
    assert_eq!(code(s.person("account_ask", json!({ "do": "register" })).await), "already_registered");
    assert_eq!(s.person("account_state", json!({})).await.unwrap()["code_worked_before"], true);

    let ask = s.word("check_in").await;
    assert_eq!(s.person("account_answer", json!({ "ask": ask, "yes": true })).await.unwrap()["outcome"], "checked_in");

    let ask = s.word("unregister").await;
    for typed in [json!(null), json!(""), json!("control4_test")] {
        assert_eq!(code(s.person("account_answer", json!({ "ask": ask, "yes": true, "typed": typed })).await), "wrong_name");
    }
    assert_eq!(s.sent().len(), 2);
    let v = s.person("account_answer", json!({ "ask": ask, "yes": true, "typed": format!(" {} ", NAME.to_uppercase()) })).await.unwrap();
    assert_eq!((&v["outcome"], &v["state"]["registered"]), (&json!("unregistered"), &json!("no")));
    assert_eq!(s.sent().len(), 3);

    // The code is nowhere in the log, and each call left its one line, with names only.
    let all: Vec<String> = log().find(&Filter::default(), 5000).iter().map(|e| e.line()).collect();
    let leaks: Vec<_> = all.iter().filter(|l| l.contains("0123456789") || l.contains("01234 567-89")).collect();
    assert!(leaks.is_empty(), "the code is in the log: {leaks:#?}");
    for c in ["GetState", "GenerateCert", "CheckIn", "RemoveCert"] {
        assert_eq!(all.iter().filter(|l| l.contains(&format!("first use of {c}:"))).count(), 1, "{c}");
    }
    let l = all.iter().find(|l| l.contains("first use of GenerateCert")).unwrap();
    assert!(l.contains("parameter Key") && l.contains("ClientSideCertExists"), "{l}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_code_is_said_and_not_repeated() {
    c4_ctx::log::install();
    let s = stage("refused", false).await;
    s.house.lock().unwrap().takes = false;
    let ask = s.word("register").await;
    let v = s.person("account_answer", json!({ "ask": ask, "yes": true, "code_secret": "0123456789" })).await.unwrap();
    assert_eq!((&v["outcome"], &v["state"]["registered"]), (&json!("not_ready"), &json!("no")));
    assert!(v["said"].as_str().unwrap().contains("Code [hidden]") && !v.to_string().contains("0123456789"), "{v}");
    assert!(!v["says"].as_str().unwrap().starts_with("Registered"));
    let events = s.person("events_recent", json!({})).await.unwrap();
    assert!(!events.to_string().contains("0123456789"));
    // Its own words are in the log, for the first try with a real code.
    let all: Vec<String> = log().find(&Filter::default(), 5000).iter().map(|e| e.line()).collect();
    assert!(all.iter().any(|l| l.contains("Account Services, register: ended as not_ready. The controller said") && l.contains("Code [hidden]")), "{all:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ai_can_ask_and_never_answer() {
    let s = stage("ai", true).await;
    assert_eq!(s.ai("account_state", json!({})).await.unwrap()["registered"], "yes");
    let v = s.ai("account_ask", json!({ "do": "unregister" })).await.unwrap();
    assert_eq!((&v["asked"], &v["sent"]), (&json!(true), &json!(false)));
    let q = s.person("account_questions", json!({})).await.unwrap();
    let (ask, name) = (q["questions"][0]["ask"].as_str().unwrap(), q["questions"][0]["type"].as_str().unwrap());
    assert!(!v.to_string().contains(ask), "the word is not in what an AI gets");
    assert_eq!(name, NAME);
    // Even with the word, the name, in a practice run, and in a batch.
    let yes = json!({ "ask": ask, "yes": true, "typed": name });
    assert_eq!(code(s.ai("account_questions", json!({})).await), "person_only");
    assert_eq!(code(s.ai("account_answer", yes.clone()).await), "person_only");
    assert_eq!(code(s.ai("account_answer", json!({ "ask": ask, "yes": false })).await), "person_only");
    assert_eq!(code(s.program.run("tools", "account_answer", yes.clone(), Run::ai(0).practice(true)).await), "person_only");
    let step = BatchStep { area: "tools".into(), op: "account_answer".into(), args: yes, name: None };
    assert_eq!(code(s.program.batch(vec![step], Run::ai(0)).await), "person_only");
    // The back doors: the command console and any other call, with every confirmation there is.
    for (op, args) in [
        ("device_command", json!({ "device_id": 100117, "command": "RemoveCert", "confirm": true, "confirm_danger": true })),
        ("device_command", json!({ "device_id": 100117, "command": "GenerateCert", "params": [{ "name": "Key", "value": "9999999999" }], "confirm": true, "confirm_danger": true })),
        ("device_command", json!({ "device_id": 100117, "command": "CheckIn", "confirm": true, "confirm_danger": true })),
        ("call", json!({ "method": "SendToDevice", "params": [{ "name": "iddevice", "type": "number", "value": 100117 }, { "name": "data", "raw": true, "value": "<devicecommand><command>RemoveCert</command></devicecommand>" }], "confirm": true, "confirm_danger": true })),
    ] {
        let e = s.ai(op, args).await.unwrap_err();
        assert!(e.message.contains("Account Services"), "{op}: {e:?}");
    }
    assert!(s.sent().is_empty() && s.house.lock().unwrap().registered);
    // The person says no.
    assert_eq!(s.person("account_answer", json!({ "ask": ask, "yes": false })).await.unwrap()["sent"], false);
    assert_eq!(s.person("account_questions", json!({})).await.unwrap()["questions"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_look_only_system_shows_its_state_and_refuses_all_three() {
    let s = stage("look", false).await;
    let open = s.word("register").await;
    s.program.ctx().set_read_only(true).unwrap();
    let v = s.person("account_state", json!({})).await.unwrap();
    assert_eq!((&v["registered"], &v["look_only"], &v["can"]), (&json!("no"), &json!(true), &json!({ "register": false, "check_in": false, "unregister": false })));
    for job in ["register", "check_in", "unregister"] {
        assert_eq!(code(s.person("account_ask", json!({ "do": job })).await), "read_only");
        assert_eq!(code(s.ai("account_ask", json!({ "do": job })).await), "read_only");
        // Also without the gate of the program in front.
        let e = c4_area_tools::dispatch("account_ask", json!({ "do": job }), s.program.ctx()).await;
        assert_eq!(code(e), "read_only");
    }
    let yes = json!({ "ask": open, "yes": true, "code_secret": "0123456789" });
    assert_eq!(code(s.person("account_answer", yes.clone()).await), "read_only");
    assert_eq!(code(c4_area_tools::dispatch("account_answer", yes, s.program.ctx()).await), "read_only");
    assert!(s.sent().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn another_controller_no_agent_and_silence_send_nothing() {
    let s = stage("other", true).await;
    let ask = s.word("unregister").await;
    s.house.lock().unwrap().silent = true;
    // Silence: nothing was sent, and the question can be answered once more.
    let yes = json!({ "ask": ask, "yes": true, "typed": NAME });
    assert_eq!(code(s.person("account_answer", yes.clone()).await), "no_answer");
    let v = s.person("account_state", json!({})).await.unwrap();
    assert_eq!((&v["answered"], &v["registered"]), (&json!(false), &json!("unknown")));
    s.house.lock().unwrap().silent = false;
    s.house.lock().unwrap().name = "control4_test_000FFF000002".into();
    assert_eq!(code(s.person("account_answer", yes.clone()).await), "other_controller");
    assert_eq!(code(s.person("account_answer", yes).await), "question_over");
    s.house.lock().unwrap().agent = false;
    s.program.ctx().invalidate_items();
    assert_eq!(code(s.person("account_ask", json!({ "do": "unregister" })).await), "no_agent");
    let v = s.person("account_state", json!({})).await.unwrap();
    assert_eq!((&v["agent"], &v["can"]["unregister"]), (&json!(false), &json!(false)));
    assert!(s.sent().is_empty() && s.house.lock().unwrap().registered);
}
