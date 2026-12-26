//! Byte-for-byte comparison of the Rust client with the reference Python client.
//!
//! `tests/fixtures/python_requests.json` holds the exact bytes `engine/c4director.py` sends
//! for a fixed list of calls (written by `tests/gen_python_fixtures.py`). Here the same calls
//! are made through the Rust client against an in-memory mock and the bytes are compared.
//! No network, no Python needed to run.

mod common;

use c4_core::{
    build_request, building_item_data, cmd_param, cmd_payload, device_command, esc, floor_item_data, ids_xml,
    item_type, room_item_data, scene_activate, simple_command, site_item_data, var_assign, var_condition,
    variable_type, CodeItemSpec, CodeItemType, Director, Error, Param, RequestOptions, ScheduleEntry, SCHED_SUNSET,
    SCHED_WEEKLY,
};
use serde_json::Value;

const AWKWARD: &str = "A & B <\"x\">";
const TAG: &str = "0123456789abcdef0123456789abcdef";

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/python_requests.json")).expect("fixture is valid JSON")
}

fn full_entry() -> String {
    ScheduleEntry {
        description: "Test & entry".to_string(),
        enabled: false,
        offset: SCHED_SUNSET,
        offset_minutes: -30,
        frequency: SCHED_WEEKLY,
        daymask: 42,
        rate: 2,
        event_id: 9,
        start_date: (3, 4, 2031),
        randomize: 5,
    }
    .to_xml()
}

