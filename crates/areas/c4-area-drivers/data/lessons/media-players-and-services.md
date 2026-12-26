# media-players-and-services
Read this when you make a TV, receiver, amplifier, matrix, player, streaming app button, or music service.

## Who decides
- Director works out the path from the connections and sends each device its input and power commands. The driver obeys and confirms. A state you report unasked does not change which source a room has selected.
- A device that never gets commands has no complete path of connections to the room.

## Connections
- Same last three digits belong together: 1001 video in, 2001 video out, 3001 audio in, 4001 audio out. 7000 is the room end; it must be 7000 for the automatic link in a TV or receiver.
- Classes must match on both sides (`HDMI`, `STEREO`, `DIGITAL_COAX`...).
- `INPUT` and `OUTPUT` in commands are such numbers: `id % 1000` gives the jack.
- Take the inputs of the real device, and do not remove one later: links hang on the id.

## Which proxy
- `avswitch` (matrix; also the class for `amplifier`), `receiver`, `tv` (also projectors), `cable`, `satellite`, `tuner`, `dvd`, `media_player`, `media_service`. Readable drivers of the same kind show the capabilities.

## Commands and answers
| Comes | Answer |
|---|---|
| `ON`, `OFF` | `ON`, `OFF` |
| `SET_INPUT {INPUT, OUTPUT}` | `INPUT_OUTPUT_CHANGED {INPUT, OUTPUT}`; a tv `INPUT_CHANGED {INPUT}` |
| `SET_VOLUME_LEVEL {LEVEL, OUTPUT}` 0 to 100 | `VOLUME_LEVEL_CHANGED {LEVEL, OUTPUT}` |
| `MUTE_ON`, `MUTE_OFF`, `MUTE_TOGGLE` | `MUTE_CHANGED {MUTE="true", OUTPUT}` |
| `PULSE_VOL_UP`, `START_VOL_UP`, `STOP_VOL_UP` | the level that results |
| `PASSTHROUGH {PASSTHROUGH_COMMAND}` | none |
- Say in the capabilities what is discrete: `has_discrete_volume_control`, `has_discrete_mute_control`, `has_discrete_input_select`. `throttled_vol_ms_rate` 250 to 750 holds back a slider.
- Volume: turn 0 to 100 into the device's range, with a "Maximum Volume" setting.
- Keys come as one (`ENTER`) or as `START_`/`STOP_` or `END_` pairs. The iPhone app sends the bare one: act on it at once.
- `tParams` can be nil. Unknown command: print it in Debug, no error.
- `IS_AV_OUTPUT_TO_INPUT_VALID` is a question in `UIRequest`: answer the text `"True"` or `"False"`.
- `<transports><supported>` (3.2.3 and later) says which play buttons show. Tone and equaliser: `use_tone_min`/`_max`; the EQ page stays hidden until `HIDE_EQ_FROM_NAVS_CHANGED {OUTPUT, ENABLED=false}`.

## Power
- Prefer separate on and off. With a toggle only, read the real state first and do nothing if it is right already.
- After power on a TV hears nothing for some seconds: keep the newest input and app choice and send it when it answers. Not a list of all presses.
- A TV that is off is not a fault: do not flood it with connects, and show "Off or not reachable".
- Report a state once the device says so. Without feedback report what was sent, and say so in the documentation.
- A TV that opens its home screen by itself after an input change must not switch the room: ignore it for about 10 s after your own command.

## Buttons that start an app
- The app buttons of Control4 connect to a player by inputs 3101 to 3125 of class `RF_MINI_APP` on a hidden second `avswitch`, with hidden inside connections to the player.
- The app's id differs for each platform. Read it from the bound app driver's variables (`APP_NAME` and the one for the platform), and do not keep a fixed list only.
- The second proxy shows up as a source of its own. Hide it in every room: `C4:SendToDevice(roomId, "SET_DEVICE_HIDDEN_STATE", {PROXY_GROUP="ALL", DEVICE_ID=proxyId, IS_HIDDEN=true})`.
- `PASSTHROUGH` reaches a device only when it is in the room's path.

## Rooms
- `C4:SendToDevice(roomId, "SELECT_AUDIO_DEVICE", {deviceid=proxyId})`, `SELECT_VIDEO_DEVICE`, `ROOM_OFF`, `SET_VOLUME_LEVEL {LEVEL}`. The id is the proxy's, not the driver's.
- Room variables: 1000 selected device, 1001 audio device, 1002 video device, 1010 power, 1011 volume, 1018 muted, 1031 what plays.

## media_service
- Every request has `NAVID` and `SEQ`. Answer each exactly once, also a fault: `DATA_RECEIVED {NAVID, SEQ, DATA=xml}`, or `DATA=""` with `ERROR="text"`. No answer leaves a turning circle.
- Next page: `DATA = "<NextScreen>ScreenId</NextScreen>"`.
- Escape all texts for XML with `C4:XmlEscapeString`: a single `&` in a title makes the answer invalid.
- Push: `C4:SendToProxy(5001, "SEND_EVENT", {NAVID or ROOMS, NAME="ProgressChanged", EVTARGS=xml}, "COMMAND")`; also `QueueChanged`, `DashboardChanged`, `DriverNotification`.
- Playing now: `C4:SendToProxy(5001, "UPDATE_MEDIA_INFO", {TITLE=, ARTIST=, ALBUM=, GENRE=, IMAGEURL=C4:Base64Encode(url)}, "COMMAND", true)`. Names in capitals; small ones are ignored without a word. The picture address in base64, with a changing part so that a new picture shows.
- Only `media_service` gets the "now playing" card in the apps; `media_player` does not.
- A session ends only with the room's `ROOM_OFF`: clear the queue and stop asking then.
- Long lists: the types `DATA_OFFSET` and `DATA_COUNT` for the parameters of a DataCommand let the screen ask for one part at a time.
- Every request comes with `NAVID`, `SEQ`, `ROOMID` and `ARGS` as XML (`<arg name="x">value</arg>`).
- Start a session with the room's `SELECT_AUDIO_DEVICE`. Leave `ui_selects_device` False when the source plays its own sound, or the session shows "Off".
- Control4 does not stop the source a room switched away from: watch room variable 1000 and stop it yourself.

## Sound
- A driver has no way to play sound itself. It gives a stream address to the controller's audio, or steers a player. Streams with own headers are not possible through `SELECT_INTERNET_RADIO`.
- Seeking in a stream of the controller did nothing on 4.2 though it worked on 4.0.
- Before you plan "play on the maker's app", check that the app can still be steered: such interfaces get removed.
