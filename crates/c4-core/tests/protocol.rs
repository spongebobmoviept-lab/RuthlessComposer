//! Behaviour of the connection against a scripted Director: reply/event demultiplexing,
//! framing across chunks, timeouts, faults, cancellation and shutdown. No network.

mod common;

use c4_core::{ConnectOptions, Director, Error, Event, Identity, Param, RequestOptions, Response};
use common::{echo, method_of, mock, mock_with, quick, Reply};
use std::time::Duration;

fn assert_send_sync<T: Send + Sync + Clone + 'static>() {}

#[test]
fn director_is_cheap_shared_state() {
    assert_send_sync::<Director>();
    assert_send_sync::<Event>();
    fn assert_send<T: Send>() {}
    assert_send::<Response>();
    assert_send::<Error>();
}

#[tokio::test]
async fn reply_is_matched_and_parsed() {
    let m = mock_with(
        |req| {
            assert!(req.contains("name=\"GetDirectorInfo\""));
            Reply::Send(
                "<c4soap name=\"GetDirectorInfo\" result=\"1\"><directorinfo><name>Demo</name>\
                 <uuid>demo-uuid</uuid><devId>0</devId></directorinfo></c4soap>"
                    .to_string(),
            )
        },
        ConnectOptions::default(),
    );
    let r = m.director.director_info().await.unwrap();
    assert!(r.ok());
    assert_eq!(r.name, "GetDirectorInfo");
    assert_eq!(c4_core::decode::director_info(&r.root).name, "Demo");
    assert!(r.raw.starts_with("<c4soap name=\"GetDirectorInfo\""));
    let s = m.director.stats();
    assert_eq!((s.requests, s.replies, s.events), (1, 1, 0));
}

#[tokio::test]
async fn fault_with_result_1_is_not_ok() {
    let m = mock_with(
        |req| {
            Reply::Send(format!(
                "<c4soap name=\"{}\" result=\"1\"><fault><error>Error occurred while handling request: \
                 Unknown or invalid method</error></fault></c4soap>",
                method_of(req)
            ))
        },
        ConnectOptions::default(),
    );
    let r = m.director.call("NoSuchMethod", &[]).await.unwrap();
    assert_eq!(r.result.as_deref(), Some("1"));
    assert!(!r.ok());
    assert!(r.fault().unwrap().contains("Unknown or invalid method"));
    assert!(matches!(r.check(), Err(Error::Fault { .. })));
}

#[tokio::test]
async fn events_are_split_from_replies_and_broadcast() {
    let m = mock_with(
        |req| {
            // An event lands in the same write as the reply, before it.
            Reply::Send(format!(
                "<c4soap async=\"1\" name=\"OnAlive\" result=\"0\"><param name=\"status\" type=\"string\">Idle</param></c4soap>\0\
                 <c4soap name=\"{}\" result=\"1\"><success/></c4soap>",
                method_of(req)
            ))
        },
        ConnectOptions::default(),
    );
    let mut a = m.director.events();
    let mut b = m.director.clone().events();
    let r = m.director.enable_events().await.unwrap();
    assert!(r.ok());
    assert_eq!(r.name, "EnableEvents");
    for rx in [&mut a, &mut b] {
        let ev = tokio::time::timeout(Duration::from_secs(1), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ev.name, "OnAlive");
        assert_eq!(ev.param_text("status"), Some("Idle"));
    }
    // An unsolicited event with nothing pending.
    m.push
        .send(
            b"<c4soap async=\"1\" name=\"OnDataToUI\" result=\"0\"><param name=\"iddevice\" type=\"ulong\">32</param>\
              <param name=\"data\" type=\"xml\"><audio_delay/></param></c4soap>\0"
                .to_vec(),
        )
        .unwrap();
    let ev = tokio::time::timeout(Duration::from_secs(1), a.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!((ev.name.as_str(), ev.device_id()), ("OnDataToUI", Some(32)));
    assert_eq!(m.director.stats().events, 2);
    assert_eq!(m.director.stats().replies, 1);
}

#[tokio::test]
async fn enable_events_sends_the_enable_param() {
    let m = mock();
    m.director.enable_events().await.unwrap();
    m.director.disable_events().await.unwrap();
    let sent = m.sent.lock().unwrap().clone();
    assert!(sent[0].contains("<param name=\"enable\" type=\"bool\">1</param>"));
    assert!(sent[1].contains("<param name=\"enable\" type=\"bool\">0</param>"));
}

#[tokio::test]
async fn a_reply_may_arrive_in_many_pieces() {
    let m = mock_with(|_| Reply::Silent, ConnectOptions::default());
    let body: String = (0..5000)
        .map(|i| format!("<item><id>{i}</id><name>Item {i}</name></item>"))
        .collect();
    let doc = format!("<c4soap name=\"GetItems\" result=\"1\"><systemitems>{body}</systemitems></c4soap>\0");
    let push = m.push.clone();
    let bytes = doc.into_bytes();
    let feeder = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        for piece in bytes.chunks(997) {
            push.send(piece.to_vec()).unwrap();
            tokio::task::yield_now().await;
        }
    });
    let r = m.director.get_items(None).await.unwrap();
    feeder.await.unwrap();
    assert!(r.ok());
    assert_eq!(r.root.iter("item").count(), 5000);
}

