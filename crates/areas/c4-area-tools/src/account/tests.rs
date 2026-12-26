//! Every ending, played by a made-up agent. The shapes are those in `FACTS-CAPTURED.md`; the texts of a registration
//! that works, and of a wrong code, are read in Composer's files and were never seen.

use super::*;
use std::collections::VecDeque;

const CODE_TYPED: &str = "0123456789";

fn data(xml: &str) -> Element {
    Element::parse(&format!("<param name=\"data\">{xml}</param>")).unwrap()
}
fn state_xml(registered: bool, status: &str) -> String {
    format!("<GetState><Status>{status}</Status><ClientSideCertExists>{registered}</ClientSideCertExists><GetServiceList/></GetState>")
}

/// An agent that answers as told. Times are milliseconds after the change was sent.
struct Agent {
    /// `None`: it does not answer GetState at all.
    registered: Option<bool>,
    status: &'static str,
    /// The direct answer to each change.
    direct: Vec<(Job, Direct)>,
    /// Notices after a change, and what they make of the state.
    then: Vec<(Job, u64, String)>,
    queue: VecDeque<(Instant, String)>,
    sent: Vec<(Job, String)>,
    asks: usize,
    /// It falls silent once a change was sent.
    dies: bool,
}

impl Agent {
    fn new(registered: Option<bool>) -> Agent {
        Agent { registered, status: "No response to check-in request.", direct: vec![], then: vec![], queue: VecDeque::new(), sent: vec![], asks: 0, dies: false }
    }
    fn direct(mut self, job: Job, d: Direct) -> Agent {
        self.direct.push((job, d));
        self
    }
    fn then(mut self, job: Job, ms: u64, xml: impl Into<String>) -> Agent {
        self.then.push((job, ms, xml.into()));
        self
    }
    fn count(&self, job: Job) -> usize {
        self.sent.iter().filter(|s| s.0 == job).count()
    }
}

impl Line for Agent {
    fn ask(&mut self) -> AreaResult<()> {
        self.asks += 1;
        if let Some(r) = self.registered {
            // What was announced for later is not known yet.
            self.queue.push_back((Instant::now() + Duration::from_millis(5), state_xml(r, self.status)));
        }
        Ok(())
    }
    async fn send(&mut self, job: Job, code: &str, _: Duration) -> Direct {
        self.sent.push((job, code.to_string()));
        for (_, ms, xml) in self.then.iter().filter(|t| t.0 == job) {
            self.queue.push_back((Instant::now() + Duration::from_millis(*ms), xml.clone()));
        }
        if self.dies {
            self.registered = None;
        }
        match self.direct.iter().position(|d| d.0 == job) {
            Some(i) => self.direct.remove(i).1,
            None => Direct::Asked,
        }
    }
    async fn next(&mut self, until: Instant) -> Option<Notice> {
        let first = (0..self.queue.len()).min_by_key(|i| self.queue[*i].0).filter(|i| self.queue[*i].0 <= until.max(Instant::now()));
        let Some(i) = first else {
            tokio::time::sleep_until(until).await;
            return None;
        };
        let (at, xml) = self.queue.remove(i).unwrap();
        tokio::time::sleep_until(at).await;
        let n = Notice::read(&data(&xml), CODE_TYPED).unwrap();
        if self.registered.is_some() {
            self.registered = n.registered.or(self.registered);
        }
        Some(n)
    }
}

async fn play(a: &mut Agent, job: Job) -> AreaResult<Done> {
    let began = Instant::now();
    let r = carry_out(a, job, if job == Register { CODE_TYPED } else { "" }, &Hooks { before: &|| Ok(()), stage: &|_| {} }).await;
    assert!(began.elapsed() < Duration::from_secs(115), "an op is stopped after 120 s, this took {:?}", began.elapsed());
    r
}
async fn outcome(a: &mut Agent, job: Job) -> &'static str {
    play(a, job).await.unwrap().outcome
}
fn refused(t: &str) -> Direct {
    Direct::Refused(t.into())
}
const NOT_READY: &str = "Generation of certificate failed.  Connections for Director are still being established.  Please re-identify the controller and then complete registration.";

