//! Who goes first when many ask the same Director, and what happens with a device that is silent.

mod common;

use c4_core::line::{carry, read_as, Reader, Urgency};
use c4_core::{ConnectOptions, Director, Error, Param};
use common::{echo, method_of, mock_with, quick, Reply};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LIGHT_ON: &str = "<devicecommand><command>ON</command><params></params></devicecommand>";

/// A Director that is busy with `Slow` until its answer is pushed.
fn busy(req: &str) -> Reply {
    if method_of(req) == "Slow" { Reply::Silent } else { echo(req) }
}
async fn waiting(d: &Director, n: usize) {
    for _ in 0..500 {
        if d.waiting() == n { return }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!("{} calls wait, not {n}", d.waiting());
}
fn order(sent: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    sent.lock().unwrap().iter().map(|s| method_of(s)).collect()
}
fn ask(d: &Director, who: Option<&Reader>, method: &'static str) -> tokio::task::JoinHandle<bool> {
    let (d, who) = (d.clone(), who.cloned());
    tokio::spawn(async move {
        let call = async { d.call(method, &[]).await.is_ok() };
        match who { Some(w) => read_as(&w, call).await, None => call.await }
    })
}

#[tokio::test]
async fn a_command_goes_first_and_the_background_last() {
    let m = mock_with(busy, ConnectOptions::default());
    let d = m.director.clone();
    let mut all = vec![ask(&d, None, "Slow")];
    while m.sent.lock().unwrap().is_empty() { tokio::time::sleep(Duration::from_millis(2)).await }
    let (back, left) = (Reader::new(Urgency::Background), Reader::new(Urgency::Looking));
    for (n, (who, what)) in [(Some(&back), "Back"), (Some(&left), "Left"), (None, "Page1"), (None, "Page2")].into_iter().enumerate() {
        all.push(ask(&d, who, what));
        waiting(&d, n + 1).await;
    }
    let gone = ask(&d, None, "Gone");
    waiting(&d, 5).await;
    let press = { let d = d.clone(); tokio::spawn(async move { d.send_to_device(31, "ON", "").await.is_ok() }) };
    waiting(&d, 6).await;
    // One page is left for good, another one only goes behind the rest.
    gone.abort();
    let _ = gone.await;
    left.set(Urgency::Background);
    m.push.send(b"<c4soap name=\"Slow\" result=\"1\">1</c4soap>\0".to_vec()).unwrap();
    assert!(press.await.unwrap());
    for h in all { assert!(h.await.unwrap()) }
    assert_eq!(order(&m.sent), ["Slow", "SendToDevice", "Page1", "Page2", "Back", "Left"]);
    assert_eq!(d.waiting(), 0);
}

/// What a person does is a few calls one after the other. None of the background goes between them, and it is not forgotten.
#[tokio::test]
async fn the_background_does_not_slip_in_between_the_calls_of_a_person() {
    let m = mock_with(busy, ConnectOptions::default());
    let d = m.director.clone();
    let slow = ask(&d, None, "Slow");
    while m.sent.lock().unwrap().is_empty() { tokio::time::sleep(Duration::from_millis(2)).await }
    let (back, press) = (Reader::new(Urgency::Background), Reader::new(Urgency::First));
    let mut all: Vec<_> = ["Back1", "Back2", "Back3"].into_iter().map(|b| ask(&d, Some(&back), b)).collect();
    waiting(&d, 3).await;
    let page = ask(&d, None, "Page");
    waiting(&d, 4).await;
    let work = { let (d, press) = (d.clone(), press.clone()); tokio::spawn(async move {
        read_as(&press, async { for c in ["Undo1", "Undo2", "Undo3"] { d.call(c, &[]).await.unwrap(); } }).await;
    }) };
    waiting(&d, 5).await;
    let t = Instant::now();
    m.push.send(b"<c4soap name=\"Slow\" result=\"1\">1</c4soap>\0".to_vec()).unwrap();
    work.await.unwrap();
    all.extend([slow, page]);
    for h in all { assert!(h.await.unwrap()) }
    assert_eq!(order(&m.sent), ["Slow", "Undo1", "Undo2", "Undo3", "Page", "Back1", "Back2", "Back3"]);
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    assert_eq!(d.waiting(), 0);
    // Nobody waits: nothing is held up.
    let t = Instant::now();
    read_as(&press, async { for _ in 0..20 { d.call("Quick", &[]).await.unwrap(); } }).await;
    assert!(t.elapsed() < Duration::from_millis(280), "{:?}", t.elapsed());
}

/// The same when each of the calls is made by a task of its own: a delete asks the other areas that way.
#[tokio::test]
async fn a_task_of_its_own_still_belongs_to_the_person() {
    let m = mock_with(busy, ConnectOptions::default());
    let d = m.director.clone();
    let slow = ask(&d, None, "Slow");
    while m.sent.lock().unwrap().is_empty() { tokio::time::sleep(Duration::from_millis(2)).await }
    let (back, press) = (Reader::new(Urgency::Background), Reader::new(Urgency::First));
    let all: Vec<_> = ["Back1", "Back2", "Back3"].into_iter().map(|b| ask(&d, Some(&back), b)).collect();
    waiting(&d, 3).await;
    let work = { let d = d.clone(); tokio::spawn(async move {
        read_as(&press, async {
            for c in ["Delete1", "Delete2", "Delete3"] {
                let d = d.clone();
                tokio::spawn(carry(async move { d.call(c, &[]).await.unwrap(); })).await.unwrap();
            }
        }).await;
    }) };
    waiting(&d, 4).await;
    m.push.send(b"<c4soap name=\"Slow\" result=\"1\">1</c4soap>\0".to_vec()).unwrap();
    work.await.unwrap();
    assert!(slow.await.unwrap());
    for h in all { assert!(h.await.unwrap()) }
    assert_eq!(order(&m.sent), ["Slow", "Delete1", "Delete2", "Delete3", "Back1", "Back2", "Back3"]);
}

#[tokio::test]
async fn a_silent_device_is_left_alone_until_it_answers() {
    let m = mock_with(|r| if r.contains(">394<") { Reply::Silent } else { echo(r) }, quick());
    let d = &m.director;
    let id = |n: i64| [Param::number("iddevice", n)];
    assert!(matches!(d.call("GetCodeItems", &id(394)).await, Err(Error::Timeout { .. })));
    // Nobody waits for it a second time, and the others are not held up.
    let t = Instant::now();
    assert!(matches!(d.call("GetVariablesByDevice", &id(394)).await, Err(Error::Quiet { id: 394, .. })));
    assert!(t.elapsed() < Duration::from_millis(100));
    assert!(d.call("GetCodeItems", &id(31)).await.is_ok());
    // A button is always sent.
    let on = [Param::number("iddevice", 394), Param::raw("data", LIGHT_ON)];
    assert!(matches!(d.call("SendToDevice", &on).await, Err(Error::Timeout { .. })));
    assert_eq!(order(&m.sent), ["GetCodeItems", "Ping", "GetCodeItems", "SendToDevice"]);
    // Its late answer: it is asked again at once.
    m.push.send(b"<c4soap name=\"SendToDevice\" result=\"1\"/>\0".to_vec()).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(matches!(d.call("GetVariablesByDevice", &id(394)).await, Err(Error::Timeout { .. })));
}

#[tokio::test]
async fn a_director_that_stands_still_does_not_cost_the_full_time_for_every_call() {
    let m = mock_with(|_| Reply::Silent, ConnectOptions { call_timeout: Duration::from_secs(4), ..Default::default() });
    let took = |method: &'static str| {
        let d = m.director.clone();
        async move { let t = Instant::now(); assert!(d.call(method, &[]).await.is_err()); t.elapsed() }
    };
    assert!(took("GetItems").await >= Duration::from_secs(4));
    assert!(took("GetLocale").await < Duration::from_millis(3500));
    // A change keeps its time: nobody may think it did not happen.
    assert!(took("EditItemName").await >= Duration::from_secs(4));
    // Anything that comes says that it is back.
    tokio::time::sleep(Duration::from_millis(20)).await;
    m.push.send(b"<c4soap async=\"1\" name=\"OnAlive\"/>\0".to_vec()).unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(took("GetVariables").await >= Duration::from_secs(4));
}

