#!/usr/bin/env python3
"""Record the exact request bytes the reference Python client (engine/c4director.py) sends
for a fixed list of calls, and the exact strings its payload builders return.

No network: the client's socket is replaced by a recorder and every call gets a canned reply.
The output, tests/fixtures/python_requests.json, is what tests/python_parity.rs compares the
Rust client against, byte for byte.

    python3 tests/gen_python_fixtures.py            # rewrite the fixture
    python3 tests/gen_python_fixtures.py --check    # fail if the fixture is out of date

The engine folder is found at ../../../../engine from this file, or set C4_ENGINE_DIR.
Every argument below is a made-up placeholder; keep it that way.
"""
import json, os, sys
import xml.etree.ElementTree as ET

HERE = os.path.dirname(os.path.abspath(__file__))
ENGINE = os.environ.get("C4_ENGINE_DIR") or os.path.normpath(os.path.join(HERE, "..", "..", "..", "..", "engine"))
sys.path.insert(0, ENGINE)
import c4director as c  # noqa: E402

AWKWARD = 'A & B <"x">'
TAG = "0123456789abcdef0123456789abcdef"


class Recorder:
    def __init__(self):
        self.sent = []

    def sendall(self, data):
        self.sent.append(data)


class Canned:
    """Stands in for the reply queue: every call gets the same harmless reply."""

    def get(self, timeout=None):
        # The body is a number (so Add* calls find an id) and also holds an empty project
        # (so export_project finds one). Only the bytes SENT are recorded.
        raw = b'<c4soap name="X" result="1">7<currentstate><systemitems/></currentstate></c4soap>'
        return c.Response(name="X", result="1", root=ET.fromstring(raw), raw=raw)


def client():
    d = c.C4Director("placeholder-host", c.Identity("cert.pem", "key.pem"))
    d._sock = Recorder()
    d._resp = Canned()
    return d


ENTRY = c.build_schedule_entry("Test & entry", enabled=False, offset=c.SCHED_SUNSET, offset_minutes=-30,
                               frequency=c.SCHED_WEEKLY, daymask=42, rate=2, event_id=9,
                               start_date=(3, 4, 2031), randomize=5)