/// Make the Rust call that corresponds to one Python fixture case. `false` = no such case.
async fn run_case(name: &str, d: &Director) -> bool {
    let level = cmd_param("LEVEL", 50, "INTEGER");
    let entry = full_entry();
    let r: Result<(), Error> = async {
        match name {
            "raw_call_no_params" => drop(d.call("GetDirectorInfo", &[]).await?),
            "raw_call_params" => drop(
                d.call(
                    "Anything",
                    &[
                        Param::number("n", 5),
                        Param::string("s", AWKWARD),
                        Param::xml("x", "<a b=\"1\"/>"),
                        Param::raw("r", "<raw/>"),
                    ],
                )
                .await?,
            ),
            "raw_call_envelope" => {
                let opts = RequestOptions {
                    session: "7".into(),
                    operation: "R".into(),
                    category: "navigator".into(),
                    timeout: None,
                };
                drop(d.call_with("Anything", &[], &opts).await?)
            }
            "enable_events" => drop(d.enable_events().await?),
            "disable_events" => drop(d.disable_events().await?),
            "register_event_listener" => drop(d.register_event_listener("OnItemAdded").await?),
            "unregister_event_listener" => drop(d.unregister_event_listener("OnItemAdded").await?),
            "ping" => drop(d.ping().await?),
            "director_info" => drop(d.director_info().await?),
            "version_info" => drop(d.version_info().await?),
            "common_name" => drop(d.common_name().await?),
            "get_items" => drop(d.get_items(None).await?),
            "get_items_filter" => drop(d.get_items_composer().await?),
            "get_item" => drop(d.get_item(31).await?),
            "get_item_by_name" => drop(d.get_item_by_name(AWKWARD).await?),
            "get_multiple_items" => drop(d.get_multiple_items(&[1, 19, 31], None).await?),
            "get_multiple_items_filter" => drop(d.get_multiple_items(&[1, 19], Some(512)).await?),
            "get_item_ids" => drop(d.get_item_ids(None).await?),
            "get_item_ids_parent" => drop(d.get_item_ids(Some(19)).await?),
            "get_items_changed_tick_count" => drop(d.get_items_changed_tick_count().await?),
            "get_project_items" => drop(d.get_project_items().await?),
            "get_room_items" => drop(d.get_room_items(19).await?),
            "get_project_c4i" => drop(d.get_project_c4i(None).await?),
            "get_project_c4i_name" => drop(d.get_project_c4i(Some("light_v2.c4i")).await?),
            "get_device_state" => drop(d.get_device_state(3).await?),
            "get_config_value" => drop(d.get_config_value("some.name").await?),
            "get_data_from_vault" => drop(d.get_data_from_vault("solr.drivers_url").await?),
            "get_director_memory_usage" => drop(d.get_director_memory_usage().await?),
            "get_device_memory_usage" => drop(d.get_device_memory_usage(None).await?),
            "get_device_memory_usage_device" => drop(d.get_device_memory_usage(Some(40)).await?),
            "get_project_version" => drop(d.get_project_version().await?),
            "is_project_locked" => drop(d.is_project_locked().await?),
            "get_variables" => drop(d.get_variables(false).await?),
            "get_variables_useronly" => drop(d.get_variables(true).await?),
            "get_variable" => drop(d.get_variable(1, 1001).await?),
            "get_variables_by_device" => drop(d.get_variables_by_device(1).await?),
            "get_variables_by_type" => drop(d.get_variables_by_type(variable_type::BOOLEAN).await?),
            "get_code_items" => drop(d.get_code_items().await?),
            "get_event_code_items" => drop(d.get_event_code_items(3, 16).await?),
            "get_bindings_by_device" => drop(d.get_bindings_by_device(32).await?),
            "get_bindings" => drop(d.get_bindings().await?),
            "get_bindings_by_class" => drop(d.get_bindings_by_class("HDMI", None).await?),
            "get_bindings_by_class_provider" => drop(d.get_bindings_by_class("HDMI", Some(true)).await?),
            "get_bindings_by_type" => drop(d.get_bindings_by_type(1, None).await?),
            "get_bindings_by_type_consumer" => drop(d.get_bindings_by_type(1, Some(false)).await?),
            "get_bindings_by_device_and_type" => drop(d.get_bindings_by_device_and_type(32, 1, None).await?),
            "get_bindings_by_device_and_type_provider" => {
                drop(d.get_bindings_by_device_and_type(32, 1, Some(true)).await?)
            }
            "get_network_bindings" => drop(d.get_network_bindings(None).await?),
            "get_network_bindings_type" => drop(d.get_network_bindings(Some(3)).await?),
            "get_network_binding" => drop(d.get_network_binding(35, 6001).await?),
            "find_network_binding_uuid" => drop(d.find_network_binding(Some("example-uuid-0001"), None).await?),
            "find_network_binding_address" => drop(d.find_network_binding(None, Some("192.0.2.20")).await?),
            "find_network_binding_both" => drop(
                d.find_network_binding(Some("example-uuid-0001"), Some("192.0.2.20"))
                    .await?,
            ),
            "get_network_bindings_by_device" => drop(d.get_network_bindings_by_device(35).await?),
            "get_network_connections" => drop(d.get_network_connections().await?),
            "get_network_connections_by_device" => drop(d.get_network_connections_by_device(35).await?),
            "get_network_servers" => drop(d.get_network_servers().await?),
            "get_discovered_devices" => drop(d.get_discovered_devices().await?),
            "get_sddp_devices" => drop(d.get_sddp_devices(None).await?),
            "get_sddp_devices_hidden" => drop(d.get_sddp_devices(Some(true)).await?),
            "get_sddp_devices_not_hidden" => drop(d.get_sddp_devices(Some(false)).await?),
            "hide_sddp_device" => drop(d.hide_sddp_device("example-uuid-0001", true).await?),
            "unhide_sddp_device" => drop(d.hide_sddp_device("example-uuid-0001", false).await?),
            "get_ssdp_devices" => drop(d.get_ssdp_devices().await?),
            "get_dddp_devices" => drop(d.get_dddp_devices().await?),
            "get_physical_devices" => drop(d.get_physical_devices().await?),
            "get_devices_by_c4i" => drop(d.get_devices_by_c4i("light_v2.c4i").await?),
            "get_locale" => drop(d.get_locale().await?),
            "get_country" => drop(d.get_country().await?),
            "get_timezone" => drop(d.get_timezone().await?),
            "get_timezones" => drop(d.get_timezones().await?),
            "get_latitude" => drop(d.get_latitude().await?),
            "get_longitude" => drop(d.get_longitude().await?),
            "get_zipcode" => drop(d.get_zipcode().await?),
            "get_date" => drop(d.get_date().await?),
            "get_time" => drop(d.get_time().await?),
            "get_ssl_only" => drop(d.get_ssl_only().await?),
            "get_local_address" => drop(d.get_local_address().await?),
            "get_controller_disabled" => drop(d.get_controller_disabled().await?),
            "get_primary_controller_limited" => drop(d.get_primary_controller_limited().await?),
            "get_proxy_ids" => drop(d.get_proxy_ids(&[]).await?),
            "get_proxy_ids_list" => drop(d.get_proxy_ids(&[40, 41]).await?),
            "get_devices_by_interface" => drop(d.get_devices_by_interface(Director::SYSMAN_INTERFACE_GUID).await?),
            "get_uuid_to_deviceid_map" => drop(d.get_uuid_to_deviceid_map().await?),
            "get_timers" => drop(d.get_timers().await?),
            "send_to_sysman" => drop(
                d.send_to_sysman("<commands><command id=\"1\">status</command></commands>")
                    .await?,
            ),
            "all_bindings" => drop(d.all_bindings().await?),
            "send_to_device" => drop(d.send_to_device(527, "GET_ENDPOINT_LIST", "").await?),
            "send_to_device_params" => drop(d.send_to_device(40, "SET_LEVEL", &level).await?),
            "send_to_device_async" => drop(d.send_to_device_async(32, "GET_PROPERTIES", "").await?),
            "send_to_device_using_c4i" => drop(
                d.send_to_device_using_c4i("control4_agent_scheduler.c4i", "GET_ALL_ENTRIES", "")
                    .await?,
            ),
            "send_to_device_using_c4i_params" => drop(d.send_to_device_using_c4i("light_v2.c4i", "A&B", &level).await?),
            "agent_request" => drop(
                d.agent_request(3, "GET_SCENE", &[("SCENE_ID", "7"), ("NOTE", AWKWARD)])
                    .await?,
            ),
            "get_schedules" => drop(d.get_schedules().await?),
            "get_schedule" => drop(d.get_schedule(12).await?),
            "add_schedule" => drop(d.add_schedule(&entry).await?),
            "modify_schedule" => drop(d.modify_schedule(&entry).await?),
            "delete_schedule" => drop(d.delete_schedule(12).await?),
            "find_agent_id" => drop(d.find_agent_id("Advanced Lighting").await?),
            "get_scene_list" => drop(d.get_scene_list(3).await?),
            "get_scene" => drop(d.get_scene(3, 7).await?),
            "edit_scene" => drop(
                d.edit_scene(
                    3,
                    "<AdvScene><name>Test & scene</name><scene_id>7</scene_id></AdvScene>",
                )
                .await?,
            ),
            "add_variable_defaults" => drop(d.add_variable("TestVar", "0", variable_type::NUMBER, false, "").await?),
            "add_variable_full" => drop(
                d.add_variable(AWKWARD, "hello", variable_type::STRING, true, "a <note>")
                    .await?,
            ),
            "remove_variable" => drop(d.remove_variable(1005).await?),
            "rename_variable" => drop(d.rename_variable(1005, AWKWARD).await?),
            "modify_variable_value" => drop(d.modify_variable(1005, Some("42"), None).await?),
            "modify_variable_description" => drop(d.modify_variable(1005, None, Some("a <note>")).await?),
            "modify_variable_both" => drop(d.modify_variable(1005, Some("on"), Some("both")).await?),
            "add_code_item_defaults" => drop(
                d.add_code_item(&CodeItemSpec::new(3, 16, cmd_payload("ON", "", "", "-1")))
                    .await?,
            ),
            "add_code_item_full" => {
                let mut spec = CodeItemSpec::new(3, 16, var_assign(450, 1, "=", "int"));
                spec.display = AWKWARD.to_string();
                spec.kind = CodeItemType::If;
                spec.id_parent = 27;
                spec.id_before = 28;
                spec.id_creator = 5;
                spec.id_cmdcond_device = 450;
                drop(d.add_code_item(&spec).await?)
            }
            "program_command_defaults" => drop(d.program_command(3, 16, 40, "ON", "", "", 0, "", "-1").await?),
            "program_command_full" => drop(
                d.program_command(3, 16, 40, "SET_LEVEL", &level, "Set lamp to 50%", 27, "agent", "9")
                    .await?,
            ),
            "program_scene_defaults" => drop(d.program_scene(3, 16, 9, 7, "", 0).await?),
            "program_scene_full" => drop(d.program_scene(3, 16, 9, 7, "Evening scene", 27).await?),
            "program_if_defaults" => drop(d.program_if(3, 16, 1001, 1, 1, "==", "int", "", 0).await?),
            "program_if_full" => drop(
                d.program_if(3, 16, 1001, "abc", 1, "!=", "string", "If name is not abc", 27)
                    .await?,
            ),
            "program_setvar_defaults" => drop(d.program_setvar(3, 16, 1001, 1, 1, "=", "int", "", 0).await?),
            "program_setvar_full" => drop(
                d.program_setvar(3, 16, 1001, 2.5, 1, "+=", "float", "Add 2.5", 27)
                    .await?,
            ),
            "update_code_item_defaults" => drop(
                d.update_code_item(3, 16, 42, &cmd_payload("OFF", "", "", "-1"), "", 0)
                    .await?,
            ),
            "update_code_item_full" => drop(
                d.update_code_item(3, 16, 42, &cmd_payload("OFF", "", "", "-1"), "Lamp off", 40)
                    .await?,
            ),
            "move_code_item_defaults" => drop(d.move_code_item(3, 16, 42, 0, 0).await?),
            "move_code_item_full" => drop(d.move_code_item(3, 16, 42, 27, 28).await?),
            "update_code_item_creator" => drop(d.update_code_item_creator(3, 16, 42, 100100).await?),
            "enable_code_item_on" => drop(d.enable_code_item(3, 16, 42, true).await?),
            "enable_code_item_off" => drop(d.enable_code_item(3, 16, 42, false).await?),
            "remove_code_item" => drop(d.remove_code_item(3, 16, 42).await?),
            "add_binding" => drop(d.add_binding(208, 300, 224, 204, "BUTTON_LINK").await?),
            "remove_binding" => drop(d.remove_binding(224, 204, "BUTTON_LINK").await?),
            "add_network_binding_defaults" => drop(d.add_network_binding(35, 6001, 2, "192.0.2.20", "").await?),
            "add_network_binding_full" => drop(
                d.add_network_binding(35, 6001, 1, "example-uuid-0001", "c4:example")
                    .await?,
            ),
            "remove_network_binding" => drop(d.remove_network_binding(35, 6001).await?),
            "add_item" => drop(
                d.add_item(19, AWKWARD, item_type::ROOM, "<item><itemdata/></item>", 4)
                    .await?,
            ),
            "add_room" => drop(d.add_room(4, "Test Room", Some(TAG)).await?),
            "add_site" => drop(d.add_site("Test Site", 1, Some(TAG)).await?),
            "add_site_parent" => drop(d.add_site("Test Site", 5, Some(TAG)).await?),
            "add_building" => drop(d.add_building(2, "Test Building", Some(TAG)).await?),
            "add_floor" => drop(d.add_floor(3, "Test Floor", Some(TAG)).await?),
            "add_device_bare" => drop(d.add_device(19, "Test Light", "light_v2").await?),
            "add_device_c4i" => drop(d.add_device(19, "Test Light", "light_v2.c4i").await?),
            "add_device_c4z" => drop(d.add_device(19, "Test Light", "light_v2.c4z").await?),
            "add_device_c4z_upper" => drop(d.add_device(19, "Test Light", "Light V2.C4Z").await?),
            "add_device_c4i_upper" => drop(d.add_device(19, "Test Light", "LIGHT.C4I").await?),
            "edit_item_name" => drop(d.edit_item_name(31, AWKWARD).await?),
            "edit_item_data" => drop(d.edit_item_data(31, "<itemdata><tag>t</tag></itemdata>").await?),
            "edit_device_data" => drop(d.edit_device_data(31, "<itemdata><tag>t</tag></itemdata>").await?),
            "remove_item" => drop(d.remove_item(31).await?),
            "move_item_default" => drop(d.move_item(31, 19, -1).await?),
            "move_item_before" => drop(d.move_item(31, 19, 33).await?),
            "save_project" => drop(d.save_project().await?),
            "export_project" => drop(d.export_project(None).await?),
            "restore_project" => drop(
                d.restore_project("<currentstate><systemitems/></currentstate>", true)
                    .await?,
            ),
            "execute_command" => drop(d.execute_command(3, 16).await?),
            "execute_event" => drop(d.execute_event(3, 16).await?),
            "set_latitude" => drop(d.set_latitude(12.5).await?),
            "set_longitude" => drop(d.set_longitude("-45.25").await?),
            "set_country" => drop(d.set_country("XX", "Example & Land").await?),
            "set_zipcode" => drop(d.set_zipcode("00000").await?),
            "set_locale" => drop(d.set_locale("C", "C", "8859-15").await?),
            "set_timezone" => drop(d.set_timezone("Etc/UTC").await?),
            "set_ssl_only_on" => drop(d.set_ssl_only(true).await?),
            "set_ssl_only_off" => drop(d.set_ssl_only(false).await?),
            _ => return Err(Error::Invalid("no such case".to_string())),
        }
        Ok(())
    }
    .await;
    match r {
        Ok(()) => true,
        Err(Error::Invalid(m)) if m == "no such case" => false,
        Err(e) => panic!("case {name} failed: {e}"),
    }
}