/// Seen in a real house as a minute in which every device seemed silent: one question was never answered, and each answer
/// after it was taken for that one.
#[tokio::test]
async fn one_lost_answer_does_not_shift_the_ones_after_it() {
    let m = mock_with(|r| if r.contains(">394<") { Reply::Silent } else { Reply::Send(format!("<c4soap name=\"{}\" result=\"1\">{}</c4soap>", method_of(r), if r.contains(">31<") { 31 } else { 32 })) }, quick());
    let d = &m.director;
    let read = |n: i64| async move { d.call("GetCodeItems", &[Param::number("iddevice", n)]).await };
    assert!(read(394).await.is_err());
    assert_eq!(read(31).await.unwrap().text(), "31");
    // Its answer comes after all, in the middle of another call: it belongs to nobody.
    m.push.send(b"<c4soap name=\"GetCodeItems\" result=\"1\">394</c4soap>\0".to_vec()).unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(read(32).await.unwrap().text(), "32");
    assert_eq!(d.common_name().await.unwrap().name, "GetCommonName");
}

/// A frozen line is closed by nobody. A quiet controller that answers keeps it, one that does not loses it.
#[tokio::test]
async fn a_dead_line_is_given_up_and_a_quiet_one_is_kept() {
    let ms = Duration::from_millis;
    let m = mock_with(echo, ConnectOptions::default());
    let d = m.director.clone();
    assert!(tokio::time::timeout(ms(900), d.watch(ms(60), ms(300))).await.is_err(), "it answers every time");
    let asked = order(&m.sent).iter().filter(|c| *c == "Ping").count();
    assert!((3..=15).contains(&asked), "{asked} questions in 0.9 s");
    assert!(d.is_connected());

    let m = mock_with(|_| Reply::Silent, ConnectOptions::default());
    let d = m.director.clone();
    let t = Instant::now();
    let why = tokio::time::timeout(Duration::from_secs(5), d.watch(ms(60), ms(300))).await.expect("it is given up");
    assert!(t.elapsed() >= ms(300) && why.contains("has not answered"), "{why} after {:?}", t.elapsed());
    assert!(!d.is_connected());
}