# name -> function(client). One or more requests may be sent per case.
REQUESTS = [
    ("raw_call_no_params", lambda d: d.call("GetDirectorInfo")),
    ("raw_call_params", lambda d: d.call("Anything", [c.C4Param("n", "number", "5"), c.C4Param("s", "string", AWKWARD),
                                                     c.C4Param("x", "xml", "<a b=\"1\"/>"),
                                                     c.C4Param("r", "string", "<raw/>", raw=True)])),
    ("raw_call_envelope", lambda d: d.call("Anything", None, session="7", operation="R", category="navigator")),
    # session / events
    ("enable_events", lambda d: d.enable_events()),
    ("disable_events", lambda d: d.enable_events(False)),
    ("register_event_listener", lambda d: d.register_event_listener("OnItemAdded")),
    ("unregister_event_listener", lambda d: d.unregister_event_listener("OnItemAdded")),
    ("ping", lambda d: d.ping()),
    ("director_info", lambda d: d.director_info()),
    ("version_info", lambda d: d.version_info()),
    ("common_name", lambda d: d.common_name()),
    # items (read)
    ("get_items", lambda d: d.get_items()),
    ("get_items_filter", lambda d: d.get_items(filter=c.ITEMS_FILTER_COMPOSER)),
    ("get_item", lambda d: d.get_item(31)),
    ("get_item_by_name", lambda d: d.get_item_by_name(AWKWARD)),
    ("get_multiple_items", lambda d: d.get_multiple_items([1, 19, 31])),
    ("get_multiple_items_filter", lambda d: d.get_multiple_items([1, 19], 512)),
    ("get_item_ids", lambda d: d.get_item_ids()),
    ("get_item_ids_parent", lambda d: d.get_item_ids(19)),
    ("get_items_changed_tick_count", lambda d: d.get_items_changed_tick_count()),
    ("get_project_items", lambda d: d.get_project_items()),
    ("get_room_items", lambda d: d.get_room_items(19)),
    ("get_project_c4i", lambda d: d.get_project_c4i()),
    ("get_project_c4i_name", lambda d: d.get_project_c4i("light_v2.c4i")),
    ("get_device_state", lambda d: d.get_device_state(3)),
    ("get_config_value", lambda d: d.get_config_value("some.name")),
    ("get_data_from_vault", lambda d: d.get_data_from_vault("solr.drivers_url")),
    ("get_director_memory_usage", lambda d: d.get_director_memory_usage()),
    ("get_device_memory_usage", lambda d: d.get_device_memory_usage()),
    ("get_device_memory_usage_device", lambda d: d.get_device_memory_usage(40)),
    ("get_project_version", lambda d: d.get_project_version()),
    ("is_project_locked", lambda d: d.is_project_locked()),
    # variables (read)
    ("get_variables", lambda d: d.get_variables()),
    ("get_variables_useronly", lambda d: d.get_variables(True)),
    ("get_variable", lambda d: d.get_variable(1, 1001)),
    ("get_variables_by_device", lambda d: d.get_variables_by_device(1)),
    ("get_variables_by_type", lambda d: d.get_variables_by_type(c.VariableType.BOOLEAN)),
    # programming (read)
    ("get_code_items", lambda d: d.get_code_items()),
    ("get_event_code_items", lambda d: d.get_event_code_items(3, 16)),
    # bindings (read)
    ("get_bindings_by_device", lambda d: d.get_bindings_by_device(32)),
    ("get_bindings", lambda d: d.get_bindings()),
    ("get_bindings_by_class", lambda d: d.get_bindings_by_class("HDMI")),
    ("get_bindings_by_class_provider", lambda d: d.get_bindings_by_class("HDMI", True)),
    ("get_bindings_by_type", lambda d: d.get_bindings_by_type(1)),
    ("get_bindings_by_type_consumer", lambda d: d.get_bindings_by_type(1, False)),
    ("get_bindings_by_device_and_type", lambda d: d.get_bindings_by_device_and_type(32, 1)),
    ("get_bindings_by_device_and_type_provider", lambda d: d.get_bindings_by_device_and_type(32, 1, True)),
    ("get_network_bindings", lambda d: d.get_network_bindings()),
    ("get_network_bindings_type", lambda d: d.get_network_bindings(3)),
    ("get_network_binding", lambda d: d.get_network_binding(35, 6001)),
    ("find_network_binding_uuid", lambda d: d.find_network_binding(uuid="example-uuid-0001")),
    ("find_network_binding_address", lambda d: d.find_network_binding(address="192.0.2.20")),
    ("find_network_binding_both", lambda d: d.find_network_binding("example-uuid-0001", "192.0.2.20")),
    ("get_network_bindings_by_device", lambda d: d.get_network_bindings_by_device(35)),
    ("get_network_connections", lambda d: d.get_network_connections()),
    ("get_network_connections_by_device", lambda d: d.get_network_connections_by_device(35)),
    ("get_network_servers", lambda d: d.get_network_servers()),
    # discovery
    ("get_discovered_devices", lambda d: d.get_discovered_devices()),
    ("get_sddp_devices", lambda d: d.get_sddp_devices()),
    ("get_sddp_devices_hidden", lambda d: d.get_sddp_devices(True)),
    ("get_sddp_devices_not_hidden", lambda d: d.get_sddp_devices(False)),
    ("hide_sddp_device", lambda d: d.hide_sddp_device("example-uuid-0001")),
    ("unhide_sddp_device", lambda d: d.hide_sddp_device("example-uuid-0001", False)),
    ("get_ssdp_devices", lambda d: d.get_ssdp_devices()),
    ("get_dddp_devices", lambda d: d.get_dddp_devices()),
    ("get_physical_devices", lambda d: d.get_physical_devices()),
    ("get_devices_by_c4i", lambda d: d.get_devices_by_c4i("light_v2.c4i")),
    # project settings (read)
    ("get_locale", lambda d: d.get_locale()),
    ("get_country", lambda d: d.get_country()),
    ("get_timezone", lambda d: d.get_timezone()),
    ("get_timezones", lambda d: d.get_timezones()),
    ("get_latitude", lambda d: d.get_latitude()),
    ("get_longitude", lambda d: d.get_longitude()),
    ("get_zipcode", lambda d: d.get_zipcode()),
    ("get_date", lambda d: d.get_date()),
    ("get_time", lambda d: d.get_time()),
    ("get_ssl_only", lambda d: d.get_ssl_only()),
    ("get_local_address", lambda d: d.get_local_address()),
    ("get_controller_disabled", lambda d: d.get_controller_disabled()),
    ("get_primary_controller_limited", lambda d: d.get_primary_controller_limited()),
    ("get_proxy_ids", lambda d: d.get_proxy_ids()),
    ("get_proxy_ids_list", lambda d: d.get_proxy_ids([40, 41])),
    ("get_devices_by_interface", lambda d: d.get_devices_by_interface(c.SYSMAN_INTERFACE_GUID)),
    ("get_uuid_to_deviceid_map", lambda d: d.get_uuid_to_deviceid_map()),
    ("get_timers", lambda d: d.get_timers()),
    # devices / agents
    ("identify_device", lambda d: d.identify_device(40)),
    ("send_to_sysman", lambda d: d.send_to_sysman("<commands><command id=\"1\">status</command></commands>")),
    ("all_bindings", lambda d: d.all_bindings()),
    ("send_to_device", lambda d: d.send_to_device(527, "GET_ENDPOINT_LIST")),
    ("send_to_device_params", lambda d: d.send_to_device(40, "SET_LEVEL", c.cmd_param("LEVEL", 50, "INTEGER"))),
    ("send_to_device_async", lambda d: d.send_to_device(32, "GET_PROPERTIES", async_=True)),
    ("send_to_device_using_c4i", lambda d: d.send_to_device_using_c4i("control4_agent_scheduler.c4i", "GET_ALL_ENTRIES")),
    ("send_to_device_using_c4i_params", lambda d: d.send_to_device_using_c4i("light_v2.c4i", "A&B", c.cmd_param("LEVEL", 50, "INTEGER"))),
    ("agent_request", lambda d: d.agent_request(3, "GET_SCENE", [("SCENE_ID", "7"), ("NOTE", AWKWARD)])),
    ("get_schedules", lambda d: d.get_schedules()),
    ("get_schedule", lambda d: d.get_schedule(12)),
    ("add_schedule", lambda d: d.add_schedule(ENTRY)),
    ("modify_schedule", lambda d: d.modify_schedule(ENTRY)),
    ("delete_schedule", lambda d: d.delete_schedule(12)),
    ("find_agent_id", lambda d: d.find_agent_id("Advanced Lighting")),
    ("get_scene_list", lambda d: d.get_scene_list(3)),
    ("get_scene", lambda d: d.get_scene(3, 7)),
    ("edit_scene", lambda d: d.edit_scene(3, "<AdvScene><name>Test & scene</name><scene_id>7</scene_id></AdvScene>")),
    # variables (write)
    ("add_variable_defaults", lambda d: d.add_variable("TestVar")),
    ("add_variable_full", lambda d: d.add_variable(AWKWARD, "hello", c.VariableType.STRING, True, "a <note>")),
    ("remove_variable", lambda d: d.remove_variable(1005)),
    ("rename_variable", lambda d: d.rename_variable(1005, AWKWARD)),
    ("modify_variable_value", lambda d: d.modify_variable(1005, "value", 42)),
    ("modify_variable_description", lambda d: d.modify_variable(1005, "description", "a <note>")),
    ("modify_variable_both", lambda d: d.modify_variable(1005, value="on", description="both")),
    # programming (write)
    ("add_code_item_defaults", lambda d: d.add_code_item(3, 16, c.cmd_payload("ON"))),
    ("add_code_item_full", lambda d: d.add_code_item(3, 16, c.var_assign(450, 1), display=AWKWARD, type=c.CodeItemType.IF,
                                                     id_parent=27, id_before=28, id_creator=5, id_cmdcond_device=450)),
    ("program_command_defaults", lambda d: d.program_command(3, 16, 40, "ON")),
    ("program_command_full", lambda d: d.program_command(3, 16, 40, "SET_LEVEL", c.cmd_param("LEVEL", 50, "INTEGER"),
                                                         "Set lamp to 50%", 27, "agent", "9")),
    ("program_scene_defaults", lambda d: d.program_scene(3, 16, 9, 7)),
    ("program_scene_full", lambda d: d.program_scene(3, 16, 9, 7, "Evening scene", 27)),
    ("program_if_defaults", lambda d: d.program_if(3, 16, 1001, 1, 1)),
    ("program_if_full", lambda d: d.program_if(3, 16, 1001, "abc", 1, "!=", "string", "If name is not abc", 27)),
    ("program_setvar_defaults", lambda d: d.program_setvar(3, 16, 1001, 1, 1)),
    ("program_setvar_full", lambda d: d.program_setvar(3, 16, 1001, 2.5, 1, "+=", "float", "Add 2.5", 27)),
    ("update_code_item_defaults", lambda d: d.update_code_item(3, 16, 42, c.cmd_payload("OFF"))),
    ("update_code_item_full", lambda d: d.update_code_item(3, 16, 42, c.cmd_payload("OFF"), "Lamp off", 40)),
    ("move_code_item_defaults", lambda d: d.move_code_item(3, 16, 42)),
    ("move_code_item_full", lambda d: d.move_code_item(3, 16, 42, 27, 28)),
    ("update_code_item_creator", lambda d: d.update_code_item_creator(3, 16, 42, 100100)),
    ("enable_code_item_on", lambda d: d.enable_code_item(3, 16, 42)),
    ("enable_code_item_off", lambda d: d.enable_code_item(3, 16, 42, False)),
    ("remove_code_item", lambda d: d.remove_code_item(3, 16, 42)),
    # bindings (write) -- bytes only, never sent to a controller from tests
    ("add_binding", lambda d: d.add_binding(208, 300, 224, 204, "BUTTON_LINK")),
    ("remove_binding", lambda d: d.remove_binding(224, 204, "BUTTON_LINK")),
    ("add_network_binding_defaults", lambda d: d.add_network_binding(35, 6001, 2, "192.0.2.20")),
    ("add_network_binding_full", lambda d: d.add_network_binding(35, 6001, 1, "example-uuid-0001", "c4:example")),
    ("remove_network_binding", lambda d: d.remove_network_binding(35, 6001)),
    # items (write)
    ("add_item", lambda d: d.add_item(19, AWKWARD, c.ItemType.ROOM, "<item><itemdata/></item>", 4)),
    ("add_room", lambda d: d.add_room(4, "Test Room", TAG)),
    ("add_site", lambda d: d.add_site("Test Site", tag=TAG)),
    ("add_site_parent", lambda d: d.add_site("Test Site", 5, TAG)),
    ("add_building", lambda d: d.add_building(2, "Test Building", TAG)),
    ("add_floor", lambda d: d.add_floor(3, "Test Floor", TAG)),
    ("add_device_bare", lambda d: d.add_device(19, "Test Light", "light_v2")),
    ("add_device_c4i", lambda d: d.add_device(19, "Test Light", "light_v2.c4i")),
    ("add_device_c4z", lambda d: d.add_device(19, "Test Light", "light_v2.c4z")),
    ("add_device_c4z_upper", lambda d: d.add_device(19, "Test Light", "Light V2.C4Z")),
    ("add_device_c4i_upper", lambda d: d.add_device(19, "Test Light", "LIGHT.C4I")),
    ("edit_item_name", lambda d: d.edit_item_name(31, AWKWARD)),
    ("edit_item_data", lambda d: d.edit_item_data(31, "<itemdata><tag>t</tag></itemdata>")),
    ("edit_device_data", lambda d: d.edit_device_data(31, "<itemdata><tag>t</tag></itemdata>")),
    ("remove_item", lambda d: d.remove_item(31)),
    ("move_item_default", lambda d: d.move_item(31, 19)),
    ("move_item_before", lambda d: d.move_item(31, 19, 33)),
    # lifecycle
    ("save_project", lambda d: d.save_project()),
    ("export_project", lambda d: d.export_project()),
    ("restore_project", lambda d: d.restore_project("<currentstate><systemitems/></currentstate>",
                                                    replace_everything=True)),
    ("execute_command", lambda d: d.execute_command(3, 16)),
    ("execute_event", lambda d: d.execute_event(3, 16)),
    # project settings (write)
    ("set_latitude", lambda d: d.set_latitude(12.5)),
    ("set_longitude", lambda d: d.set_longitude("-45.25")),
    ("set_country", lambda d: d.set_country("XX", "Example & Land")),
    ("set_zipcode", lambda d: d.set_zipcode("00000")),
    ("set_locale", lambda d: d.set_locale("C", "C", "8859-15")),
    ("set_timezone", lambda d: d.set_timezone("Etc/UTC")),
    ("set_ssl_only_on", lambda d: d.set_ssl_only(True)),
    ("set_ssl_only_off", lambda d: d.set_ssl_only(False)),
]

