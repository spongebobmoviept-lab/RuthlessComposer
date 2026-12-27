//! Customers, devices, outlets, restarts, and which one is this house.
use super::*;
use c4_ctx::{OpSet, Program, Run};

#[tokio::test(start_paused = true)]
async fn customers_and_what_they_do_not_tell() {
    let d = Desk::on();
    let v = d.ok("customers", json!({})).await;
    assert_eq!(v["customers"].as_array().unwrap().len(), 2);
    assert_eq!(v["customers"][0]["locations"][0], json!({ "id": MAIN, "name": "Main House", "address": "1 Example Street", "offline": 1 }));
    assert_eq!((&v["customers"][1]["online"], &v["customers"][0]["locations"][1]["offline"]), (&Value::Null, &Value::Null), "not known is not 0");
    assert!(!v.to_string().contains("555-01") && !v.to_string().contains('@'), "no phone, no email");
    for (words, n) in [("HOUSE lake", 1), ("sample maple", 1), ("example street 2", 1), ("nobody", 0), ("", 2)] {
        assert_eq!(d.ok("customers", json!({ "search": words })).await["customers"].as_array().unwrap().len(), n, "{words}");
    }
    assert_eq!(d.stand.count("GET v2/customers"), 1, "the search asks nobody");
    let rows = d.stand.asked()[0].path.clone();
    assert_eq!(rows, "/v2/customers?limit=1000&includeDeviceCount=false&offset=0");
    // The name of the list is not known: these are taken, another one is said plainly.
    for name in ["items", "customers", "data", ""] {
        let list = json!([{ "customerId": LAKE, "name": "Lake House" }]);
        d.stand.instead("GET v2/customers", Answer::Json(200, if name.is_empty() { list } else { json!({ name: list }) }), 1);
        assert_eq!(d.ok("customers", json!({ "again": true })).await["customers"].as_array().unwrap().len(), 1, "{name}");
    }
    d.stand.instead("GET v2/customers", Answer::Json(200, json!({ "odd": [] })), 1);
    assert_eq!(d.err("customers", json!({ "again": true })).await.code, "strange_answer");
}

#[tokio::test(start_paused = true)]
async fn devices_and_their_states() {
    let d = Desk::on();
    let v = d.ok("devices", json!({ "location": MAIN })).await;
    assert_eq!((v["devices"].as_array().unwrap().len(), v["found"].as_array().unwrap().len()), (7, 3));
    let state = |id: &str| v["devices"].as_array().unwrap().iter().find(|r| r["id"] == id).unwrap()["state"].clone();
    assert_eq!((state(EA1), state(WAP), state(CAMERA), state(AMP)), (json!("online"), json!("limited"), json!("limited"), json!("offline")));
    assert_eq!((&v["devices"][0]["room"], &v["hub"]["is"], &v["location"]["customer"]), (&json!("Rack"), &json!("yes"), &json!("Lake House")));
    d.stand.device(AMP, |v| drop(v.as_object_mut().unwrap().remove("connectionState")));
    let v = d.ok("device", json!({ "id": AMP })).await;
    assert_eq!((&v["device"]["state"], &v["device"]["state_says"], &v["can"]["restart"]), (&json!("unknown"), &json!("Not checked"), &json!(false)));
    let v = d.ok("device", json!({ "id": SWITCH })).await;
    assert_eq!((&v["hub"]["name"], &v["can"], &v["controller"]), (&json!("Router"), &json!({ "restart": true, "outlets": false, "register": false }), &Value::Null));
    let v = d.ok("notifications", json!({ "open": true })).await;
    assert_eq!((v["items"].as_array().unwrap().len(), &v["items"][0]["device"], &v["items"][0]["up_at"]), (1, &json!(AMP), &Value::Null));
    let v = d.ok("locations", json!({ "customer": LAKE })).await;
    assert_eq!((v["locations"].as_array().unwrap().len(), &v["locations"][0]["router"]["is"]), (2, &json!("yes")));
    for bad in ["../x", "", "aaaaaaaaaaaaaaaaaaaaaa0g", "aaaaaaaaaaaaaaaaaaaaaa01?x=1"] {
        assert_eq!(d.err("devices", json!({ "location": bad })).await.status, 400);
    }
}

