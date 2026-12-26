# lights
Read this when you make a light, dimmer, colour light, keypad, fan, or a driver that works with Advanced Lighting scenes.

## Shape
- Proxy `light_v2`, connection 5001, class `LIGHT_V2`. Not the old `light`: it gets no Advanced Lighting and only `RAMP_TO_LEVEL` in scenes.
- The hardest proxy there is. Start from Control4's own public light template or a readable driver of the same kind, and learn the names there.
- For an on/off thing that only switches, a `RELAY` output is often the better choice (shades-locks-relays).

## Capabilities that decide much
- `dimmer`, `on_off`, `set_level`, `supports_target`. With `supports_target` the light gets `SET_BRIGHTNESS_TARGET`; without `dimmer` Director silently blocks that command.
- Scenes: one of `reduced_als_support` or `advanced_scene_support` must be True, or the light is not offered under "Add/Remove Loads". A light without them also crashed that window.
  - `reduced_als_support`: Director sends the levels itself. Right for most network lights.
  - `advanced_scene_support`: the light keeps the scenes itself and must handle `PUSH_SCENE`, `ACTIVATE_SCENE`, `RAMP_SCENE_UP`, `RAMP_SCENE_DOWN`, `STOP_SCENE_RAMP`.
- Hold to dim in a scene needs `click_rates` and `hold_rates` True with `hold_rate_min` 1000 and `hold_rate_max` 86400000. With `hold_rates` False the scene editor locks it to "Exclude".
- Colour: `supports_color`, `supports_color_correlated_temperature`, `color_correlated_temperature_min`/`_max`, `color_rate_min`/`_max`.
- The model is only known at run time? Send `DYNAMIC_CAPABILITIES_CHANGED` in `OnDriverLateInit` with the small-letter names, such as `{dimmer=true, supports_color=false}`.

## Commands to handle
- `SET_BRIGHTNESS_TARGET {LIGHT_BRIGHTNESS_TARGET=0..100, RATE=ms}` and `SET_BRIGHTNESS_STOP`.
- `SET_COLOR_TARGET {LIGHT_COLOR_TARGET_X, _Y, LIGHT_COLOR_TARGET_MODE (0 colour, 1 white), LIGHT_COLOR_TARGET_RATE}`.
- `ON`, `OFF`, `TOGGLE`, `SET_LEVEL {LEVEL}`, `RAMP_TO_LEVEL {LEVEL, TIME}`, `GET_CONNECTED_STATE`. Apps from 3.3.2 also know `DYNAMIC_ON` and `DYNAMIC_OFF`.
- `BUTTON_ACTION {BUTTON_ID 0 top, 1 bottom, 2 toggle; ACTION 1 press, 2 release after a click, 0 release after a hold}` for the buttons of the light itself.
- Button links: `DO_PUSH`, `DO_CLICK`, `DO_RELEASE` come on connections 300 (top), 301 (bottom), 302 (toggle). They carry no parameters. Push without a click within about 300 ms is a hold: start to dim, stop at release.
- The slider of the app sends about every 333 ms and once at the end. Drop what is outdated: only the newest target counts.

## What to report
- When a change starts: one `LIGHT_BRIGHTNESS_CHANGING` with target and rate: the screens move by themselves. At the end one `LIGHT_BRIGHTNESS_CHANGED`. Not a stream of levels.
- Colour likewise: `LIGHT_COLOR_CHANGING`, `LIGHT_COLOR_CHANGED` with `LIGHT_COLOR_CURRENT_X`, `_Y`, `LIGHT_COLOR_CURRENT_COLOR_MODE`.
- Off means level 0. Many devices keep their last level while off: report 0 all the same.
- `ONLINE_CHANGED {STATE=true}` in `OnDriverLateInit` and after every reconnect. Without it the control page in Composer stays grey.
- `MATCH_LED_STATE {STATE=1}` to the button links whenever on/off changes, and `BUTTON_COLORS {ON_COLOR, OFF_COLOR}` when `REQUEST_BUTTON_COLORS` asks. Colours are `"rrggbb"` without `#`.
- Keep rates and presets yourself when the proxy sends them (`UPDATE_BRIGHTNESS_RATE_DEFAULT` and others). Ask at start: `C4:SendUIRequest(proxyId, "GET_SETUP", {})`, with the id of the proxy, not of the driver.

## Colour
- A scene can set level 0 and a colour together. Some lamps switch on when they get a colour. Keep the colour and send it at the next on.
- Whites near the white line (about 0.012 in xy) are better sent as a colour temperature than as RGB.
- `C4:ColorXYtoCCT` rounds to 10 K. Scenes count a white as reached within about 110 K, so small differences do no harm.
- "Dim to warm" sends the same colour again and again: ignore changes under 0.005.
- Send a preset id back only with its origin (1 device, 2 Color agent): without it the notification was dropped (reported).

## Fades and groups
- Send a quick fade as one command with its time: lamps fade by themselves. For a long one, steps of at most 3 %, up to 10 a second, look smooth. Hold to dim always needs steps.
- A device takes fade times only up to a limit: split a longer one.
- Many lamps at once: one group or multicast command, not one after the other. Afterwards ask or repeat, since UDP loses packets. For copies of one driver let the leader send for all.

## Extra controls on the light's page
- `has_extras` True, then `EXTRAS_SETUP_CHANGED {XML="<extras_setup><extra><section label='Effect'><object type='list' id='fx' label='Effect' command='SET_FX' value='1'><list maxselections='1' minselections='1'><item text='None' value='1'/></list></object></section></extra></extras_setup>"}`.
- Types: list, slider, checkbox, switch, number (with min, max, resolution), button. The choice arrives as that command with `tParams.value`. Changes: `EXTRAS_STATE_CHANGED`.
- Also for thermostats. Cameras are listed in the guide but showed nothing (reported).

## Advanced Lighting from a driver
- The agent answers `C4:SendUIRequest(agentId, ...)`: `GET_SCENE_LIST`, `GET_SCENE {SCENE_ID}` (live), `ACTIVATE_SCENE {SCENE_ID}`. The copy in `GetProjectItems` can be many minutes old.
- Making scenes worked on 4.3: `NEW_SCENE {name}`, then the id from the list, `ADD_MEMBERS {SCENE_ID, members="<MEMBER_ID>320</MEMBER_ID>"}` with proxy ids, `EDIT_ELEMENT {SCENE_ID, MEMBER_ID, ELEMENT_ID=0, level_enabled="True", level=20}`. None of it is documented.
- Find the agent by its name in the project items: looking for its file name failed on 4.3.

## Keypads
- Proxy `keypad_proxy`, class `KEYPAD`. Capabilities `fully_customizable`, rows and columns. Buttons made at run time: `NEW_KEYPAD_BUTTON {BUTTON_ID, NAME, SLOTS=1, BINDING=true}`; the proxy makes the button links itself.
- Report presses with `KEYPAD_BUTTON_ACTION {BUTTON_ID, ACTION}`: 1 push, 0 release, 2 click, 3 double, 4 triple; or taps with `CLICK_COUNT {BUTTON_ID, COUNT}`.
- To act like a button for other drivers: a connection of class `BUTTON_LINK` that consumes, and send `DO_PUSH`, `DO_CLICK` on it.

## Fans
- Proxy `fan`: `discrete_levels`, `speed_names`; `SET_SPEED {SPEED}`, 0 is off; report `CURRENT_SPEED`. It stands under Lighting. Reverse shows only in programming.