#[tokio::test]
async fn timeout_then_late_reply_is_not_given_to_the_next_call() {
    let m = mock_with(
        |req| {
            if method_of(req) == "Slow" {
                Reply::Silent
            } else {
                echo(req)
            }
        },
        quick(),
    );
    let err = m.director.call("Slow", &[]).await.unwrap_err();
    assert!(
        matches!(err, Error::Timeout { ref method } if method == "Slow"),
        "{err:?}"
    );
    // The answer to "Slow" shows up late, then a new call is made.
    m.push
        .send(b"<c4soap name=\"Slow\" result=\"1\">late</c4soap>\0".to_vec())
        .unwrap();
    let r = m.director.call("GetCommonName", &[]).await.unwrap();
    assert_eq!(r.name, "GetCommonName");
    assert_eq!(r.text(), "7");
    assert_eq!(m.director.stats().orphan_replies, 1);
}

#[tokio::test]
async fn a_request_that_is_never_answered_does_not_shift_later_replies() {
    let m = mock_with(
        |req| {
            if method_of(req) == "Lost" {
                Reply::Silent
            } else {
                echo(req)
            }
        },
        quick(),
    );
    assert!(matches!(m.director.call("Lost", &[]).await, Err(Error::Timeout { .. })));
    for name in ["GetLocale", "GetCountry", "GetLocale"] {
        let r = m.director.call(name, &[]).await.unwrap();
        assert_eq!(r.name, name);
    }
}

