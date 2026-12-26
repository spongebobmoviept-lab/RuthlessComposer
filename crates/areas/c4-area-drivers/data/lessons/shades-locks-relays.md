# shades-locks-relays
Read this when you make shades, locks, relays, contacts, garage doors, alarm panels, or cameras.

## Shades
- Proxy `blind`, 5001, class `BLIND` (not a name with V2).
- Capabilities: `has_level`, `level_open` 100, `level_closed` 0, `level_discrete_control`, `can_stop`, `driver_handles_toggle` False; `always_send_level` in 3.4.2 and later.
- Commands: `SET_LEVEL_TARGET {LEVEL_TARGET}` and `STOP`; `LEVEL_TOGGLE` only when `driver_handles_toggle` is True.
- `movement` (0 open/close, 1 up to down, 2 down to up, 3 out to in, 4 left to right, 5 right to left) and `type` only choose the picture and words.
- When it starts: one `MOVING {LEVEL_TARGET, RAMP_RATE, LEVEL}`; the screens animate. When it stands: `STOPPED {LEVEL}`. No stream of positions.
- Without position feedback do not pretend one: `has_level` False, open 0, closed 1 (with stop: closed 2), `always_send_level` True.

## Relays and contacts
- Provide connections of class `RELAY` and `CONTACT_SENSOR` with consumer False. Then the stock sprinkler, garage, gate and door drivers can use your hardware, and you need no driver for each.
- A relay gets `CLOSE`/`ON`, `OPEN`/`OFF`, `TOGGLE`, `TRIGGER {TIME}` (ms, as text), `GET_STATE`.
- Tell with `C4:SendToProxy(id, "CLOSED", {}, "NOTIFY")` or `"OPENED"` when it really changed: this starts programming. With `STATE_CLOSED`/`STATE_OPENED` at boot, when bound, and after a reconnect: this is silent. Mix them up and every restart opens doors in programming.
- Keep the last state told, to know what is a change.
- When you use a relay of others (consumer): answers come into `ReceivedFromProxy` on that connection. With an own class also handle `OnBindingChanged`.
- For a pulse use `TRIGGER`, not two commands from Lua: the second could get lost.
- Stock relay and contact drivers are self-contained: their proxy has the driver's own file name. Look at one before you write `<proxies>`.

## Doors, gates
- Pair the relay with a contact for the real position; the stock relay door drivers take both. Do not write an own door driver for that.
- Never send a toggle twice because no answer came: look at the contact first.

## Locks
- Proxy `lock`: `LOCK`, `UNLOCK`, `TOGGLE`; from a linked relay `CLOSE` (lock) and `OPEN` (unlock). Users and settings each need their `has_...` capability; then answer `REQUEST_USERS`, `REQUEST_SETTINGS`.
- `LOCK_STATUS_CHANGED {LOCK_STATUS, LAST_ACTION_DESCRIPTION, SOURCE, MANUAL}` with `locked`, `unlocked`, `unknown`, `fault`. At start `LOCK_STATUS_INITIALIZE`: it starts no programming.
- `BATTERY_STATUS_CHANGED` with `normal`, `warning`, `critical`.
- The proxy keeps capabilities: tell changes with `CAPABILITY_CHANGED {NAME, VALUE}`. After `SET_CUSTOM_SETTING` send all `CUSTOM_SETTINGS` again.
- Never log codes, never unlock from a queue of old commands.

## Alarm panels
- Proxies `securitypanel` and one `security` per partition. At start `PANEL_ZONE_INFO` and `HAS_ZONE` for each zone, `PARTITION_STATE_INIT`, `ZONE_STATE`.
- `PARTITION_STATE {STATE, TYPE, DELAY_TIME_TOTAL, DELAY_TIME_REMAINING}` with exactly these: `ALARM`, `ARMED`, `DISARMED_READY`, `DISARMED_NOT_READY`, `EXIT_DELAY`, `ENTRY_DELAY`, `CONFIRMATION_REQUIRED`, `OFFLINE`.
- Arming comes as `PARTITION_ARM {ArmType, UserCode, Bypass, InterfaceID}`; `ArmType` is one of your `arm_states`. A refusal: `ARM_FAILED`.
- Zones are contacts; each has a type number that decides picture and wording.
- One panel dropped messages that came too quickly: one at a time, with pauses of 100 to 700 ms.
- Line down: `OFFLINE`, never "disarmed".

## Cameras
- Proxy `camera`. The addresses are asked with `UIRequest` and answered at once as XML text: `GET_SNAPSHOT_QUERY_STRING`, `GET_MJPEG_QUERY_STRING`, `GET_RTSP_H264_QUERY_STRING`. The answer stands in its tag, for example `<snapshot_query_string>`, and is only the part after the address.
- Streams that change: `GET_STREAM_URLS` and `STREAM_URLS_READY {KEY, URLS}` (3.3.2 and later).
- H.264, not H.265, about 720p for touch screens. Sound G.711.
- Director does basic and digest sign-in with the user and password of the proxy. Do not put them into the address.
- Old picture addresses are kept by screens: a new number in the address brings a new picture.