/// While the controller works on something long, nobody takes the line away from it.
#[tokio::test]
async fn a_long_answer_is_waited_for() {
    let m = mock_with(busy, ConnectOptions::default());
    let d = m.director.clone();
    let slow = ask(&d, None, "Slow");
    while m.sent.lock().unwrap().is_empty() { tokio::time::sleep(Duration::from_millis(2)).await }
    let look = { let d = d.clone(); tokio::spawn(async move { d.watch(Duration::from_millis(40), Duration::from_millis(150)).await }) };
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(d.is_connected() && !look.is_finished());
    m.push.send(b"<c4soap name=\"Slow\" result=\"1\">1</c4soap>\0".to_vec()).unwrap();
    assert!(slow.await.unwrap());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(d.is_connected() && !look.is_finished());
    look.abort();
}

/// A change that takes longer than anybody waits is still worked on: the line is kept for a while more, and then given up.
#[tokio::test]
async fn a_change_that_was_given_up_on_keeps_the_line_longer() {
    let ms = Duration::from_millis;
    let m = mock_with(|_| Reply::Silent, ConnectOptions { call_timeout: ms(100), ..ConnectOptions::default() });
    let d = m.director.clone();
    let t = Instant::now();
    let look = { let d = d.clone(); tokio::spawn(async move { d.watch(ms(60), ms(400)).await }) };
    assert!(matches!(d.call("RemoveItem", &[Param::number("iditem", 7)]).await, Err(Error::Timeout { .. })));
    tokio::time::sleep(ms(600)).await;
    assert!(d.is_connected(), "given up after {:?}", t.elapsed());
    let why = tokio::time::timeout(Duration::from_secs(5), look).await.expect("not for ever").unwrap();
    assert!(t.elapsed() >= ms(900) && why.contains("has not answered"), "{why} after {:?}", t.elapsed());
}