# Methods of the Python client that send nothing (they refuse on purpose).
REFUSES = ["add_agent"]

PAYLOADS = [
    ("esc", c._esc("a & b < c > d \"e\" 'f'")),
    ("device_command_defaults", c.device_command("GET_ENDPOINT_LIST")),
    ("device_command_full", c.device_command("A&B", "<x/>", "agent", "3")),
    ("cmd_payload", c.cmd_payload("STOP")),
    ("cmd_param_default", c.cmd_param("NAME", AWKWARD)),
    ("cmd_param_integer", c.cmd_param("LEVEL", 50, "INTEGER")),
    ("var_assign_defaults", c.var_assign(450, 1)),
    ("var_assign_full", c.var_assign(450, "x<y", "+=", "string")),
    ("var_condition_defaults", c.var_condition(1001, 1)),
    ("var_condition_full", c.var_condition(1001, 3, ">=", "int")),
    ("scene_activate", c.scene_activate(7, 3)),
    ("schedule_entry_defaults", c.build_schedule_entry("Morning")),
    ("schedule_entry_full", ENTRY),
    ("room_item_data", c.room_item_data(TAG)),
    ("site_item_data", c.site_item_data(TAG)),
    ("building_item_data", c.building_item_data(TAG)),
    ("floor_item_data", c.floor_item_data(TAG)),
    ("build_request_empty", c.build_request("GetDirectorInfo").decode()),
    ("ids_xml", c.C4Director._ids_xml([1, 19, 31])),
    ("ids_xml_empty", c.C4Director._ids_xml([])),
    ("items_filter_composer", str(c.ITEMS_FILTER_COMPOSER)),
    ("sysman_interface_guid", c.SYSMAN_INTERFACE_GUID),
    ("scheduler_agent", str(c.C4Director.SCHEDULER_AGENT)),
]