#[test]
fn both_shapes_of_a_notice_are_read() {
    let n = Notice::read(&data("<GetState><ServiceConnectionsAllowed>true</ServiceConnectionsAllowed><Status>Connected</Status><ClientSideCertExists>true</ClientSideCertExists><GetServiceList><Service>RemoteAccess</Service></GetServiceList></GetState>"), "").unwrap();
    assert!(n.whole && n.registered == Some(true) && n.connections == Some(true) && n.services == ["RemoteAccess"]);
    let n = Notice::read(&data("<ClientSideCertExists>false</ClientSideCertExists>"), "").unwrap();
    assert!(!n.whole && n.registered == Some(false) && n.status.is_none());
    let n = Notice::read(&data("&lt;Status&gt;Code invalid or expired.&lt;/Status&gt;"), "").unwrap();
    assert_eq!(n.status.as_deref(), Some("Code invalid or expired."));
    assert!(Notice::read(&data("<devicecommand><command>X</command></devicecommand>"), "").is_none());
    // A server text that repeats the code.
    let n = Notice::read(&data("<Status>Fault = code 0123456789 LSE = 0</Status>"), CODE_TYPED).unwrap();
    assert_eq!(n.status.as_deref(), Some("Fault = code [hidden] LSE = 0"));
}

#[tokio::test(start_paused = true)]
async fn a_good_code_registers_and_checks_in_by_itself() {
    let mut a = Agent::new(Some(false))
        .then(Register, 50, state_xml(false, "Registering controller..."))
        .then(Register, 4000, state_xml(true, "Obtained credentials."))
        .then(Register, 6000, "<Status>Check in successful</Status>");
    let d = play(&mut a, Register).await.unwrap();
    assert_eq!((d.outcome, d.checked_in, d.said.as_str()), ("registered", Some(true), "Check in successful"));
    assert_eq!(a.sent, [(Register, CODE_TYPED.to_string())]);
}

#[tokio::test(start_paused = true)]
async fn without_a_word_about_the_check_in_it_is_asked_for_once() {
    let mut a = Agent::new(Some(false)).then(Register, 3000, "<ClientSideCertExists>true</ClientSideCertExists>").then(CheckIn, 900, "<Status>Check in successful</Status>");
    let d = play(&mut a, Register).await.unwrap();
    assert_eq!((d.outcome, d.checked_in, a.count(CheckIn), a.count(Register)), ("registered", Some(true), 1, 1));
    // The longest way there is: nothing comes until the last second.
    let mut a = Agent::new(Some(false)).then(Register, 59_000, "<ClientSideCertExists>true</ClientSideCertExists>");
    let d = play(&mut a, Register).await.unwrap();
    assert_eq!((d.outcome, d.checked_in, a.count(CheckIn)), ("registered", Some(false), 1));
    assert!(says(Register, d.outcome, d.checked_in, "", Some(true)).starts_with("Registered, but"));
}

#[tokio::test(start_paused = true)]
async fn every_refusal_of_a_code_has_its_own_name() {
    for (text, want) in [
        ("Code invalid or expired.", "bad_code"),
        ("Error while communicating with the Web Services.  Fault = CONTROLLER_REGISTERED_TO_ANOTHER_ACCOUNT LSE = 0", "other_account"),
        ("Unable to connect to the Web Service.  Verify network connections and try again.  Fault = x", "no_way"),
        ("Message timed out", "no_way"),
        ("Error while communicating with the Web Services.  Fault = x LSE = 0", "refused"),
        ("Error saving certificate from web services", "refused"),
    ] {
        let mut a = Agent::new(Some(false)).then(Register, 50, state_xml(false, "Registering controller...")).then(Register, 2000, format!("<Status>{text}</Status>"));
        let d = play(&mut a, Register).await.unwrap();
        assert_eq!((d.outcome, d.said.as_str(), a.count(CheckIn), a.count(Register)), (want, text, 0, 1));
        let words = says(Register, d.outcome, None, &d.said, Some(false));
        assert!(!words.starts_with("Registered"), "{words}");
    }
    // As the sealed controllers answered.
    let mut a = Agent::new(Some(false)).direct(Register, refused(NOT_READY)).then(Register, 1, state_xml(false, "Registering controller..."));
    assert_eq!(outcome(&mut a, Register).await, "not_ready");
    // A refusal nobody knows.
    let mut a = Agent::new(Some(false)).direct(Register, refused("Something new"));
    let d = play(&mut a, Register).await.unwrap();
    assert_eq!((d.outcome, d.said.as_str()), ("refused", "Something new"));
}