#[tokio::test(start_paused = true)]
async fn a_restart_asks_with_names_and_goes_out_once() {
    let d = Desk::on();
    let ask = json!({ "device": SWITCH });
    let e = d.err("restart", ask.clone()).await;
    let q = detail(&e);
    assert_eq!(q["says"], "Restart the switch \"Rack Switch\" at Lake House, Main House? It is off for some minutes, and everything that is plugged into it too.");
    assert_eq!(q["type"], Value::Null);
    assert!(!e.message.contains("Lake") && !e.message.contains("Rack"), "the message goes into the log");
    assert_eq!(q["yes"], Value::Null, "nothing in it opens anything");
    // The same question again is the same one, and it stands in the status until it is answered.
    assert_eq!(d.asks("restart", ask.clone()).await, q["ask"]);
    assert_eq!(d.status().await["questions"], json!([q]));
    // A plain confirm, its number as a yes, a guess: still only a question.
    for a in [json!({ "device": SWITCH, "confirm": true }), json!({ "device": SWITCH, "yes": q["ask"] }), json!({ "device": SWITCH, "yes": true, "typed": "Rack Switch" })] {
        assert_eq!(d.err("restart", a).await.code, "needs_yes");
    }
    assert_eq!(d.err("answer", json!({ "ask": "guess", "yes": true })).await.code, "question_over");
    // No is no, and it is over.
    assert_eq!(d.ok("answer", json!({ "ask": q["ask"], "yes": false })).await["sent"], false);
    assert_eq!(d.err("answer", json!({ "ask": q["ask"], "yes": true })).await.code, "question_over");
    assert_eq!(d.status().await["questions"], json!([]));
    // An old one, and one after which something changed, are asked anew.
    let old = d.asks("restart", ask.clone()).await;
    tokio::time::sleep(std::time::Duration::from_secs(601)).await;
    assert_eq!(d.status().await["questions"], json!([]));
    let e = d.err("answer", json!({ "ask": old, "yes": true })).await;
    assert!(e.code == "needs_yes" && e.message.contains("Read it again") && detail(&e)["ask"] != old);
    d.stand.device(SWITCH, |v| v["name"] = json!("Other Switch"));
    let e = d.err("answer", json!({ "ask": detail(&e)["ask"], "yes": true })).await;
    assert!(e.code == "needs_yes" && detail(&e)["says"].as_str().unwrap().contains("Other Switch"));
    d.stand.device(SWITCH, |v| v["name"] = json!("Rack Switch"));
    assert!(d.changes().is_empty());

    let v = d.with_yes("restart", ask.clone()).await.unwrap();
    assert_eq!(v, json!({ "sent": true, "device": SWITCH, "name": "Rack Switch", "was": "online", "live": true }));
    assert_eq!(d.changes(), ["POST v1/devices/reset"]);
    assert_eq!(d.stand.changes()[0].body, json!({ "deviceId": SWITCH }));
    // Not again before it was gone and is back.
    assert!(d.err("restart", ask.clone()).await.message.contains("a moment ago"));
    for s in ["STATE4", "STATE1"] {
        d.stand.device(SWITCH, |v| v["connectionState"] = json!(s));
        d.ok("devices", json!({ "location": MAIN, "again": true })).await;
    }
    assert_eq!(d.err("restart", ask).await.code, "needs_yes");
    for (id, why) in [(CAMERA, "no line"), (AMP, "does not answer"), ("aaaaaaaaaaaaaaaaaaaaaa08", "only saw")] {
        assert!(d.err("restart", json!({ "device": id })).await.message.contains(why));
    }
    assert!(detail(&d.err("restart", json!({ "device": ROUTER })).await)["warnings"][0].as_str().unwrap().contains("the router of this house"));
}