#[tokio::test]
async fn per_call_timeout_overrides_the_default() {
    let m = mock_with(|_| Reply::Silent, ConnectOptions::default());
    let opts = RequestOptions {
        timeout: Some(Duration::from_millis(50)),
        ..RequestOptions::default()
    };
    let t = std::time::Instant::now();
    assert!(matches!(
        m.director.call_with("X", &[], &opts).await,
        Err(Error::Timeout { .. })
    ));
    assert!(t.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn a_cancelled_call_does_not_break_the_connection() {
    let m = mock_with(
        |req| {
            if method_of(req) == "Slow" {
                Reply::Silent
            } else {
                echo(req)
            }
        },
        ConnectOptions::default(),
    );
    let d = m.director.clone();
    let h = tokio::spawn(async move { d.call("Slow", &[Param::string("big", "x".repeat(200_000))]).await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    h.abort();
    let _ = h.await;
    // The whole request went out even though its caller is gone ...
    {
        let sent = m.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].ends_with("</c4soap>\0") && sent[0].len() > 200_000);
    }
    // ... and the next call is matched to its own reply, with the stale one dropped.
    m.push
        .send(b"<c4soap name=\"Slow\" result=\"1\">late</c4soap>\0".to_vec())
        .unwrap();
    let r = m.director.call("GetCommonName", &[]).await.unwrap();
    assert_eq!(r.name, "GetCommonName");
}

#[tokio::test]
async fn many_tasks_share_one_connection() {
    let m = mock();
    let mut handles = Vec::new();
    for i in 0..60 {
        let d = m.director.clone();
        handles.push(tokio::spawn(async move {
            let name = format!("Method{i}");
            let r = d.call(&name, &[Param::number("n", i)]).await.unwrap();
            assert_eq!(r.name, name);
        }));
    }
    for h in handles {
        h.await.unwrap();
    }
    assert_eq!(m.sent.lock().unwrap().len(), 60);
    let s = m.director.stats();
    assert_eq!((s.requests, s.replies, s.orphan_replies), (60, 60, 0));
}

#[tokio::test]
async fn no_reply_requests_do_not_wait_and_do_not_confuse_matching() {
    let m = mock();
    m.director.send_no_reply("GetControllerDisabled", &[]).unwrap();
    m.director.send_to_device_no_reply(32, "GET_PROPERTIES", "").unwrap();
    let r = m.director.common_name().await.unwrap();
    assert_eq!(r.name, "GetCommonName");
    let sent = m.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 3);
    assert!(sent[0].contains("async=\"True\" />"));
    assert!(sent[1].contains("name=\"SendToDeviceAsync\"") && sent[1].contains("async=\"True\">"));
    assert!(sent[2].contains("async=\"False\""));
}

#[tokio::test]
async fn a_reply_that_is_not_xml_is_an_error_and_the_connection_survives() {
    let m = mock_with(
        |req| {
            if method_of(req) == "Broken" {
                Reply::Send("<c4soap name=\"Broken\" result=\"1\"><a></c4soap>".to_string())
            } else {
                echo(req)
            }
        },
        ConnectOptions::default(),
    );
    match m.director.call("Broken", &[]).await {
        Err(Error::Xml { raw, .. }) => assert!(raw.contains("<a></c4soap>")),
        other => panic!("expected an XML error, got {other:?}"),
    }
    assert_eq!(m.director.call("GetLocale", &[]).await.unwrap().name, "GetLocale");
    assert_eq!(m.director.stats().bad_documents, 1);
}

#[tokio::test]
async fn latin1_bytes_do_not_drop_the_document() {
    let m = mock_with(|_| Reply::Silent, ConnectOptions::default());
    let push = m.push.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        push.send(b"<c4soap name=\"GetItem\" result=\"1\"><item><name>Caf\xe9</name></item></c4soap>\0".to_vec())
            .unwrap();
    });
    let r = m.director.get_item(5).await.unwrap();
    assert_eq!(r.root.find_text("item/name"), Some("Café"));
}

#[tokio::test]
async fn hangup_fails_the_waiting_call_and_later_calls() {
    let m = mock_with(|_| Reply::Hangup, ConnectOptions::default());
    let err = m.director.call("GetItems", &[]).await.unwrap_err();
    assert!(matches!(err, Error::Closed(_)), "{err:?}");
    let why = tokio::time::timeout(Duration::from_secs(1), m.director.closed())
        .await
        .unwrap();
    assert!(!why.is_empty());
    assert!(!m.director.is_connected());
    assert!(matches!(m.director.call("GetItems", &[]).await, Err(Error::Closed(_))));
    assert!(matches!(m.director.send_no_reply("X", &[]), Err(Error::Closed(_))));
}

#[tokio::test]
async fn close_ends_the_session() {
    let m = mock();
    assert!(m.director.is_connected());
    m.director.ping().await.unwrap();
    let other = m.director.clone();
    m.director.close().await;
    assert!(!other.is_connected());
    assert!(matches!(other.ping().await, Err(Error::Closed(_))));
}

