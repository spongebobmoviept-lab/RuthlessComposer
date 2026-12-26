//! Live checks against a real Director. Ignored by default; they need a controller.
//!
//!   C4_HOST=<lab controller> C4_CERT=<client-cert.pem> C4_KEY=<client-key.pem> \
//!     cargo test --test live_lab -- --ignored --test-threads=1
//!
//! Everything here is read-only except `variable_write_round_trip`, which only runs when
//! `C4_LAB_WRITES=1` is also set. It adds one clearly named test variable, changes it,
//! and removes it again, checking each step by reading back. Point it only at a lab.

use c4_core::{decode, variable_type, Director, Identity, DIRECTOR_PORT};
use std::time::Duration;

async fn connect() -> Director {
    let host = std::env::var("C4_HOST").expect("set C4_HOST");
    let port = std::env::var("C4_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(DIRECTOR_PORT);
    let identity = Identity::from_env().expect("set C4_CERT and C4_KEY");
    Director::connect(&host, port, &identity).await.expect("connect")
}

#[tokio::test]
#[ignore = "needs a live Director"]
async fn reads_round_trip() {
    let d = connect().await;
    assert!(d.is_connected());
    assert!(d.tls_info().starts_with("TLS"));

    let ping = d.ping().await.unwrap();
    assert!(ping.ok());
    assert_eq!(ping.text(), "Ping");

    let info = decode::director_info(&d.director_info().await.unwrap().check().unwrap().root);
    assert!(!info.uuid.is_empty());
    assert!(!decode::versions(&d.version_info().await.unwrap().root).is_empty());
    assert!(d.common_name().await.unwrap().root.find_text("common_name").is_some());

    // The Composer filter gives a smaller reply with the same project items.
    let filtered = d.get_items_composer().await.unwrap().check().unwrap();
    let full = d.get_items(None).await.unwrap().check().unwrap();
    assert!(filtered.raw.len() < full.raw.len());
    let tree = decode::item_tree(&filtered.root);
    assert_eq!(tree.len(), 1, "one project root");
    assert_eq!(tree[0].item_type, c4_core::item_type::PROJECT);
    let n = decode::count_items(&filtered.root);
    assert!(n > 10, "{n} items");
    assert_eq!(decode::count_items(&full.root), n);

    // One item by id matches the tree; several by list match too.
    let root_id = tree[0].id;
    let one = d.get_item(root_id).await.unwrap().check().unwrap();
    assert_eq!(one.root.find_text("item/name"), Some(tree[0].name.as_str()));
    let first_child = tree[0].children[0].id;
    let multi = d
        .get_multiple_items(&[root_id, first_child], Some(Director::ITEMS_FILTER_COMPOSER))
        .await
        .unwrap();
    assert!(multi.ok());
    let ids = d.get_item_ids(Some(root_id)).await.unwrap().check().unwrap();
    assert!(ids.root.iter("id").count() >= n);

    // Variables: user-only is a subset of everything.
    let all = decode::variables(&d.get_variables(false).await.unwrap().check().unwrap().root);
    let user = decode::variables(&d.get_variables(true).await.unwrap().check().unwrap().root);
    assert!(all.len() > user.len());
    let v = &all[0];
    let single = d
        .get_variable(v.device_id, v.variable_id)
        .await
        .unwrap()
        .check()
        .unwrap();
    assert_eq!(decode::variables(&single.root)[0].name, v.name);

    // Programming: the per-event read agrees with the whole-project read.
    let code = d.get_code_items().await.unwrap().check().unwrap();
    let events = decode::code_events(&code.root);
    assert!(!events.is_empty());
    if let Some(busy) = events.iter().max_by_key(|e| e.count_steps()) {
        let one = d
            .get_event_code_items(busy.device_id, busy.event_id)
            .await
            .unwrap()
            .check()
            .unwrap();
        assert_eq!(decode::code_steps(&one.root), busy.steps);
    }

    // Bindings: one device's bindings are a subset of the project map.
    let all_b = decode::bindings(&d.get_bindings().await.unwrap().check().unwrap().root);
    assert!(!all_b.is_empty());
    let dev = all_b[0].device_id;
    let dev_b = decode::bindings(&d.get_bindings_by_device(dev).await.unwrap().check().unwrap().root);
    assert_eq!(dev_b.len(), all_b.iter().filter(|b| b.device_id == dev).count());

    // Agent channel: the Scheduler answers its entry list.
    let sched = d.get_schedules().await.unwrap().check().unwrap();
    assert!(sched.root.find("entries").is_some());

    // Scalars and settings.
    assert!(matches!(d.is_project_locked().await.unwrap().text(), "0" | "1"));
    assert!(d.get_project_version().await.unwrap().ret_id().is_some());
    assert!(!d.get_timezone().await.unwrap().text().is_empty());
    assert!(d.get_locale().await.unwrap().root.find("locale_info/locale").is_some());
    assert!(d.get_network_connections().await.unwrap().ok());
    assert!(d.get_timers().await.unwrap().ok());

    // An unknown method is a fault that still says result="1".
    let bogus = d.call("NoSuchMethodLiveTest", &[]).await.unwrap();
    assert_eq!(bogus.result.as_deref(), Some("1"));
    assert!(!bogus.ok());

    // A request marked async="True" gets no reply and does not disturb the next call.
    d.send_no_reply("GetCommonName", &[]).unwrap();
    assert_eq!(d.get_locale().await.unwrap().name, "GetLocale");

    let s = d.stats();
    assert_eq!(s.orphan_replies, 0);
    assert_eq!(s.bad_documents, 0);
    d.close().await;
}

#[tokio::test]
#[ignore = "needs a live Director"]
async fn concurrent_callers_get_their_own_replies() {
    let d = connect().await;
    let mut handles = Vec::new();
    for i in 0..24 {
        let d = d.clone();
        handles.push(tokio::spawn(async move {
            let (want, r) = match i % 6 {
                0 => ("GetDirectorInfo", d.director_info().await),
                1 => ("GetCommonName", d.common_name().await),
                2 => ("GetVariables", d.get_variables(true).await),
                3 => ("GetLocale", d.get_locale().await),
                4 => ("IsProjectLocked", d.is_project_locked().await),
                _ => ("GetItems", d.get_items_composer().await),
            };
            let r = r.unwrap();
            assert_eq!(r.name, want);
            assert!(r.ok());
        }));
    }
    for h in handles {
        h.await.unwrap();
    }
    assert_eq!(d.stats().orphan_replies, 0);
    d.close().await;
}

#[tokio::test]
#[ignore = "needs a live Director"]
async fn events_flow_only_while_enabled() {
    let d = connect().await;
    let mut rx = d.events();

    // Nothing arrives before EnableEvents.
    assert!(
        tokio::time::timeout(Duration::from_secs(7), rx.recv()).await.is_err(),
        "event before enable"
    );

    assert!(d.enable_events().await.unwrap().ok());
    let first = tokio::time::timeout(Duration::from_secs(20), rx.recv())
        .await
        .expect("an event within 20 s")
        .unwrap();
    assert!(first.name.starts_with("On"), "{}", first.name);
    assert_eq!(first.root.attr("async"), Some("1"));

    // Calls keep working while events stream in.
    assert!(d.director_info().await.unwrap().ok());

    assert!(d.disable_events().await.unwrap().ok());
    tokio::time::sleep(Duration::from_millis(500)).await;
    while rx.try_recv().is_ok() {}
    assert!(
        tokio::time::timeout(Duration::from_secs(8), rx.recv()).await.is_err(),
        "event after disable"
    );
    d.close().await;
}

#[tokio::test]
#[ignore = "needs a live Director and C4_LAB_WRITES=1"]
async fn variable_write_round_trip() {
    if std::env::var("C4_LAB_WRITES").ok().as_deref() != Some("1") {
        eprintln!("skipped: set C4_LAB_WRITES=1 to run the reversible write test");
        return;
    }
    let d = connect().await;
    let name = format!("c4core_selftest_{}", &c4_core::new_tag()[..8]);
    let renamed = format!("{name}_r");
    let find = |vars: &[decode::Variable], id: i64| vars.iter().find(|v| v.variable_id == id).cloned();
    let user_vars = |d: Director| async move { decode::variables(&d.get_variables(true).await.unwrap().root) };

    let before = user_vars(d.clone()).await;
    assert!(!before.iter().any(|v| v.name == name || v.name == renamed));

    let (r, id) = d
        .add_variable(&name, "5", variable_type::NUMBER, false, "c4-core self test")
        .await
        .unwrap();
    assert!(r.ok(), "{:?}", r.fault());
    let id = id.expect("AddVariable returns the new id");

    // Everything after the add is collected so the variable is removed whatever happens.
    let mut problems: Vec<String> = Vec::new();
    match find(&user_vars(d.clone()).await, id) {
        Some(v) => {
            if v.name != name
                || v.value != "5"
                || v.var_type != variable_type::NUMBER
                || v.description != "c4-core self test"
            {
                problems.push(format!("after add: {v:?}"));
            }
        }
        None => problems.push("added variable not found on read-back".to_string()),
    }

    let r = d.modify_variable(id, Some("42"), None).await.unwrap();
    if !r.ok() || find(&user_vars(d.clone()).await, id).map(|v| v.value) != Some("42".to_string()) {
        problems.push("value did not change to 42".to_string());
    }
    let r = d.modify_variable(id, None, Some("changed")).await.unwrap();
    if !r.ok() || find(&user_vars(d.clone()).await, id).map(|v| v.description) != Some("changed".to_string()) {
        problems.push("description did not change".to_string());
    }
    let r = d.rename_variable(id, &renamed).await.unwrap();
    if !r.ok() || find(&user_vars(d.clone()).await, id).map(|v| v.name) != Some(renamed.clone()) {
        problems.push("rename did not take".to_string());
    }

    let r = d.remove_variable(id).await.unwrap();
    let after = user_vars(d.clone()).await;
    let gone = find(&after, id).is_none() && !after.iter().any(|v| v.name == name || v.name == renamed);
    d.close().await;

    assert!(r.ok(), "RemoveVariable faulted: {:?}", r.fault());
    assert!(gone, "TEST VARIABLE {id} IS STILL ON THE CONTROLLER");
    // The count is not compared: other sessions may add or remove their own variables on a
    // shared lab at the same time. What matters is that ours is gone, by id and by name.
    let _ = before;
    assert!(problems.is_empty(), "{problems:?}");
}

/// Every read helper is called once; none may come back as a fault. This is what backs the
/// "live" label on the read surface for the Rust client itself (the Python client was
/// checked separately).
#[tokio::test]
#[ignore = "needs a live Director"]
async fn read_surface_sweep() {
    let d = connect().await;
    let mut bad: Vec<String> = Vec::new();
    let mut sizes: Vec<(&str, usize)> = Vec::new();
    macro_rules! read {
        ($label:expr, $call:expr) => {{
            match $call.await {
                Ok(r) => {
                    if !r.ok() {
                        bad.push(format!("{}: {}", $label, r.fault().unwrap_or("result is not 1")));
                    }
                    sizes.push(($label, r.raw.len()));
                    Some(r)
                }
                Err(e) => {
                    bad.push(format!("{}: {e}", $label));
                    None
                }
            }
        }};
    }

    let items = d.get_items_composer().await.unwrap();
    let tree = decode::item_tree(&items.root);
    let nodes = tree[0].walk();
    let room = nodes
        .iter()
        .find(|n| n.item_type == c4_core::item_type::ROOM)
        .expect("a room");
    let device = nodes
        .iter()
        .find(|n| n.item_type == c4_core::item_type::PROXY)
        .expect("a proxy device");
    let driver = nodes
        .iter()
        .find(|n| n.item_type == c4_core::item_type::DRIVER)
        .expect("a driver item");
    let agent = nodes
        .iter()
        .find(|n| n.item_type == c4_core::item_type::AGENT)
        .expect("an agent");

    read!("get_item_by_name", d.get_item_by_name(&room.name));
    read!("get_items_changed_tick_count", d.get_items_changed_tick_count());
    read!("get_project_items", d.get_project_items());
    read!("get_room_items", d.get_room_items(room.id));
    read!("get_project_c4i", d.get_project_c4i(Some("roomdevice.c4i")));
    read!("get_device_state", d.get_device_state(agent.id));
    read!("get_data_from_vault", d.get_data_from_vault("solr.drivers_url"));
    read!("get_director_memory_usage", d.get_director_memory_usage());
    read!("get_device_memory_usage", d.get_device_memory_usage(Some(driver.id)));
    read!("get_variables_by_device", d.get_variables_by_device(1));
    read!("get_variables_by_type", d.get_variables_by_type(variable_type::BOOLEAN));
    read!(
        "get_bindings_by_class consumer",
        d.get_bindings_by_class("BUTTON_LINK", None)
    );
    read!(
        "get_bindings_by_class provider",
        d.get_bindings_by_class("BUTTON_LINK", Some(true))
    );
    read!("get_bindings_by_type consumer", d.get_bindings_by_type(1, Some(false)));
    read!("get_bindings_by_type provider", d.get_bindings_by_type(1, Some(true)));
    read!(
        "get_bindings_by_device_and_type",
        d.get_bindings_by_device_and_type(device.id, 1, Some(true))
    );
    read!("get_network_bindings", d.get_network_bindings(None));
    read!("get_network_bindings type", d.get_network_bindings(Some(2)));
    read!(
        "get_network_bindings_by_device",
        d.get_network_bindings_by_device(driver.id)
    );
    read!(
        "get_network_connections_by_device",
        d.get_network_connections_by_device(driver.id)
    );
    read!("get_network_servers", d.get_network_servers());
    read!("get_discovered_devices", d.get_discovered_devices());
    read!("get_sddp_devices", d.get_sddp_devices(None));
    read!("get_sddp_devices hidden", d.get_sddp_devices(Some(true)));
    read!("get_ssdp_devices", d.get_ssdp_devices());
    read!("get_dddp_devices", d.get_dddp_devices());
    read!("get_physical_devices", d.get_physical_devices());
    read!("get_devices_by_c4i", d.get_devices_by_c4i("roomdevice.c4i"));
    read!("get_country", d.get_country());
    read!("get_timezones", d.get_timezones());
    read!("get_latitude", d.get_latitude());
    read!("get_longitude", d.get_longitude());
    read!("get_zipcode", d.get_zipcode());
    read!("get_date", d.get_date());
    read!("get_time", d.get_time());
    read!("get_ssl_only", d.get_ssl_only());
    read!("get_local_address", d.get_local_address());
    read!("get_controller_disabled", d.get_controller_disabled());
    read!("get_primary_controller_limited", d.get_primary_controller_limited());
    read!("get_proxy_ids", d.get_proxy_ids(&[driver.id]));
    read!(
        "get_devices_by_interface",
        d.get_devices_by_interface(Director::SYSMAN_INTERFACE_GUID)
    );
    read!("get_uuid_to_deviceid_map", d.get_uuid_to_deviceid_map());
    read!("register_event_listener", d.register_event_listener("OnItemAdded"));
    read!("unregister_event_listener", d.unregister_event_listener("OnItemAdded"));

    // Scheduler through both channels gives the same entries.
    let by_id = read!("get_schedules", d.get_schedules());
    let by_c4i = read!(
        "send_to_device_using_c4i",
        d.send_to_device_using_c4i("control4_agent_scheduler.c4i", "GET_ALL_ENTRIES", "")
    );
    if let (Some(a), Some(b)) = (&by_id, &by_c4i) {
        let ids = |r: &c4_core::Response| r.root.iter("eventid").map(|e| e.text.clone()).collect::<Vec<_>>();
        if ids(a) != ids(b) || ids(a).is_empty() {
            bad.push("scheduler entries differ between SendToDevice and SendToDeviceUsingC4i".to_string());
        }
        if let Some(first) = ids(a).first().and_then(|t| t.trim().parse::<i64>().ok()) {
            let one = read!("get_schedule", d.get_schedule(first));
            if one.map(|r| r.root.iter("eventid").count()) != Some(1) {
                bad.push("get_schedule did not return exactly one entry".to_string());
            }
        }
    }

    // Advanced Lighting scenes through the agent channel, when the project has that agent.
    if let Some(al) = d.find_agent_id("Advanced Lighting").await.unwrap() {
        if let Some(list) = read!("get_scene_list", d.get_scene_list(al)) {
            if let Some(scene_id) = list
                .root
                .iter("scene_id")
                .next()
                .and_then(|e| e.text.trim().parse::<i64>().ok())
            {
                let scene = read!("get_scene", d.get_scene(al, scene_id));
                if scene.map(|r| r.body_raw().contains("<scene_id>")) != Some(true) {
                    bad.push("get_scene did not return a scene".to_string());
                }
            }
        }
    }

    d.close().await;
    assert!(
        bad.is_empty(),
        "{} read helper(s) failed:\n{}",
        bad.len(),
        bad.join("\n")
    );
    assert!(sizes.len() >= 45, "only {} reads ran", sizes.len());
}