#[tokio::test(start_paused = true)]
async fn outlets_count_from_one_and_their_states_from_zero() {
    let d = Desk::on();
    let v = d.ok("outlets", json!({ "device": WATTBOX })).await;
    assert_eq!(v["known"], true);
    let o = v["outlets"].as_array().unwrap();
    assert_eq!(o[0], json!({ "outlet": 1, "name": "Receiver", "on": true, "can_switch": true, "why_not": null, "can_restart": true, "why_not_restart": null, "tripped": false, "watts": 41.5, "amps": 0.4, "network": false, "plugged": [], "mode": "NORMAL", "modes": ["NORMAL", "RESET_ONLY", "DISABLED"], "delay": 2 }));
    let can: Vec<(bool, bool)> = o.iter().map(|o| (o["can_switch"].as_bool().unwrap(), o["can_restart"].as_bool().unwrap())).collect();
    assert_eq!(can, [(true, true), (true, false), (true, true), (false, false), (false, true), (false, false), (true, false)]);
    assert!(o.iter().all(|o| o["can_switch"] == o["why_not"].is_null() && o["can_restart"] == o["why_not_restart"].is_null()));
    assert_eq!((&o[2]["network"], &o[6]["tripped"], &o[1]["on"]), (&json!(true), &json!(true), &json!(false)));

    // The first and the last one: what is sent is the number.
    for (n, i) in [(1, 0), (7, 6)] {
        d.stand.forget();
        let v = d.with_yes("outlet_set", json!({ "device": WATTBOX, "outlet": n, "do": "off" })).await.unwrap();
        assert_eq!((&v["done"], &v["on"], &v["outlet"]), (&json!(true), &json!(false), &json!(n)));
        assert_eq!(d.changes(), ["POST v1/wattbox/outlet/off"]);
        assert_eq!(d.stand.changes()[0].body, json!({ "deviceId": WATTBOX, "outlet": n }));
        d.stand.change(|w| assert_eq!(w.outlets["outletStatus"][i], false));
    }
    d.stand.forget();
    // What is not offered is refused here too.
    for (n, what) in [(4, "on"), (4, "off"), (4, "restart"), (5, "off"), (6, "on"), (6, "restart"), (2, "restart"), (0, "on"), (8, "on")] {
        let e = d.err("outlet_set", json!({ "device": WATTBOX, "outlet": n, "do": what })).await;
        assert!(e.code != "needs_yes", "{n} {what}: {e:?}");
    }
    assert_eq!(d.ok("outlet_set", json!({ "device": WATTBOX, "outlet": 2, "do": "off" })).await["sent"], false, "it is off already");
    for a in [json!({ "device": WATTBOX, "outlet": "all", "do": "off" }), json!({ "device": WATTBOX, "do": "off" }), json!({ "device": WATTBOX, "outlet": 1, "do": "resetall" }), json!({ "device": SWITCH, "outlet": 1, "do": "on" })] {
        assert_eq!(d.err("outlet_set", a).await.status, 400);
    }
    assert!(d.changes().is_empty());
    // The WattBox has no line to OvrC.
    d.stand.device(WATTBOX, |v| v["connectionState"] = json!("STATE3"));
    assert!(d.err("outlet_set", json!({ "device": WATTBOX, "outlet": 2, "do": "on" })).await.message.contains("no line to OvrC"));
}