/// The first real refusal is worth its exact words, also when it comes as a notice.
#[tokio::test(start_paused = true)]
async fn all_that_the_controller_says_is_kept_in_order_and_without_the_code() {
    let mut a = Agent::new(Some(false)).then(Register, 50, state_xml(false, "Registering controller...")).then(Register, 2000, "<Status>Code invalid or expired: 0123456789</Status>");
    let d = play(&mut a, Register).await.unwrap();
    assert_eq!(d.heard, ["Registering controller...", "Code invalid or expired: [hidden]"]);
    assert_eq!(d.said, "Code invalid or expired: [hidden]");
}

#[test]
fn a_refused_code_says_what_becomes_of_it() {
    for o in ["not_ready", "no_way"] {
        let t = says(Register, o, None, NOT_READY, Some(false));
        assert!(t.contains("It is still not registered.") && t.contains("internet at the house") && t.contains("about 10 minutes"), "{t}");
        // Without a code there is none to speak of.
        assert!(!says(CheckIn, o, None, "", Some(true)).contains("10 minutes"));
    }
    assert!(says(Register, "not_ready", None, NOT_READY, Some(false)).contains("identify it again"));
    assert!(says(Register, "bad_code", None, "", Some(false)).contains("make a new one"));
}

#[tokio::test(start_paused = true)]
async fn a_success_without_the_state_is_not_registered() {
    let mut a = Agent::new(Some(false));
    assert_eq!((outcome(&mut a, Register).await, a.count(Register)), ("not_known", 1));
    // No answer at all, but it took: the read says so.
    let mut a = Agent::new(Some(false)).direct(Register, Direct::Nothing).then(Register, 30_000, state_xml(true, "Connected"));
    assert_eq!((outcome(&mut a, Register).await, a.count(Register)), ("registered", 1));
    // It never answers again.
    let mut a = Agent::new(Some(false)).direct(Register, Direct::Nothing);
    a.dies = true;
    let d = play(&mut a, Register).await.unwrap();
    assert_eq!((d.outcome, d.state.is_none(), a.count(Register)), ("not_known", true, 1));
}

#[tokio::test(start_paused = true)]
async fn a_registered_or_silent_controller_never_gets_a_code() {
    for (registered, want) in [(Some(true), "already_registered"), (None, "no_answer")] {
        let mut a = Agent::new(registered);
        assert_eq!(play(&mut a, Register).await.unwrap_err().code, want);
        assert!(a.sent.is_empty());
    }
    // A state without the field that counts.
    struct Half(Agent);
    impl Line for Half {
        fn ask(&mut self) -> AreaResult<()> {
            self.0.queue.push_back((Instant::now(), "<GetState><Status>Connected</Status></GetState>".into()));
            Ok(())
        }
        async fn send(&mut self, job: Job, code: &str, t: Duration) -> Direct {
            self.0.send(job, code, t).await
        }
        async fn next(&mut self, until: Instant) -> Option<Notice> {
            self.0.next(until).await
        }
    }
    let mut a = Half(Agent::new(None));
    let e = carry_out(&mut a, Register, CODE_TYPED, &Hooks { before: &|| Ok(()), stage: &|_| {} }).await.unwrap_err();
    assert!(e.code == "no_answer" && a.0.sent.is_empty());
}

#[tokio::test(start_paused = true)]
async fn checking_in_and_all_it_can_say() {
    let mut a = Agent::new(Some(true)).then(CheckIn, 700, "<Status>Check in successful</Status>");
    assert_eq!(outcome(&mut a, CheckIn).await, "checked_in");
    let mut a = Agent::new(Some(true)).then(CheckIn, 700, "<Status>Check in unsuccessful</Status>");
    assert_eq!(outcome(&mut a, CheckIn).await, "not_checked_in");
    // Control4 ends the registration on the way.
    let mut a = Agent::new(Some(true)).then(CheckIn, 700, state_xml(false, "Credentials revoked."));
    assert_eq!(outcome(&mut a, CheckIn).await, "registration_ended");
    let mut a = Agent::new(Some(true)).direct(CheckIn, refused("Connections for Director are still being established.  Try re-identifying the controller and then complete the registration."));
    let d = play(&mut a, CheckIn).await.unwrap();
    assert_eq!(d.outcome, "not_ready");
    assert!(says(CheckIn, d.outcome, None, &d.said, Some(true)).ends_with("It is still registered."));
    let mut a = Agent::new(Some(true));
    assert_eq!((outcome(&mut a, CheckIn).await, a.count(CheckIn)), ("not_known", 1));
    let mut a = Agent::new(Some(false));
    assert_eq!((play(&mut a, CheckIn).await.unwrap_err().code.as_str(), a.sent.len()), ("not_registered", 0));
}

