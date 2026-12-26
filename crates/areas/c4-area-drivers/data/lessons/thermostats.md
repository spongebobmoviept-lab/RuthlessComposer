# thermostats
Read this when you make a thermostat, air conditioner, heating, pool, or a temperature or humidity sensor.

## Shape
- Proxy `thermostatV2`, 5001, class `THERMOSTAT`; room connection 7000 with `TEMPERATURE` and `TEMPERATURE_CONTROL`.
- `<combo>false</combo>`. With combo true the room connections were hidden, and with autobind one unit was tied to dozens of rooms (seen).
- One driver can have several thermostats, or better a main driver with one child per zone.

## Capabilities
- `can_heat`, `can_cool`, `can_do_auto`, `can_change_scale`, `has_single_setpoint`, `has_connection_status`, `has_humidity`, `has_outdoor_temperature`, `hvac_modes`, `hvac_states`, `fan_modes`, `hold_modes`. Lists with commas and no blanks.
- Unit with one target: `has_single_setpoint` True and `can_heat`, `can_cool`, `can_do_auto` False.
- State limits and steps (`setpoint_heat_min_c`, `setpoint_heat_resolution_c` and the like, both scales). Without limits the slider is missing; without steps 3.4.0 and later show many decimals.
- Steps set at run time worked as `TEMPERATURE_RESOLUTION_C`/`_F`. The names with `SETPOINT_` and `CURRENT_` in the documentation did nothing (tested once).
- `has_connection_status` False shows "--" for a unit that answers.
- Extra modes such as Dry and Fan Only work as plain entries in `hvac_modes`.

## Commands
- `SET_SETPOINT_HEAT`, `_COOL`, `_SINGLE` bring `CELSIUS` and `FAHRENHEIT`: use the one the unit works in, do not convert the other. The proxy rounds Celsius to whole degrees in places.
- To set another thermostat send the same names with `FAHRENHEIT` or `CELSIUS`. `SETPOINT` is ignored there and ends far below zero. Never write its variables.
- `SET_MODE_HVAC {MODE}`, `SET_MODE_FAN`, `SET_MODE_HOLD`: compare without looking at capitals.
- Setpoints come in quick rows while someone presses: wait 1 to 5 s of quiet, then send the last.

## What to report
- `TEMPERATURE_CHANGED {TEMPERATURE, SCALE}`, `HEAT_SETPOINT_CHANGED`, `COOL_SETPOINT_CHANGED`, `SINGLE_SETPOINT_CHANGED {SETPOINT, SCALE}`, `HVAC_MODE_CHANGED {MODE}`, `HVAC_STATE_CHANGED {STATE}` (what it does now, not the mode), `FAN_MODE_CHANGED`, `FAN_STATE_CHANGED`, `HUMIDITY_CHANGED`, `SCALE_CHANGED`, `CONNECTION {CONNECTED="true"}`, `MESSAGE_CHANGED` (up to 4 lines).
- After a restart a mode equal to the kept one may be ignored: send Off and then the real one, once.
- If a list of modes does not show, `CONNECTION` false and then true made the screens read it again.

## Talking to the unit
- Read, change, write back the whole set of fields; many units take a missing field as 0.
- Some refuse half degrees: on a refusal round and try once.
- In auto the cool target must be above the heat target by a gap. Move the other one along.
- One request at a time. After writing read again: the unit may have corrected the value, and some do not push changes that you made yourself.
- Several units behind one bridge: the bridge asks once for all.

## Presets and schedules
- `PRESET_FIELDS_CHANGED` must be sent or "Done" stays grey. A field of type list shows; number did not. Keep your own copy of presets.
- A schedule event brings only its id. In "Hold Until" the month counts from 0. Preset ids in commands: 4.3.

## Sensors for other thermostats
- Provide a connection of class `TEMPERATURE_VALUE` or `HUMIDITY_VALUE`. Once: `VALUE_INITIALIZE {STATUS="active", TIMESTAMP=os.time(), CELSIUS, FAHRENHEIT}`; then `VALUE_CHANGED {CELSIUS, FAHRENHEIT, TIMESTAMP}`. Answer `GET_SENSOR_VALUE`.
- The documentation says `VALUE_INITIALIZED`, but Control4's own thermostat reads only `VALUE_INITIALIZE`. Send the short one, accept both.
- Readings older than 900 s are thrown away: repeat an unchanged value every few minutes, unless the sensor is really gone; then `VALUE_UNAVAILABLE`.

## Programming
- The proxy brings its own events and conditions for mode, state and temperature. Do not copy them. Useful additions: online/offline, an error code, "changed at the unit".
- "Changed at the unit" means different from what we sent last. Do not fire on the first reading after a start.
- Outdoor temperature: with the weather app present the apps show that one.

## Pools
- Proxy `pool`. Declare `temp_min` and `temp_max`, `pool_pumpmodes`; send all states once in `OnDriverLateInit`, and answer `GET_CONNECTED_STATE`.
- States: `SCALE_CHANGED`, `HASPOOL_CHANGED`, `AIR_TEMP_CHANGED`, `POOL_TEMP_CHANGED`, `POOL_SETPOINT_CHANGED`, `POOL_HEATMODE_CHANGED`, `PUMP_MODE_CHANGED`, `ONLINE_CHANGED`, `NUM_AUXS`.
- Extra circuits (lights, waterfall): `provides_aux_list` True, answer the request `GET_AUX_LIST`, handle `SET_AUX_MODE`, report `AUXMODE_CHANGED` as one XML parameter.
- One pool driver stayed missing in the room's lists until `<combo>` and the `name` on the proxy were taken out and `<controlmethod>ip</controlmethod>` was added.
