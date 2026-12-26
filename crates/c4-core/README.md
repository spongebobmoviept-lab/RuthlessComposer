# c4-core

The protocol core of the native Composer replacement: an async Rust client for a Control4
Director. It speaks `c4soap` over mutual TLS with the dealer client certificate, with no
Control4 software in the loop.

It is a port of the verified Python client `engine/c4director.py`. Every request the Python
client can send is reproduced byte for byte (158 request cases and 23 payload builders are
compared in `tests/python_parity.rs`).

```toml
[dependencies]
c4-core = { path = "../c4-core" }
tokio = { version = "1", features = ["full"] }
```

## Quick start

```rust
use c4_core::{decode, Director, Identity, DIRECTOR_PORT};

#[tokio::main]
async fn main() -> c4_core::Result<()> {
    // Paths only. The files are read at connect time and never logged.
    let identity = Identity { cert_path: "/path/client-cert.pem".into(), key_path: "/path/client-key.pem".into() };
    let director = Director::connect("192.0.2.10", DIRECTOR_PORT, &identity).await?;

    let info = director.director_info().await?.check()?;
    println!("{}", decode::director_info(&info.root).name);

    let items = director.get_items_composer().await?.check()?;
    for room in decode::items_flat(&items.root).iter().filter(|i| i.item_type.as_deref() == Some("8")) {
        println!("room {} {}", room.id, room.name);
    }

    let mut events = director.events();          // subscribe first
    director.enable_events().await?;             // then switch the push on
    let first = events.recv().await.unwrap();
    println!("{} {}", first.name, first.to_json());
    Ok(())
}
```

`Identity::from_env()` reads `C4_CERT` and `C4_KEY`.

## The rule that matters

A reply with `result="1"` is **not** success.

- An unknown *method* is answered with a fault that still says `result="1"`.
- An unknown or misspelled *parameter* is silently ignored. A missing one usually gives an
  empty reply.
- Some refusals are an `<error>` or a `<fail>` directly under the root.

So: use `Response::ok()` / `fault()` / `check()`, never `result` alone. After a write, read
the change back. Never invent a wire parameter name: use the typed helpers, or a shape you
have confirmed yourself by a live read-back on the lab.

## Connection

| | |
|---|---|
| `Identity { cert_path, key_path }` | Client certificate and key, PEM. `Identity::new(c, k)`, `Identity::from_env()`. |
| `Director::connect(host, port, &identity).await` | TLS with the client certificate, no server-certificate check (Composer does not check either), 15 s timeouts. |
| `Director::connect_with(host, port, &identity, ConnectOptions { .. })` | `connect_timeout`, `call_timeout`, `ca_path` (pin a CA), `key_password`, `security_level`, `event_capacity`. |
| `Director::from_stream(stream, opts)` | Run the protocol over any stream (a tunnel for remote access, a pipe in tests). |
| `director.clone()` | Cheap. Every clone shares the one connection. `Director` is `Send + Sync`. |
| `is_connected()`, `closed().await`, `close().await` | State, "tell me when it drops" (use it to reconnect), and shutdown. |
| `host()`, `port()`, `tls_info()`, `stats()`, `call_timeout()` | For display and diagnostics. |

TLS: the system default policy is tried first. If the certificate will not load or the
handshake fails, one retry is made at OpenSSL security level 0 with TLS 1.0 allowed, for
controllers with old TLS or weak keys. Set `security_level: Some(n)` to pin a level.

## Calls

```rust
use c4_core::Param;

// Any method, any params.
let r = director.call("GetItem", &[Param::number("iditem", 31)]).await?;
if r.ok() { println!("{}", r.raw); } else { eprintln!("{:?}", r.fault()); }

// A request Composer marks async="True": the Director sends NO reply; results come as events.
director.send_no_reply("SendToDeviceAsync", &[/* .. */])?;
```

- `call(method, &[Param]) -> Result<Response>`: one request, one reply.
- `call_with(method, &[Param], &RequestOptions)`: custom `session` / `operation` / `category`
  or a per-call `timeout`.
- `send_no_reply(method, &[Param])`: writes `async="True"`. Checked live: no reply comes.