#[tokio::test(start_paused = true)]
async fn unregistering_is_proven_by_the_read() {
    let mut a = Agent::new(Some(true)).then(Unregister, 20, state_xml(false, "Credentials revoked."));
    let d = play(&mut a, Unregister).await.unwrap();
    assert_eq!((d.outcome, d.said.as_str()), ("unregistered", "Credentials revoked."));
    assert!(says(Unregister, d.outcome, None, "", Some(false)).contains("press Unregister at customer.control4.com"));
    // `<success/>`, and nothing happened.
    let mut a = Agent::new(Some(true));
    assert_eq!((outcome(&mut a, Unregister).await, a.count(Unregister)), ("still_registered", 1));
    let mut a = Agent::new(Some(true));
    a.dies = true;
    assert_eq!((outcome(&mut a, Unregister).await, a.count(Unregister)), ("not_known", 1));
    let mut a = Agent::new(Some(false));
    assert_eq!((play(&mut a, Unregister).await.unwrap_err().code.as_str(), a.sent.len()), ("not_registered", 0));
}

#[tokio::test(start_paused = true)]
async fn what_stops_it_right_before_leaves_it_unsent() {
    let mut a = Agent::new(Some(true));
    let e = carry_out(&mut a, Unregister, "", &Hooks { before: &|| Err(AreaError::read_only()), stage: &|_| {} }).await.unwrap_err();
    assert!(e.code == "read_only" && a.sent.is_empty());
    // The line itself refused: still an error, because nothing was sent.
    let mut a = Agent::new(Some(true)).direct(Unregister, Direct::NotSent(AreaError::read_only()));
    assert_eq!(play(&mut a, Unregister).await.unwrap_err().code, "read_only");
}

#[test]
fn the_code_has_ten_digits() {
    assert_eq!(ten_digits(" 012-345 6789 ").as_deref(), Some(CODE_TYPED));
    for t in ["", "012345678", "01234567890", "01234567ab", "٠١٢٣٤"] {
        assert!(ten_digits(t).is_none(), "{t}");
    }
}

#[test]
fn the_state_says_what_can_be_done_and_why_not() {
    let f = |agent, remote| Facts { name: "c".into(), project: "p".into(), os: "3.4.2".into(), pc: false, remote, agent, worked: false };
    let n = |r: Option<bool>, s: &str| Notice { whole: true, registered: r, status: Some(s.into()), services: vec!["RemoteAccess".into()], ..Default::default() };
    let v = told(&f(true, false), false, None, Some(&n(Some(true), "Connected")));
    assert_eq!((&v["registered"], &v["servers"], &v["remote_access"]), (&json!("yes"), &json!("yes"), &json!(true)));
    assert_eq!(v["can"], json!({ "register": false, "check_in": true, "unregister": true }));
    assert_eq!(v["why_not"], json!({ "register": REGISTERED }));
    let v = told(&f(true, false), false, None, Some(&n(Some(false), "No response to check-in request.  VPN connection may be invalid.")));
    assert_eq!((&v["registered"], &v["servers"], &v["remote_access"], &v["can"]["register"], &v["can"]["unregister"]), (&json!("no"), &json!("no"), &Value::Null, &json!(true), &json!(false)));
    assert_eq!(told(&f(true, false), false, None, Some(&n(Some(true), "Something new")))["servers"], "unknown");
    let none = json!({ "register": false, "check_in": false, "unregister": false });
    for v in [
        told(&f(false, false), false, None, None),
        told(&f(true, false), false, None, None),
        told(&f(true, false), true, None, Some(&n(Some(true), "Connected"))),
        told(&f(true, true), false, None, Some(&n(Some(true), "Connected"))),
        told(&f(true, false), false, Some(CheckIn), Some(&n(Some(true), "Connected"))),
    ] {
        assert_eq!(v["can"], none, "{v:#}");
        assert_eq!(v["why_not"].as_object().unwrap().len(), 3);
    }
}

#[test]
fn the_code_is_taken_out_of_a_recorded_event() {
    *CODE.lock().unwrap() = "5550001112".into();
    let mut v = json!({ "data": { "Status": "bad code 5550001112" }, "l": ["x5550001112"] });
    without_code(&mut v);
    CODE.lock().unwrap().clear();
    assert_eq!(v, json!({ "data": { "Status": "bad code [hidden]" }, "l": ["x[hidden]"] }));
}