def generate():
    requests = {}
    for name, fn in REQUESTS:
        d = client()
        fn(d)
        requests[name] = [b.decode("utf-8") for b in d._sock.sent]
    for name in REFUSES:
        d = client()
        try:
            getattr(d, name)(1, "Test Agent", 9)
            raise SystemExit(f"{name} was expected to refuse")
        except NotImplementedError:
            assert not d._sock.sent
    # Every public method of the client must be covered by a case above, so a method added
    # to the Python client later cannot be missed silently.
    covered = set(REFUSES) | {"call", "connect", "close"}
    import inspect
    src = inspect.getsource(sys.modules[__name__])
    public = [n for n, f in vars(c.C4Director).items() if callable(f) and not n.startswith("_")]
    missing = [n for n in public if n not in covered and f"d.{n}(" not in src]
    # A reply helper that sends nothing, and And/Or, which the programming area sends itself on the Rust side.
    static_only = {"added_device_ids", "add_expression_part"}
    missing = [n for n in missing if n not in static_only]
    if missing:
        raise SystemExit("no fixture case for Python method(s): " + ", ".join(missing))
    return {
        "_about": "Generated by tests/gen_python_fixtures.py from engine/c4director.py. Do not edit by hand.",
        "python_methods": sorted(public),
        "requests": requests,
        "payloads": dict(PAYLOADS),
    }


def main():
    out = os.path.join(HERE, "fixtures", "python_requests.json")
    text = json.dumps(generate(), indent=1, ensure_ascii=True, sort_keys=True) + "\n"
    if "--check" in sys.argv:
        current = open(out).read() if os.path.exists(out) else ""
        if current != text:
            print("fixture is out of date: run python3 tests/gen_python_fixtures.py")
            sys.exit(1)
        print("fixture is up to date")
        return
    with open(out, "w") as f:
        f.write(text)
    data = json.loads(text)
    print(f"wrote {out}: {len(data['requests'])} request cases, {len(data['payloads'])} payloads")


if __name__ == "__main__":
    main()