Calls from any number of tasks are sent one at a time, like Composer does on each of its connections.
Commands to devices go first, then what a person looks at, then reading in the background (`line.rs`,
`read_as`). A device that did not answer a read is left alone for 30 seconds, or until its late answer comes
(`Error::Quiet`); a call with its own `timeout` is always sent. There are **no sequence numbers** in c4soap; a reply is matched to the
oldest waiting call, and the method name the Director echoes is checked. If a call times out,
its late reply is swallowed and never handed to the next call. A call whose task is
cancelled still goes out whole.

### `Param`

| Builder | On the wire |
|---|---|
| `Param::number("iddevice", 5)` | `<param name="iddevice" type="number">5</param>` |
| `Param::string("name", "A & B")` | `<param name="name" type="string">A &amp; B</param>` |
| `Param::bool("enable", true)` | `<param name="enable" type="bool">True</param>` |
| `Param::raw("data", "<devicecommand>..")` | `type="string"`, the XML embedded without escaping |
| `Param::xml("x", "<a/>")` | `type="xml"`, embedded without escaping |
| `Param::new(name, ty, value)` | any type token, value escaped |

### `Response`

| | |
|---|---|
| `name`, `result`, `raw`, `root` | Echoed method, the `result` attribute, the XML string as received, the parsed tree. |
| `ok()` | `result == "1"` and no fault. Necessary, not sufficient. |
| `fault()` | The error text: `fault/error`, `<error>` or `<fail>`. |
| `check()` | Turns a fault into `Err(Error::Fault)`. |
| `text()`, `ret_id()` | Scalar body; the new id of an `Add*` call. |
| `added_device_id()`, `added_device_ids()` | Ids out of an `AddDevice` reply. |
| `body()`, `body_raw()` | First child element; the body exactly as received (for exact round trips of a scene or a schedule entry). |
| `is_empty()`, `is_success()` | No body at all; body is `<success/>`. |
| `to_json()` | `{ name, ok, fault, body }`. |

### `Element` (the XML tree)

Fields `name`, `attrs`, `text`, `children`, `tail`, like Python's ElementTree.
`attr(n)`, `child(n)`, `children_named(n)`, `child_text(n)`, `find("a/b")`, `find(".//a")`,
`find_all(path)`, `find_text(path)`, `find_i64(path)`, `iter(name)`, `descendants()`,
`text_content()`, `to_xml()`, `inner_xml()`, `to_json()`. On the lab's replies it builds the
same tree as ElementTree; the one difference is that a `ns:` prefix stays part of the name.

## Events

```rust
let mut rx = director.events();              // tokio::sync::broadcast::Receiver<Event>
director.enable_events().await?;             // EnableEvents with enable=1
while let Ok(ev) = rx.recv().await {
    match ev.name.as_str() {
        "OnAlive" => {}
        "OnDataToUI" => println!("device {:?}: {}", ev.device_id(), ev.to_json()),
        "OnVariableChanged" | "OnItemAdded" => println!("{}", ev.raw),
        _ => {}
    }
}
```

`Event` has `name`, `root`, `raw`, `param(n)`, `param_text(n)`, `param_i64(n)`, `device_id()`,
`to_json()`; it is cheap to clone. `disable_events()` stops the push.
`register_event_listener("OnItemAdded")` subscribes to one event type instead of all.

Checked live: `EnableEvents` **needs** the `enable` param. Without it the Director answers
`<success/>` and sends nothing. `OnAlive` arrives about every 5 s once enabled.

## Typed helpers

One async method per Director call the Python client wraps, with the same names. Reads return
`Result<Response>`; `Add*` calls return `Result<(Response, Option<i64>)>` (the reply and the
new id). The doc comment of each says how its wire shape was confirmed.