#[tokio::test(start_paused = true)]
async fn what_feeds_the_network_wants_its_name_typed() {
    let d = Desk::on();
    let yes = |ask: &Value, typed: Option<&str>| {
        let mut a = json!({ "ask": ask, "yes": true });
        if let Some(t) = typed { a["typed"] = json!(t) }
        a
    };
    let e = d.err("outlet_network", json!({ "device": WATTBOX, "outlet": 3, "do": "off" })).await;
    assert_eq!(detail(&e)["type"], "Modem");
    assert!(detail(&e)["says"].as_str().unwrap().starts_with("Switch off outlet 3, \"Modem\", at Lake House, Main House? It looks like the way to this house."));
    let ask = &detail(&e)["ask"];
    for typed in [None, Some("Modern"), Some("")] {
        let e = d.err("answer", yes(ask, typed)).await;
        assert!(e.code == "wrong_name" && e.message.contains("not the name of this outlet") && d.changes().is_empty());
    }
    assert_eq!(d.ok("answer", yes(ask, Some(" modem "))).await["done"], true, "a wrong name did not use up the question");
    // Switching it on needs no name.
    assert_eq!(detail(&d.err("outlet_set", json!({ "device": WATTBOX, "outlet": 3, "do": "on" })).await)["type"], Value::Null);
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_does_not_fit_together_switches_nothing() {
    let names = |l: Value| json!({ "outlets": l });
    let one = |n: Value| json!({ "number": n, "name": "Fan", "outletMethod": "NORMAL" });
    let odd: Vec<(Option<Value>, Option<Value>)> = vec![
        (None, Some(names(json!([one(json!(0)), one(json!(1))])))),
        (None, Some(names(json!([one(json!(1)), one(json!(1))])))),
        (None, Some(names(json!([one(json!(1.5))])))),
        (None, Some(names(json!([one(json!(8))])))),
        (None, Some(names(json!([])))),
        (None, Some(json!({}))),
        (Some(json!({ "outletStatus": [true] })), None),
        (Some(json!({ "outletStatus": [1, 0, 1, 1, 1, 1, 1] })), None),
        (Some(json!({})), None),
    ];
    for (s, n) in odd {
        let d = Desk::on();
        let shown = format!("{s:?} {n:?}");
        d.stand.change(|w| {
            w.outlets = s.unwrap_or(w.outlets.clone());
            w.outlet_names = n.unwrap_or(w.outlet_names.clone());
        });
        let v = d.ok("outlets", json!({ "device": WATTBOX })).await;
        assert_eq!((&v["known"], v["outlets"].as_array().unwrap().len()), (&json!(false), 0), "{shown}");
        assert!(v["says"].as_str().unwrap().contains("Tools > Power outlets"));
        assert_eq!(d.err("outlet_set", json!({ "device": WATTBOX, "outlet": 1, "do": "off" })).await.status, 501);
        assert!(d.changes().is_empty());
    }
    // No method named: neither switch nor restart.
    let d = Desk::on();
    d.stand.change(|w| w.outlet_names["outlets"][0]["outletMethod"] = Value::Null);
    let v = d.ok("outlets", json!({ "device": WATTBOX })).await;
    assert_eq!((&v["outlets"][0]["can_switch"], &v["outlets"][0]["can_restart"]), (&json!(false), &json!(false)));
    // OvrC's own no.
    d.stand.instead("POST v1/wattbox/outlet/off", Answer::Json(500, message(2004, "")), 1);
    assert!(d.with_yes("outlet_set", json!({ "device": WATTBOX, "outlet": 7, "do": "off" })).await.unwrap_err().message.contains("cannot be switched off"));
}

#[tokio::test(start_paused = true)]
async fn this_house_is_found_by_its_mac_and_never_by_its_name() {
    let d = Desk::on();
    assert_eq!(d.ok("this_house", json!({})).await["project"], false);
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    let v = d.ok("this_house", json!({})).await;
    assert_eq!((&v["how"], &v["found"]["location"], &v["found"]["device"], &v["found"]["names"]["customer"]), (&json!("mac"), &json!(MAIN), &json!(EA1), &json!("Lake House")));
    assert_eq!(d.ok("this_house", json!({})).await["how"], "remembered");
    let kept = std::fs::read_to_string(d.dir.path().join("ovrc/houses.json")).unwrap();
    assert!(!kept.contains("Lake"), "ids only");
    // The same name, another controller.
    connected(&d.ctx, Some(("control4_ea3_000FFF0000EE", "Lake House", 9)));
    assert_eq!(d.ok("this_house", json!({ "look": true })).await["found"], Value::Null);
    // Another name: only on the button.
    let d = Desk::on();
    connected(&d.ctx, Some((EA1_NAME, "Untitled", 9)));
    assert_eq!(d.ok("this_house", json!({})).await["found"], Value::Null);
    let v = d.ok("this_house", json!({ "look": true })).await;
    assert_eq!((&v["found"]["location"], &v["of"]), (&json!(MAIN), &json!(3)));
    // Twice: the person chooses.
    let d = Desk::on();
    connected(&d.ctx, Some((EA1_NAME, "Lake", 9)));
    d.stand.device("aaaaaaaaaaaaaaaaaaaaaa11", |v| v["macAddress"] = json!("00-0f-ff-00-00-01"));
    let v = d.ok("this_house", json!({})).await;
    assert_eq!((&v["found"], v["several"].as_array().unwrap().len()), (&Value::Null, 2));
}

fn program(d: &Desk) -> Program {
    Program::new(d.ctx.clone(), vec![OpSet { key: crate::KEY, ops: OPS, dispatch: |op, args, ctx| Box::pin(async move { dispatch(&op, args, &ctx).await }) }])
}

#[tokio::test]
async fn a_practice_run_sends_nothing_and_an_ai_does_not_sign_in() {
    let d = Desk::on();
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    let p = program(&d);
    for (op, a) in [("restart", json!({ "device": SWITCH })), ("outlet_network", json!({ "device": WATTBOX, "outlet": 3, "do": "off" })), ("register", json!({ "device": EA1, "location": MAIN, "account": ACCOUNT }))] {
        let v = p.run("ovrc", op, a, Run::person(0).practice(true)).await.unwrap();
        assert!(v["first_change"].is_object() || v["first_change"].is_string(), "{op}: {v}");
    }
    for (op, a) in [("sign_out", json!({})), ("sign_in", json!({ "email": EMAIL, "password": "x" })), ("dealer_code", json!({ "code_secret": "" }))] {
        p.run("ovrc", op, a, Run::person(0).practice(true)).await.unwrap();
    }
    assert!(d.changes().is_empty() && d.logins() == 0);
    let mine: Vec<&str> = OPS.iter().filter(|o| o.person).map(|o| o.name).collect();
    assert_eq!(mine, ["outlet_network", "answer", "sign_in", "sign_in_code", "sign_in_paste", "sign_out", "dealer_code", "register", "register_again", "register_code", "names_network", "port_network", "unit_restart", "update_start", "update_stop", "os_update", "os_stop", "range_change", "vlan_change", "firewall_change", "forward_change", "internet_change", "auto_restart", "network_back", "address_change", "hub_clock", "self_restart", "self_restart_host", "self_restart_rule", "self_restart_times", "timer_set", "battery_change", "alarm_change", "button_empty", "button_press", "power_back", "wifi_net", "wifi_net_change", "wifi_net_new", "wifi_net_delete", "wifi_net_back", "wifi_apply", "wifi_share", "wifi_groups", "wifi_group_pause", "routine_delete", "director_stop", "controller_logs", "controller_command", "cloud_backup_restore", "room_delete", "camera_messages", "camera_picture", "camera_delete", "recorder_erase", "recorder_raid", "recorder_raid_new", "recorder_raid_delete", "recorder_sign_in", "recorder_users", "cameras_hand_over", "cameras_ask_access", "av_set_own", "av_delete", "av_sound_new", "av_picture", "av_secrets", "av_sign_in_set", "av_key_set", "client_invite", "client_invite_again", "client_reach", "client_change", "client_delete", "button_delete", "button_run", "plan_new", "plan_mail_again", "plan_four", "customer_data", "group_new", "group_change", "group_delete", "colleague_free", "colleague_link", "colleague_change", "colleague_mail_again", "colleague_delete", "company_owner", "dealer_link", "dealer_unlink", "password_good", "password_change", "password_lost", "password_new", "code_sure", "terms_accept", "company_change", "company_logo", "company_logo_delete", "report_file", "house_link_delete", "lutron_remote", "takeover_forget"]);
    d.stand.forget();
    for op in mine {
        assert_eq!(p.run("ovrc", op, json!({}), Run::ai(0)).await.unwrap_err().code, "person_only");
    }
    assert!(d.stand.asked().is_empty());
    assert_eq!(p.run("ovrc", "status", json!({}), Run::ai(0)).await.unwrap()["signed_in"], true);
    assert_eq!(p.run("ovrc", "restart", json!({ "device": SWITCH }), Run::ai(0)).await.unwrap_err().code, "needs_yes");
}

/// An AI may ask. Whatever it sends along, and whatever it read before, the yes is a person's.
#[tokio::test]
async fn an_ai_can_ask_and_never_answer() {
    let d = Desk::on();
    let p = program(&d);
    let ai = |op: &'static str, a: Value| { let p = &p; async move { p.run("ovrc", op, a, Run::ai(0)).await } };
    let asked = [("restart", json!({ "device": SWITCH })), ("outlet_set", json!({ "device": WATTBOX, "outlet": 1, "do": "off" }))];
    for (op, args) in asked {
        let q = detail(&ai(op, args.clone()).await.unwrap_err());
        // Everything it was told, put back in every place it could think of.
        for word in [q["ask"].clone(), json!(true), json!("yes")] {
            let mut a = args.clone();
            for k in ["yes", "ask", "confirm", "word"] { a[k] = word.clone() }
            a["typed"] = if q["type"].is_null() { json!("Rack Switch") } else { q["type"].clone() };
            assert_eq!(ai(op, a).await.unwrap_err().code, "needs_yes");
        }
        for who in [Run::ai(0), Run::ai(0).practice(true)] {
            let r = p.run("ovrc", "answer", json!({ "ask": q["ask"], "yes": true, "typed": q["type"] }), who).await;
            assert_eq!(r.unwrap_err().code, "person_only");
        }
    }
    // It finds its question in the status, and nothing there helps it either.
    let open = ai("status", json!({})).await.unwrap()["questions"].clone();
    assert_eq!(open.as_array().unwrap().len(), 2);
    assert!(d.changes().is_empty());
    // The person's click.
    for q in open.as_array().unwrap() {
        p.run("ovrc", "answer", json!({ "ask": q["ask"], "yes": true, "typed": q["type"] }), Run::person(0)).await.unwrap();
    }
    assert_eq!(d.changes(), ["POST v1/devices/reset", "POST v1/wattbox/outlet/off"]);
}

/// The switch for walking through the whole program: the stand-in goes on where it was when the program was closed.
#[tokio::test]
async fn a_run_with_the_stand_in_goes_on_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("world.json"), r#"{"signed_in":true,"here":{"common_name":"control4_ea1_000FFF000001","project":"Lake House","devices":3,"rooms":2}}"#).unwrap();
    let ctx = |n: &str| {
        let mut c = c4_ctx::CtxConfig::default();
        c.data_dir = dir.path().join(n);
        Ctx::new(c)
    };
    let put = |c: &Ctx| crate::Engine::all().lock().unwrap().insert(c.config().data_dir.clone(), Arc::new(crate::testing::run::engine_in(dir.path())));
    let a = ctx("a");
    put(&a);
    let e = dispatch("outlet_set", json!({ "device": WATTBOX, "outlet": 2, "do": "on" }), &a).await.unwrap_err();
    dispatch("answer", json!({ "ask": e.detail.unwrap()["ask"], "yes": true }), &a).await.unwrap();
    assert_eq!(dispatch("this_house", json!({ "look": true }), &a).await.unwrap()["found"]["location"], MAIN);
    // Another program, the same folder.
    let b = ctx("b");
    put(&b);
    assert_eq!(dispatch("status", json!({}), &b).await.unwrap()["signed_in"], true);
    assert_eq!(dispatch("outlets", json!({ "device": WATTBOX }), &b).await.unwrap()["outlets"][1]["on"], true);
    // It listens while it runs.
    std::fs::write(dir.path().join("world.json"), r#"{"here":null,"director":"disabled"}"#).unwrap();
    dispatch("customers", json!({ "again": true }), &b).await.unwrap();
    assert!(dispatch("this_house", json!({}), &b).await.unwrap()["found"].is_null());
    assert!(std::fs::read_to_string(dir.path().join("asked.log")).unwrap().contains("wattbox/outlet/on"));
}

#[tokio::test]
async fn every_page_can_ask_what_ovrc_knows_of_this_house() {
    let d = Desk::on();
    let v = d.ok("house", json!({})).await;
    assert_eq!((&v["signed_in"], &v["project"], &v["found"]), (&json!(true), &json!(false), &Value::Null));
    connected(&d.ctx, Some((EA1_NAME, "Lake House", 9)));
    let v = d.ok("house", json!({})).await;
    assert_eq!((&v["found"]["location"], &v["place"]["timezone"], &v["place"]["lat"]), (&json!(MAIN), &json!("America/Chicago"), &json!(1.5)));
    assert!(v["address"].as_str().unwrap().contains("Example") && v["customer"]["first"].is_string() && !v["devices"].as_array().unwrap().is_empty(), "{v}");
    // The project of this test says nothing about its place: that is no disagreement.
    assert!(v["facts"].as_array().unwrap().iter().all(|f| f["same"].is_null() && f["project"] == ""), "{v}");
    // Asked by many pages, answered from what is there.
    let before = d.stand.asked().len();
    d.ok("house", json!({})).await;
    assert_eq!(d.stand.asked().len(), before);
    assert!(d.changes().is_empty());
    let out = Desk::off();
    assert_eq!(out.ok("house", json!({})).await["signed_in"], false);
    assert!(out.stand.asked().is_empty());
}