#[tokio::test]
async fn every_python_request_is_reproduced_byte_for_byte() {
    let fx = fixture();
    let cases = fx["requests"].as_object().expect("requests object");
    assert!(cases.len() >= 150, "fixture looks truncated: {} cases", cases.len());
    let mut compared = 0usize;
    let mut failures = Vec::new();
    for (name, expected) in cases {
        let expected: Vec<String> = expected
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        // Like the Python generator's canned reply: a number, plus an empty project so
        // export_project finds one.
        let m = common::mock_with(
            |req| match common::method_of(req).as_str() {
                "Upload" => common::Reply::Send(
                    "<c4soap name=\"Upload\" result=\"1\">7<currentstate><systemitems/></currentstate></c4soap>"
                        .to_string(),
                ),
                _ => common::echo(req),
            },
            c4_core::ConnectOptions::default(),
        );
        // The Python client sends the device alone, and then the controller does not wait. Ours is Composer's call.
        if name == "identify_device" {
            continue;
        }
        if !run_case(name, &m.director).await {
            failures.push(format!(
                "{name}: the Python client has this call, the Rust test has no case for it"
            ));
            continue;
        }
        let got = m.sent.lock().unwrap().clone();
        if got != expected {
            failures.push(format!("{name}:\n  python: {expected:?}\n  rust:   {got:?}"));
        }
        compared += expected.len();
    }
    assert!(
        failures.is_empty(),
        "{} mismatch(es):\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(compared >= 150);
}

#[test]
fn every_python_payload_builder_is_reproduced_byte_for_byte() {
    let fx = fixture();
    let p = &fx["payloads"];
    let want = |k: &str| {
        p[k].as_str()
            .unwrap_or_else(|| panic!("fixture has no payload {k}"))
            .to_string()
    };
    let checks: Vec<(&str, String)> = vec![
        ("esc", esc("a & b < c > d \"e\" 'f'")),
        (
            "device_command_defaults",
            device_command("GET_ENDPOINT_LIST", "", "", "-1"),
        ),
        ("device_command_full", device_command("A&B", "<x/>", "agent", "3")),
        ("cmd_payload", cmd_payload("STOP", "", "", "-1")),
        ("cmd_param_default", cmd_param("NAME", AWKWARD, "STRING")),
        ("cmd_param_integer", cmd_param("LEVEL", 50, "INTEGER")),
        ("var_assign_defaults", var_assign(450, 1, "=", "int")),
        ("var_assign_full", var_assign(450, "x<y", "+=", "string")),
        ("var_condition_defaults", var_condition(1001, 1, "==", "int")),
        ("var_condition_full", var_condition(1001, 3, ">=", "int")),
        ("scene_activate", scene_activate(7, 3)),
        ("schedule_entry_defaults", ScheduleEntry::new("Morning").to_xml()),
        ("schedule_entry_full", full_entry()),
        ("room_item_data", room_item_data(Some(TAG))),
        ("site_item_data", site_item_data(Some(TAG))),
        ("building_item_data", building_item_data(Some(TAG))),
        ("floor_item_data", floor_item_data(Some(TAG))),
        (
            "build_request_empty",
            String::from_utf8(build_request("GetDirectorInfo", &[])).unwrap(),
        ),
        ("ids_xml", ids_xml(&[1, 19, 31])),
        ("ids_xml_empty", ids_xml(&[])),
        ("items_filter_composer", Director::ITEMS_FILTER_COMPOSER.to_string()),
        ("sysman_interface_guid", Director::SYSMAN_INTERFACE_GUID.to_string()),
        ("scheduler_agent", Director::SCHEDULER_AGENT.to_string()),
    ];
    assert_eq!(
        checks.len(),
        p.as_object().unwrap().len(),
        "a payload in the fixture is not checked"
    );
    for (k, got) in checks {
        assert_eq!(got, want(k), "payload {k} differs from the Python client");
    }
    // simple_command is the same thing as device_command with the default owner
    assert_eq!(simple_command("GET_ENDPOINT_LIST", ""), want("device_command_defaults"));
}

#[tokio::test]
async fn add_agent_refuses_and_sends_nothing_like_python() {
    let m = common::mock();
    let r = m.director.add_agent(1, "Test Agent", 9).await;
    assert!(matches!(r, Err(Error::Unsupported(_))));
    assert!(m.sent.lock().unwrap().is_empty());
}

/// Requests Composer Pro itself sent, copied from a TLS capture of a local connection.
/// These are the shapes that have no Python equivalent or that back one up.
#[tokio::test]
async fn composer_captured_requests_are_reproduced() {
    const HEAD: &str = "session=\"0\" operation=\"RWX\" category=\"composer\"";
    let m = common::mock();
    let d = &m.director;
    d.get_variables(false).await.unwrap();
    d.get_items_composer().await.unwrap();
    d.get_data_from_vault("solr.drivers_url").await.unwrap();
    d.get_network_binding(386, 6002).await.unwrap();
    d.send_to_device(527, "GET_ENDPOINT_LIST", "").await.unwrap();
    d.send_to_device_no_reply(529, "GET_PROPERTIES", "").unwrap();
    d.is_project_locked().await.unwrap(); // flushes the no-reply request through the mock
    let got = m.sent.lock().unwrap().clone();
    let want = vec![
        format!("<c4soap name=\"GetVariables\" {HEAD} async=\"False\"><param name=\"useronly\" type=\"number\">0</param></c4soap>\0"),
        format!("<c4soap name=\"GetItems\" {HEAD} async=\"False\"><param name=\"filter\" type=\"number\">16896</param></c4soap>\0"),
        format!("<c4soap name=\"GetDataFromVault\" {HEAD} async=\"False\"><param name=\"name\" type=\"string\">solr.drivers_url</param></c4soap>\0"),
        format!("<c4soap name=\"GetNetworkBinding\" {HEAD} async=\"False\"><param name=\"iddevice\" type=\"number\">386</param><param name=\"idbinding\" type=\"number\">6002</param></c4soap>\0"),
        format!("<c4soap name=\"SendToDevice\" {HEAD} async=\"False\"><param name=\"iddevice\" type=\"number\">527</param><param name=\"data\" type=\"string\"><devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>GET_ENDPOINT_LIST</command><params></params></devicecommand></param></c4soap>\0"),
        format!("<c4soap name=\"SendToDeviceAsync\" {HEAD} async=\"True\"><param name=\"iddevice\" type=\"number\">529</param><param name=\"data\" type=\"string\"><devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>GET_PROPERTIES</command><params></params></devicecommand></param></c4soap>\0"),
        format!("<c4soap name=\"IsProjectLocked\" {HEAD} async=\"False\" />\0"),
    ];
    assert_eq!(got, want);
}