| Area | Methods |
|---|---|
| Session | `enable_events` `disable_events` `set_events_enabled` `register_event_listener` `unregister_event_listener` `ping` `director_info` `version_info` `common_name` |
| Items (read) | `get_items(filter)` `get_items_composer` `get_item` `get_item_by_name` `get_multiple_items` `get_item_ids` `get_items_changed_tick_count` `get_project_items` `get_room_items` `get_project_c4i` `get_device_state` `get_config_value` `get_data_from_vault` `get_director_memory_usage` `get_device_memory_usage` `get_project_version` `is_project_locked` |
| Variables | `get_variables(useronly)` `get_variable` `get_variables_by_device` `get_variables_by_type` `add_variable` `modify_variable` `rename_variable` `remove_variable` |
| Programming | `get_code_items` `get_event_code_items` `add_code_item(&CodeItemSpec)` `program_command` `program_scene` `program_if` `program_setvar` `update_code_item` `move_code_item` `update_code_item_creator` `enable_code_item` `remove_code_item` `execute_command` (`execute_event` = old name) |
| Connections | `get_bindings` `get_bindings_by_device` `get_bindings_by_class` `get_bindings_by_type` `get_bindings_by_device_and_type` `all_bindings` `get_network_bindings` `get_network_binding` `find_network_binding` `get_network_bindings_by_device` `get_network_connections` `get_network_connections_by_device` `get_network_servers` `add_binding` `remove_binding` `add_network_binding` `remove_network_binding` |
| Discovery | `get_discovered_devices` `get_sddp_devices` `hide_sddp_device` `get_ssdp_devices` `get_dddp_devices` `get_physical_devices` `get_devices_by_c4i` `get_devices_by_interface` `get_proxy_ids` `get_uuid_to_deviceid_map` |
| Devices | `send_to_device` `send_to_device_async` `send_to_device_no_reply` `send_to_device_using_c4i` `identify_device` `send_to_sysman` `get_timers` |
| Agents | `agent_request` `find_agent_id` `get_schedules` `get_schedule` `add_schedule` `modify_schedule` `delete_schedule` `get_scene_list` `get_scene` `edit_scene` |
| Items (write) | `add_item` `add_site` `add_building` `add_floor` `add_room` `add_device` `edit_item_name` `edit_item_data` `edit_device_data` `move_item` `remove_item` `save_project` |
| Settings | `get_locale` `get_country` `get_timezone` `get_timezones` `get_latitude` `get_longitude` `get_zipcode` `get_date` `get_time` `get_ssl_only` `get_local_address` `get_controller_disabled` `get_primary_controller_limited` `set_latitude` `set_longitude` `set_country` `set_zipcode` `set_locale` `set_timezone` `set_ssl_only` |

Constants: `Director::SCHEDULER_AGENT` (100100), `Director::ITEMS_FILTER_COMPOSER` (16896),
`Director::SYSMAN_INTERFACE_GUID`, `DIRECTOR_PORT` (5021).

`add_agent` exists only to say no: `AddAgent` is not a Director method. It sends nothing and
returns `Error::Unsupported`. Agents are added with `add_agent_item` (`AddItem`, type 9).

`guard` stops changes before they reach the wire: `Director::set_read_only` for a look-only system,
`Director::practice` for a dry run. `redact` takes secrets out of text for logs.

```rust
use c4_core::{cmd_param, variable_type, CodeItemSpec, ScheduleEntry};

// A variable: add, change, remove. Read back after each step in real code.
let (_reply, id) = director.add_variable("Test Flag", "0", variable_type::NUMBER, false, "").await?;
let id = id.expect("new variable id");
director.modify_variable(id, Some("1"), None).await?;
director.remove_variable(id).await?;

// A device command with a parameter.
director.send_to_device(40, "SET_LEVEL", &cmd_param("LEVEL", 50, "INTEGER")).await?;

// Programming: on event 16 of device 3, send ON to device 40.
let (_, _step) = director.program_command(3, 16, 40, "ON", "", "", 0, "", "-1").await?;

// A scheduler entry.
let entry = ScheduleEntry { offset_minutes: 7 * 60, ..ScheduleEntry::new("Morning") };
director.add_schedule(&entry.to_xml()).await?;

// A scene: read, edit the XML, write back exactly.
let scene = director.get_scene(agent_id, 7).await?;
director.edit_scene(agent_id, scene.body_raw()).await?;
```

## Payload builders

Same templates as the Python client, byte for byte.