#[tokio::test]
async fn add_calls_return_the_new_id() {
    let m = mock_with(
        |req| {
            match method_of(req).as_str() {
            "AddDevice" => Reply::Send(
                "<c4soap name=\"AddDevice\" result=\"1\"><devices><protocol>559</protocol><proxy>560</proxy></devices></c4soap>".into(),
            ),
            "AddVariable" => Reply::Send("<c4soap name=\"AddVariable\" result=\"1\">1005</c4soap>".into()),
            _ => Reply::Send(format!("<c4soap name=\"{}\" result=\"1\"><error>No driver specified</error></c4soap>", method_of(req))),
        }
        },
        ConnectOptions::default(),
    );
    let (r, id) = m
        .director
        .add_variable("TestVar", "0", c4_core::variable_type::NUMBER, false, "")
        .await
        .unwrap();
    assert!(r.ok());
    assert_eq!(id, Some(1005));
    let (r, id) = m.director.add_device(19, "Test Light", "light_v2").await.unwrap();
    assert_eq!(id, Some(559));
    assert_eq!(r.added_device_ids(), vec![559, 560]);
    let (r, id) = m.director.add_room(4, "Test Room", None).await.unwrap();
    assert!(!r.ok());
    assert_eq!(id, None);
    assert_eq!(r.fault(), Some("No driver specified"));
}

#[tokio::test]
async fn find_agent_id_reads_type_9_items() {
    let m = mock_with(
        |_| {
            Reply::Send(
                "<c4soap name=\"GetItems\" result=\"1\"><systemitems><item><id>1</id><name>Demo</name><type>1</type><subitems>\
                 <item><id>40</id><name>Advanced Lighting</name><type>7</type></item>\
                 <item><id>3</id><name>Advanced Lighting</name><type>9</type></item>\
                 </subitems></item></systemitems></c4soap>"
                    .into(),
            )
        },
        ConnectOptions::default(),
    );
    assert_eq!(m.director.find_agent_id("Advanced Lighting").await.unwrap(), Some(3));
    assert_eq!(m.director.find_agent_id("Nope").await.unwrap(), None);
}

#[tokio::test]
async fn connect_reports_a_missing_identity_file_without_touching_the_network() {
    let id = Identity::new("/nonexistent/cert.pem", "/nonexistent/key.pem");
    match Director::connect("192.0.2.1", 5021, &id).await {
        Err(Error::Invalid(m)) => assert!(m.contains("certificate")),
        other => panic!("expected an identity error, got {other:?}"),
    }
}

#[tokio::test]
async fn a_look_only_connection_never_sends_a_change() {
    let m = mock();
    let clone = m.director.clone();
    m.director.set_read_only(true);
    let e = clone.edit_item_name(5, "Den").await.unwrap_err();
    assert!(matches!(&e, Error::ReadOnly { call } if call == "EditItemName"), "{e:?}");
    assert!(clone.send_no_reply("SendToDeviceAsync", &[]).is_err());
    assert!(clone.send_to_device(5, "ON", "").await.is_err());
    assert!(clone.restore_project("<currentstate/>", true).await.is_err());
    // Reads, agent questions and the event stream go on.
    clone.ping().await.unwrap();
    clone.enable_events().await.unwrap();
    clone.get_scene_list(9).await.unwrap();
    let sent: Vec<String> = m.sent.lock().unwrap().iter().map(|r| method_of(r)).collect();
    assert!(!sent.iter().any(|s| s == "EditItemName" || s == "SendToDeviceAsync" || s == "Download"), "{sent:?}");
    assert!(sent.ends_with(&["Ping".into(), "EnableEvents".into(), "SendToDevice".into()]), "{sent:?}");
    m.director.set_read_only(false);
    clone.edit_item_name(5, "Den").await.unwrap();
}

#[tokio::test]
async fn a_practice_run_reads_and_stops_at_the_first_change() {
    let m = mock();
    let run = std::sync::Arc::new(c4_core::guard::Practice::default());
    let d = m.director.practice(run.clone());
    d.ping().await.unwrap();
    let e = d.edit_item_name(5, "Den").await.unwrap_err();
    assert!(matches!(e, Error::Practice { .. }));
    let s = run.stopped();
    assert_eq!((s.len(), s[0].call.as_str(), s[0].what.as_str()), (1, "EditItemName", "iditem=5 name=Den"));
    assert_eq!(m.sent.lock().unwrap().len(), 1, "only the Ping went out");
    // The connection itself is not in practice.
    m.director.edit_item_name(5, "Den").await.unwrap();
}