`device_command(command, params_xml, owneridtype, owneriditem)`,
`simple_command(command, params_xml)` (default owner), `cmd_payload(..)`,
`cmd_param(name, value, "INTEGER")`, `var_assign(id, value, "=", "int")`,
`var_condition(id, value, "==", "int")`, `scene_activate(scene_id, agent_item_id)`,
`agent_command(command, &[(name, value)])`, `ScheduleEntry { .. }.to_xml()`,
`room_item_data(tag)`, `site_item_data(tag)`, `building_item_data(tag)`,
`floor_item_data(tag)`, `new_tag()`, `ids_xml(&[i64])`, `esc(s)`.

Enums and constants: `CodeItemType::{Action, If, Loop, Else}`, `item_type::{PROJECT, SITE,
BUILDING, FLOOR, DRIVER, PROXY, ROOM, AGENT}`, `variable_type::{STRING, NUMBER, ..}`,
`SCHED_CLOCK/SUNRISE/SUNSET`, `SCHED_ONCE/DAILY/WEEKLY/MONTHLY/YEARLY`.

## Decoders

`c4_core::decode` turns the common replies into plain `Serialize` structs:

| Function | Result |
|---|---|
| `director_info(&root)` | `DirectorInfo { name, uuid, dev_id }` |
| `versions(&root)` | `Vec<VersionEntry>` |
| `items_flat(&root)` | `Vec<Item>`: one row per project item, identical to the Python `items_to_json` |
| `item_tree(&root)` / `count_items(&root)` | `Vec<ItemNode>` with typed ids, parents and children |
| `variables(&root)` | `Vec<Variable>` |
| `code_events(&root)` / `code_steps(&root)` | Programming as `CodeEvent` / `CodeItem` trees |
| `bindings(&root)` | `Vec<Binding>` with classes and what each is bound to |

Anything else: `response.root.to_json()` gives a compact JSON view of any reply.

## Errors

`Error::{Io, Tls, Timeout { method }, Closed, Xml { message, raw }, Fault { method, message },
Invalid, Unsupported}`. `call` returns `Err` only when the transport failed, nothing came back
in time, or the reply was not XML. A fault is a normal `Response`; `check()` makes it an error.

## What is and is not checked live

Checked through this crate against the lab controller (Director 3.4.2):

- connect over TLS 1.3 with the client certificate;
- every read helper in the table above (none faults; several cross-checked against each other);
- events: nothing before `enable_events`, a stream after it, nothing after `disable_events`;
- a request marked `async="True"` gets no reply;
- 24 tasks sharing one connection each get their own reply;
- one reversible write: add a variable, change its value, change its description, rename
  it, remove it, each step confirmed by read-back.

Not run from this crate (the bytes are identical to the Python client's, which is where each
was confirmed or not): the other writes. In particular **never run against the lab**:
`add_binding`, `remove_binding`, `add_network_binding`, `remove_network_binding`,
`identify_device` in a loop, anything that restarts or restores. `remove_binding`,
`add_network_binding`, `remove_network_binding`, `hide_sddp_device`, `identify_device`,
`send_to_sysman`, `get_config_value`, `set_zipcode` and `save_project` carry wire names that
were never proven by a live read-back. The per-method status is in
`../../../coverage/methods.json`.

Not ported: nothing the Python client has is missing. `sysman_query` (the separate line
protocol) is ported but not exercised live. The remote (relay tunnel) transport is not here;
`Director::from_stream` is the hook for it.

## Tests

```bash
export CARGO_TARGET_DIR=../../target-core

cargo test                       # unit + mock + TLS loopback + Python parity; no network
cargo run --example smoke        # needs C4_HOST, C4_CERT, C4_KEY; read-only

# live checks, read-only
cargo test --test live_lab -- --ignored --test-threads=1
# plus the one reversible write (a test variable added and removed); lab only
C4_LAB_WRITES=1 cargo test --test live_lab -- --ignored --test-threads=1
```

When `engine/c4director.py` changes, regenerate the comparison data and rerun:

```bash
python3 tests/gen_python_fixtures.py          # rewrites tests/fixtures/python_requests.json
python3 tests/gen_python_fixtures.py --check  # or just check it is current
cargo test --test python_parity
```

The generator fails if the Python client has a public method with no fixture case, and the
Rust test fails if a fixture case has no Rust call, so a new Python method cannot be missed.
