//! A small made-up house, and the ops on it without a controller: for tests here and of the screens.
use std::sync::Arc;

use c4_ctx::{AreaResult, Args, Items, Value, json};
use c4_ctx::c4_core::Response;
use c4_ctx::c4_core::decode::{self, Variable};
#[cfg(test)]
use c4_ctx::c4_core::xml::Element;

use crate::actions::{AgentData, Declared, Proj};
use crate::model::Names;
use crate::script::{Line, Script};

fn item(id: i64, ty: i64, name: &str, file: &str, data: &str, inside: &str) -> String {
    format!("<item><id>{id}</id><type>{ty}</type><name>{name}</name><itemdata><config_data_file>{file}</config_data_file></itemdata>{data}<subitems>{inside}</subitems></item>")
}
fn decl(list: &str, one: &str, rows: &[(&str, &str)]) -> String {
    format!("<{list}>{}</{list}>", rows.iter().enumerate().map(|(i, (n, d))| format!("<{one}><id>{}</id><name>{n}</name><description>{d}</description></{one}>", i + 1)).collect::<String>())
}
fn light(id: i64, name: &str) -> String {
    let d = format!(
        "<devicedata><control>light_v2</control>{}{}</devicedata>",
        decl("commands", "command", &[("ON", "Turn on the NAME"), ("OFF", "Turn off the NAME"), ("TOGGLE", "Toggle the NAME"), ("SET_BRIGHTNESS_TARGET", "WHAT the NAME brightness to VALUE% TIME_STRING"), ("SET_COLOR_TARGET", "WHAT the NAME color to COLOR TIME_STRING")]),
        decl("conditionals", "conditional", &[("LOAD_ON", "NAME is on"), ("LOAD_OFF", "NAME is off"), ("IS_BRIGHTNESS_CURRENT", "NAME current brightness is LOGIC VALUE%")])
    );
    item(id, 6, name, "dimmer.c4i", "", &item(id + 1, 7, name, "light_v2.c4i", &d, ""))
}
pub(crate) fn var(device: i64, id: i64, name: &str, ty: i64, readonly: bool) -> Variable {
    Variable { device_id: device, variable_id: id, name: name.into(), var_type: ty, readonly, hidden: false, description: String::new(), value: "0".into() }
}
/// `shift` moves the ids: the same house in another project.
pub(crate) fn house(shift: i64) -> Proj {
    let s = shift;
    let lock = format!("<devicedata>{}{}</devicedata>", decl("commands", "command", &[("LOCK", "Lock the NAME"), ("UNLOCK", "Unlock the NAME")]), decl("conditionals", "conditional", &[("IS_LOCKED", "NAME is locked")]));
    let siren = "<devicedata><config><commands><command><name>Say</name><description>Say PARAM1 at PARAM2</description><params><param><name>Text</name><type>STRING</type></param><param><name>Volume</name><type>RANGED_INTEGER</type><minimum>0</minimum><maximum>10</maximum></param></params></command></commands></config></devicedata>";
    let rooms = item(10 + s, 8, "Kitchen", "roomdevice.c4i", "", &(light(20 + s, "Lights") + &light(30 + s, "Sink Light")))
        + &item(11 + s, 8, "Hall", "roomdevice.c4i", "", &(light(40 + s, "Lights") + &item(50 + s, 6, "Front Door", "lock.c4i", &lock, "") + &item(60 + s, 6, "Speaker", "speaker.c4z", siren, "")));
    let agents = [(70, "Timers", "control4_agent_timer.c4i"), (71, "Scheduler", "control4_agent_scheduler.c4i"), (72, "Macros", "control4_agent_macros.c4i"), (73, "Advanced Lighting", "control4_agent_adv_lighting.c4i"), (74, "Push Notification", "control4_agent_notification.c4i")].map(|(i, n, f)| item(i + s, 9, n, f, "", "")).concat();
    let vars = vec![var(100_001, 324 + s, "Away", 4, false), var(100_001, 325 + s, "Counter", 2, false), var(100_001, 326 + s, "Limit", 2, false), var(100_001, 327 + s, "Last Door", 1, false), var(100_001, 328 + s, "Outside", 3, false), var(21 + s, 1000, "LIGHT_LEVEL", 2, true)];
    proj(&(rooms + &agents), vars, AgentData { scenes: vec![(3 + s, "Evening".into())], timers: vec![(5 + s, "Hall Timer".into())], schedules: vec![], macros: vec![(2 + s, "Goodnight".into())], pushes: vec![(9 + s, "Door Open".into())], announcements: vec![], ..AgentData::default() })
}
/// A radio whose driver lets one browse for its stations, as the pretend radio in `tests/pretend_radio` does.
#[cfg(test)]
pub(crate) fn radio() -> Proj {
    let station = "<param><name>Station</name><type>CUSTOM_SELECT:PickStation</type><search><filters><filter name=\"name\">By name</filter><filter>By kind of music</filter></filters></search></param>";
    let said = format!("<devicedata><control>lua_gen</control><config><commands><command><name>Play a Station Quietly</name><description>Play PARAM1 on NAME at volume PARAM2</description><params>{station}<param><name>Volume</name><type>RANGED_INTEGER</type><minimum>0</minimum><maximum>100</maximum></param></params></command><command><name>Play a Mood</name><description>Play the mood PARAM1 on NAME</description><params><param><name>Mood</name><type>CUSTOM_SELECT:PickMood</type></param></params></command></commands></config></devicedata>");
    proj(&item(10, 8, "Den", "roomdevice.c4i", "", &item(60, 6, "Radio", "pretend_radio.c4z", &said, "")), vec![], AgentData::default())
}
fn proj(inside: &str, vars: Vec<Variable>, agents: AgentData) -> Proj {
    let response = Response::parse(format!("<c4soap><systemitems>{}</systemitems></c4soap>", item(1, 1, "Test House", "", "", inside))).unwrap();
    let items = Arc::new(Items { flat: decode::items_flat(&response.root), tree: decode::item_tree(&response.root), fetched_at: std::time::SystemTime::now(), response });
    let names = Names::new(&items, &vars, &agents.scenes);
    let decl = Arc::new(Declared::from_items(&items.response.root));
    Proj { items, decl, vars: Arc::new(vars), agents: Arc::new(agents), code: Arc::new(vec![]), names, setups: Default::default(), media: Default::default(), media_at: 0, volumes: Default::default() }
}

// `can`: its abilities, each a yes or `name=value`. `plugs`: `number name`, by number as Control4 counts them: 1000 picture in, 2000 picture out, 3000 sound in, 4000 sound out.
#[cfg(test)]
fn connections(plugs: &[&str]) -> String {
    plugs.iter().map(|p| { let (n, name) = p.split_once(' ').unwrap(); format!("<connection><id>{n}</id><connectionname>{name}</connectionname><type>{}</type><consumer>{}</consumer></connection>", if n < "3000" { 5 } else { 6 }, matches!(&n[..1], "1" | "3")) }).collect()
}
#[cfg(test)]
fn device(id: i64, name: &str, control: &str, can: &str, plugs: &[&str], said: &str) -> String {
    let can: String = can.split_whitespace().map(|c| c.split_once('=').unwrap_or((c, "True"))).map(|(n, v)| format!("<{n}>{}</{n}>", v.replace('_', " "))).collect();
    let plugs = connections(plugs);
    let d = format!("<devicedata><control>{control}</control><capabilities>{can}<surround_modes><surround_mode><id>1</id><name>Stereo</name></surround_mode><surround_mode><id>2</id><name>Movie</name></surround_mode></surround_modes></capabilities><connections>{plugs}</connections>{said}</devicedata>");
    item(id, 6, name, "device.c4z", "", &item(id + 1, 7, name, &format!("{control}.c4i"), &d, ""))
}
/// One of every other kind of device, each with all a device of its kind can do. The part has the next number.
#[cfg(test)]
pub(crate) fn devices() -> Proj {
    const SOUND: &str = "has_discrete_volume_control has_up_down_volume_control has_discrete_mute_control has_toggle_mute_control has_discrete_bass_control has_up_down_bass_control has_discrete_treble_control has_up_down_treble_control has_discrete_balance_control has_up_down_balance_control has_discrete_loudness_control has_toggle_loudness_control has_discrete_input_select has_toad_input_select ";
    let with = |more: &str| format!("{SOUND}{more}");
    let tv = decl("events", "event", &[("", "when NAME turns on"), ("", "when NAME turns off"), ("", ""), ("", ""), ("", "when NAME volume changes")]);
    let plugs = ["1000 HDMI 1", "3000 HDMI 1", "3001 Phono", "2000 HDMI Out", "4000 Speakers", "4001 Patio"];
    let own = |kind: &str, name: &str, said: &str, more: &str| format!("<conditional><id>1</id><name>{name}</name><type>{kind}</type><condition_statement>{name}</condition_statement><description>{said}</description>{more}</conditional>");
    let own = [
        own("SIMPLE", "Somebody at the Door", "somebody is at NAME", ""), own("BOOL", "Door", "NAME door is STRING", "<true_text>open</true_text><false_text>closed</false_text>"),
        own("NUMBER", "Water Level", "NAME water level LOGIC INTEGER", "<minimum>0</minimum><maximum>50</maximum>"), own("STRING", "Title", "NAME title LOGIC STRING", ""),
        own("LIST", "Picture", "NAME picture LOGIC STRING", "<items><item>Movie</item><item>Sports</item></items>"), own("LIST", "Color", "NAME color LOGIC STRING", "<list_items>Red, Green</list_items>"),
        own("ROOM", "Follows", "NAME follows LOGIC ROOM", ""), own("DEVICE", "Plays On", "NAME plays on LOGIC DEVICE", ""),
    ].concat();
    let own = item(48, 6, "Robot", "robot.c4z", &format!("<devicedata><config><conditionals>{own}</conditionals></config></devicedata>"), "");
    let all = [
        own,
        device(20, "Shade", "blind", "can_stop has_level level_discrete_control level_closed=0 level_open=100", &[], ""),
        device(22, "TV", "tv", &with("has_discrete_channel_select has_channel_up_down"), &["1000 HDMI 1", "1001 HDMI 2"], &tv),
        device(24, "Receiver", "receiver", &with("has_discrete_surround_mode_select has_toad_surround_mode_select"), &plugs, ""),
        device(26, "Small Receiver", "receiver", &with(""), &plugs[..5], ""),
        device(28, "Switch", "avswitch", &with("has_max_vol_control has_mono_sum_control has_audio_mode_control has_eq_preset_control has_audio_signal_sense has_video_signal_sense audio_consumer_count=2 video_consumer_count=1"), &plugs, ""),
        device(30, "Amplifier", "avswitch", &with("audio_consumer_count=1 use_db_tone_values use_tone_min_value=-12 use_tone_max_value=12"), &["3000 Music", "4000 Speakers"], ""),
        device(32, "Cable Box", "satellite", "", &[], ""),
        device(34, "Old Recorder", "vcr", "has_discrete_channel_select has_channel_up_down has_discrete_input_select", &["1000 Line In"], ""),
        device(36, "Changer", "discchanger", "has_direct_disk_access has_direct_track_access", &[], ""),
        device(38, "Disc Player", "dvd", "has_direct_track_access", &[], ""),
        device(40, "CD Player", "cd", "has_direct_track_access", &[], ""),
        device(42, "Movie Player", "media_player", "", &[], ""),
        device(44, "Radio", "tuner", "has_discrete_input_select has_toad_input_select has_discrete_preset has_preset_up_down preset_count=5", &["3000 AM"], ""),
        device(46, "Satellite Radio", "tunerXM", "", &[], ""),
        device(50, "Color Light", "light_v2", "on_off set_level ramp_level has_leds brightness_on_mode_preset brightness_on_mode_previous color_on_mode_preset color_on_mode_previous color_on_mode_fade", &[], &LIGHT_V2()),
        device(52, "Old Light", "light", "on_off set_level ramp_level double_button has_press_events has_release_events has_double_led double_tap_top", &[], &(decl("commands", "command", &[
            ("ON", "Turn On the NAME"), ("OFF", "Turn Off the NAME"), ("SET_LEVEL", "Set Level on the NAME to INTEGER"), ("RAMP_TO_LEVEL", "Ramp to Level INTEGER on the NAME over TIME STRING"), ("TOGGLE", "Toggle the NAME"),
            ("SET_ALL_LED", "Set all LEDs on the NAME to STRING"), ("SET_TOP_LED_ON", "Set top LED on the NAME to STRING when on"), ("PUSH_TOP_BUTTON", "Press the top button on the NAME"),
        ]) + &decl("conditionals", "conditional", &[("ON", "NAME is on"), ("OFF", "NAME is off"), ("LEVEL", "NAME level is INTEGER")]))),
        device(54, "Switch Light", "light_v2", "on_off dimmer=False has_button_events=False hide_proxy_conditionals_loops", &[], &LIGHT_V2()),
    ];
    // What the color light says itself: its abilities, its colors, its presets and its buttons.
    let xml = |t: &str| Element::parse(t).unwrap();
    let kept = "<state_values><value name=\"c4type::Light Level::preset::Light Levelpresets\">{\"Movie\":{\"id\":1000,\"level\":35.0},\"Off\":{\"id\":2},\"On\":{\"id\":1},\"Previous On\":{\"id\":10}}</value></state_values>";
    let state = "<State><BUTTON_LIST_INFO><BUTTON_INFO><NAME>Top</NAME><BUTTON_ID>0</BUTTON_ID></BUTTON_INFO><BUTTON_INFO><NAME>Bottom</NAME><BUTTON_ID>1</BUTTON_ID></BUTTON_INFO></BUTTON_LIST_INFO></State>";
    let all = all.concat().replace("<id>51</id>", &format!("<id>51</id>{kept}<state>{}</state>", c4_ctx::c4_core::xml::esc(state)));
    let vars = vec![var(100_001, 401, "Level", 2, false), var(100_001, 402, "Mood", 15, false)];
    let mut p = proj(&item(10, 8, "Media Room", "roomdevice.c4i", "", &all), vars, AgentData::default());
    p.setups = Arc::new([(51, (xml("<DynamicCapabilities><dimmer>True</dimmer><supports_target>True</supports_target><supports_brightness_stop>True</supports_brightness_stop><supports_color>True</supports_color><supports_color_correlated_temperature>True</supports_color_correlated_temperature><supports_color_stop>True</supports_color_stop><color_correlated_temperature_min>2000</color_correlated_temperature_min><color_correlated_temperature_max>6500</color_correlated_temperature_max></DynamicCapabilities>"),
        xml("<colors color_trace_tolerance=\"1\"><color name=\"On Color\" id=\"1\" origin=\"1\"/><color name=\"Previous On\" id=\"10\" origin=\"1\"/><color name=\"Sunset\" id=\"1000\" origin=\"1\"/><color name=\"Sunset\" id=\"1000\" origin=\"2\"/></colors>")))].into());
    p
}
/// The rest: old and new keypads, comfort, alarm, screens, intercoms, cameras, pools, players, what stands behind the parts, and the agents with something in their lists.
#[cfg(test)]
pub(crate) fn others() -> Proj {
    let xml = |t: &str| Element::parse(t).unwrap();
    let keys = |names: &[&str], follow: &str| format!("<state>{}</state>", c4_ctx::c4_core::xml::esc(&format!("<State>{}<UP_DOWN_BEHAVIOR>{follow}</UP_DOWN_BEHAVIOR></State>", names.iter().enumerate().map(|(i, n)| format!("<KEYPAD_BUTTON_INFO><BUTTON_ID>{i}</BUTTON_ID><NAME>{n}</NAME></KEYPAD_BUTTON_INFO>")).collect::<String>())));
    let press = &("<events>".to_string() + &["released", "pushed", "single tapped", "double tapped", "triple tapped"].iter().enumerate().map(|(i, how)| format!("<event><id>{i}</id><description>When NAME BTN_ID button is {how}</description></event>")).collect::<String>() + "</events>");
    let own_events = "<config><events><event><id>5</id><name>Knock</name><description>When somebody knocks on NAME</description></event></events></config>";
    let prm = |n: &str, ty: &str, more: &str| format!("<param><name>{n}</name><type>{ty}</type>{more}</param>");
    let choose = [
        ("Follow", "Follow PARAM1 with NAME", prm("Lamp", "DEVICE_SELECTOR", "<items><item>light_v2.c4i</item><item>lock.c4i</item></items>")), ("Group", "Group PARAM1", prm("Rooms", "DEVICE_SELECTOR", "<multiselect>true</multiselect><items><item>roomdevice.c4i</item></items>")),
        ("Watch", "NAME watches PARAM1", prm("Variable", "VARIABLE_SELECTOR", "<variabletype>number</variabletype>")), ("Paint", "Paint NAME PARAM1", prm("Color", "COLOR_SELECTOR", "")),
    ].map(|(n, d, p)| format!("<command><name>{n}</name><description>{d}</description><params>{p}</params></command>")).concat();
    let hardware = |id: i64, name: &str, control: &str, can: &str, more: &str| item(id, 6, name, &format!("{control}.c4i"), &format!("<devicedata><control>{control}</control><capabilities>{}</capabilities>{more}</devicedata>", can.split_whitespace().map(|c| c.split_once('=').unwrap_or((c, "True"))).map(|(n, v)| format!("<{n}>{v}</{n}>")).collect::<String>()), "");
    let wires = |l: &[&str]| format!("<connections>{}</connections>", connections(l));
    let all = [
        device(100, "Old Keypad", "control4_keypad", "button_count=3", &[], ""), device(102, "Keypad", "keypad_proxy", "has_leds leds_have_color push_release_support click_support multi_click_support", &[], press).replace("<id>103</id>", &format!("<id>103</id>{}", keys(&["Lights", "Music", "Up", "Down"], "1"))),
        device(104, "Blank Keypad", "keypad_proxy", "has_leds", &[], press), device(106, "Climate", "thermostatV2", "", &[], ""), device(108, "Blinds", "blindV2", "has_blinds can_stop_blinds can_designate_blinds_level blinds_preset_count=3 has_louvers can_stop_louvers can_designate_louvers_level louvers_preset_count=2", &[], ""),
        device(110, "Fan", "fan", "speed_names=Low,Medium,High can_set_preset can_reverse", &[], ""), device(112, "Lock", "lock", "", &[], ""), device(114, "Door Contact", "control4_contactsingle", "", &[], ""), device(116, "Relay", "control4_relaysingle", "", &[], ""),
        device(118, "Alarm", "security", "ui_version=2 arm_states=Home,Away,Night has_fire has_medical has_police has_panic functions=Chime,Bypass", &[], ""), device(120, "Old Alarm", "security", "ui_version=1 buttons=1", &[], "").replace("<buttons>1</buttons>", "<button_list><keypad><button><id>1</id><button_text>1</button_text></button></keypad></button_list>"),
        device(122, "Panel", "securitypanel", "", &[], ""), device(124, "Screen", "uidevice", "", &[], ""), device(126, "Glass Edge", "uidevice_glassedge", "", &[], ""), device(128, "Kitchen Intercom", "intercom", "", &[], ""), device(130, "Hall Intercom", "intercom", "", &[], ""),
        device(132, "Yard Camera", "camera", "has_pan has_tilt has_zoom has_home number_presets=4", &[], ""), device(134, "Pool", "pool", "", &[], ""), device(136, "Music", "media", "has_play has_pause has_stop has_skip_fwd has_skip_rev has_scan_fwd has_scan_rev has_shuffle has_repeat shuffle_modes=Off,On repeat_modes=Off,One,All", &[], ""),
        device(138, "Dock", "ipod", "", &[], ""), device(140, "Remote Button", "uibutton", "", &[], ""), device(142, "Streamer", "media_player", "buttons=1", &[], "").replace("<buttons>1</buttons>", "<buttons><button><id>PARTY</id><name>Party Time</name><command>PARTY_TIME</command></button><button><type>ROOM</type><name>Room</name><command>ROOM_ONE</command></button></buttons>"),
        device(146, "Pool House Climate", "thermostatV2", "", &[], ""), device(144, "Front Door", "doorstation", "", &[], "").replace(&format!("<name>Front Door</name><itemdata><config_data_file>device.c4z</config_data_file></itemdata>"), "<name>Front Door</name><itemdata><config_data_file>device.c4z</config_data_file></itemdata><devicedata><model>C4-DSC-EN</model></devicedata>"),
        hardware(150, "Dimmer", "control4_lights_gen3", "has_load=True", ""), hardware(151, "Two Loads", "control4_lights_gen3_dualload", "", ""), hardware(152, "Split Dimmer", "control4_lights_gen3_split_light", "", ""), hardware(153, "Fan Control", "fan_speed_controller", "", ""), hardware(154, "Wired Keypad", "control4_wired_keypad", "", ""),
        hardware(155, "Contacts", "control4_dry_contact", "", ""), hardware(156, "Infrared", "av_gen", "", ""), hardware(157, "Shade Motor", "blind_mechoshade_zigbee", "", ""), hardware(158, "Small Keypad", "puck_keypad", "button_count=6", ""), hardware(159, "Small Dimmer", "puck_light", "hide_proxy_events hide_proxy_commands", ""), hardware(160, "Motion", "cardaccess_wirelesscontact", "is_pir", ""),
        hardware(161, "Web Camera", "camera_ip_http", "", ""), hardware(162, "Remote", "control4_remote_gen", "", ""), hardware(163, "Digital Media", "control4_digitalaudio", "", ""), hardware(164, "Chooser", "lua_gen", "", &format!("<config><commands>{choose}</commands></config>")), hardware(165, "Bell", "lua_gen", "", own_events),
        hardware(170, "Stream Amp", "control4_sa1", "audio_sense_count=2 audio_sense_names=Analog,Digital ryff_director", &wires(&["3000 Stereo In", "3001 Coax In", "3002 Optical In", "3003 Client", "4000 Stereo Out", "4072 HDMI"])),
        hardware(171, "Zone Amp", "control4_eastrmpre4", "audio_sense_count=2 trigger_count=4 ryff_director", &wires(&["3000 Stereo In", "3001 Coax In", "4000 Den", "4001 Patio", "4002 Bath", "4003 Pool"]))
            .replace("<subitems></subitems>", &format!("<subitems>{}</subitems>", item(176, 7, "Zone Amp 4", "controller.c4i", "<devicedata><control>controller</control></devicedata>", ""))),
        hardware(172, "Sound Bar", "control4_esstrmsndbr3ch", "ryff_director", &wires(&["3000 Stereo In", "3002 Optical In", "4000 Stereo Out"])), hardware(173, "Triad One", "control4_trident1", "virtual_surround", &wires(&["3000 Stereo In", "4000 Stereo Out"])),
        hardware(174, "Controller", "control4_core5", "audio_sense_count=2 audio_sense_names=Analog,Digital", ""), hardware(175, "Music Box", "control4_network_mediastorage", "", ""),
    ].concat();
    const A: [(i64, &str, &str); 13] = [
        (70, "Timers", "timer"), (71, "Scheduler", "scheduler"), (72, "Macros", "macros"), (73, "Advanced Lighting", "adv_lighting"), (74, "Push Notification", "notification"), (75, "Announcements", "announcements"), (76, "Wake/Sleep", "wakeup_goodnight"),
        (77, "Email Notification", "emailnotification"), (78, "Media Scenes", "audioscenes"), (79, "Custom Buttons", "custombuttons"), (80, "Guest Services", "services"), (81, "Communication", "videointercom"), (82, "History", "history"),
    ];
    let agents = A.iter().chain(&[(83, "Backup", "backup"), (84, "Navigation", "navigation")]).map(|(i, n, f)| item(*i, 9, n, &format!("control4_agent_{f}.c4i"), "", "")).collect::<String>();
    let lists = [
        ("control4_agent_wakeup_goodnight.c4i", "<a><scene><id>4</id><roomid>10</roomid></scene></a>"), ("control4_agent_emailnotification.c4i", "<a><template><templateid>2</templateid><name>Door</name><email><to>name@example.com</to><subject>Door</subject><body>Open</body></email></template></a>"),
        ("control4_agent_audioscenes.c4i", "<a><scene><sceneid>6</sceneid><name>Party</name><rooms><room><deviceid>10</deviceid></room></rooms></scene></a>"), ("control4_agent_custombuttons.c4i", "<a><screen><name>Extras</name><roomid>0</roomid><button><id>40</id><name>Gate</name></button></screen></a>"),
        ("control4_agent_services.c4i", "<a><guest_service><id>3</id><name>Towels</name><operarequest>12</operarequest></guest_service></a>"), ("control4_agent_videointercom.c4i", "<a><event><id>500001</id><name>Party</name></event></a>"),
        (crate::screens::WHO, "<calls><device_props><deviceId>129</deviceId><displayName>Media Room`Kitchen</displayName></device_props><device_props><deviceId>131</deviceId><displayName>Media Room`Hall</displayName></device_props><exdevice><deviceId>101001</deviceId><callerId>Gate</callerId><sipAOR>gate</sipAOR><isDoorStation>true</isDoorStation><useCustomButton1>true</useCustomButton1><customButton1Label>Open</customButton1Label></exdevice><exdevice><deviceId>101002</deviceId><callerId>Phone</callerId><isMobileUser>true</isMobileUser></exdevice><group><groupId>7</groupId><name>Everybody</name></group></calls>"),
    ].map(|(f, l)| (f, xml(l))).into();
    let one = |i: i64, n: &str| vec![(i, n.to_string())];
    let data = AgentData { scenes: one(3, "Evening"), timers: one(5, "Hall Timer"), macros: one(2, "Goodnight"), pushes: one(9, "Door Open"), announcements: one(8, "Dinner"), schedules: one(1, "Sunset"), lists, silent: vec![], ..Default::default() };
    let vars = vec![var(100_001, 401, "Level", 2, false), var(100_001, 403, "Words", 1, false)];
    let mut p = proj(&(item(10, 8, "Media Room", "roomdevice.c4i", "", &all) + &agents), vars, data);
    let on = |l: &str| l.split(' ').map(|n| format!("<{n}>true</{n}>")).collect::<String>();
    let said = |id: i64, a: String, b: &str| (id, (xml(&format!("<a>{a}</a>")), xml(&format!("<a>{b}</a>"))));
    let sounds = |id: i64, own: &str, more: &str| (id, (crate::controllers::sounds(&format!("<a><eqPreset><name>Flat</name><type>default</type></eqPreset><eqPreset><name>Rock</name><type>default</type></eqPreset><eqPreset><name>Ceiling</name><type>c4i</type></eqPreset>{own}</a><b>{more}</b>")).unwrap(), Element::default()));
    let named = |l: &str| format!("<customEqNames>{l}</customEqNames>");
    p.setups = Arc::new([
        sounds(170, "<customEq>[{\"name\":\"Tom, his\"},{\"name\":\"Custom 2\"},{\"name\":\"Custom 3\"},{\"name\":\"Custom 4\"},{\"name\":\"Custom 5\"}]</customEq>", ""),
        sounds(171, &(named("Custom 1,Custom 2,Custom 3,Custom 4,Custom 5") + &named("Soft,Custom 2,Custom 3,Custom 4,Custom 5")), ""), sounds(172, "", "<dolbyModeStrings>direct,stereo35channel,movie</dolbyModeStrings>"), sounds(173, "", ""),
        said(10, "<source><id>103</id></source>".into(), "<source><id>143</id></source>"),
        said(107, on("can_heat can_cool has_vacation_mode can_lock_buttons can_lock_screen can_change_scale has_humidity can_humidify can_dehumidify has_outdoor_temperature") + "<hvac_modes>Off,Heat,Cool,Auto</hvac_modes><fan_modes>Auto,On</fan_modes><hold_modes>Off,Permanent</hold_modes><hvac_states>Off,Heat</hvac_states><fan_states>On,Off</fan_states><humidity_modes>Off,Dry</humidity_modes><humidity_states>Off,Drying</humidity_states><lock_screen_modes>Unlocked,Locked</lock_screen_modes><preset_names>Home,Away</preset_names><setpoint_heat_min_f>40</setpoint_heat_min_f><setpoint_heat_max_f>90</setpoint_heat_max_f><setpoint_heat_resolution_f>1</setpoint_heat_resolution_f>", "<scale>FAHRENHEIT</scale><setpoint_heat_f>68</setpoint_heat_f>"),
        said(147, on("can_heat can_cool has_single_setpoint") + "<setpoint_single_min_c>5</setpoint_single_min_c><setpoint_single_max_c>35</setpoint_single_max_c><setpoint_single_resolution_c>0.5</setpoint_single_resolution_c>", "<scale>CELSIUS</scale><setpoint_single_c>21.5</setpoint_single_c>"),
        said(125, on("has_backlight has_uiconfiguration_settings has_screensaver_legacy has_dnd_wake_on_voice") + "<all_sensors><sensor><SensorID>1</SensorID><SensorName>Motion</SensorName><StartEventID>2</StartEventID><EndEventID>3</EndEventID></sensor></all_sensors>", "<bookmark><bookmark_id>1</bookmark_id><bookmark_name>Home</bookmark_name></bookmark>"),
        said(127, on("has_proximity_sensor") + "<proxy_configures_screensaver>false</proxy_configures_screensaver>", ""), said(129, on("hasButtons"), ""), said(131, on("isDoorStation"), ""), said(133, on("has_pan has_pan_scan has_tilt has_tilt_scan has_zoom has_home has_dynamic_presets"), "<preset><id>4</id><name>R2F0ZQ==</name></preset>"),
        said(135, "<temp_min>40</temp_min><temp_max>106</temp_max><pool_pumpmodes>Off,Low,High</pool_pumpmodes><spa_pumpmodes>Off,On</spa_pumpmodes><pool_heat_modes><mode><id>1</id><text>Heater</text></mode></pool_heat_modes><spa_heat_modes><mode><id>1</id><text>Heater</text></mode></spa_heat_modes><aux_types><aux_type><name>Light</name><type>LIST</type><items>Red,Blue</items></aux_type></aux_types>".into(), "<items><item><id>1</id><type>Light</type><item_text>Lamp</item_text></item><item><id>2</id><type>Pump</type><item_text>Fountain</item_text></item></items>"),
        said(156, "<irsection><ircodes><ircode><id>1</id><name>Power</name></ircode></ircodes><ircodemacros><ircodemacro><name>Movie</name></ircodemacro></ircodemacros></irsection>".into(), ""), said(165, "<event><id>5</id><name>Knock</name><description>When somebody knocks on NAME</description></event><event><id>77</id><name>Made</name><description>When NAME was made later</description></event>".into(), ""),
    ].into());
    p
}
/// The words of `light_v2.c4i`, 4.3.0.
#[cfg(test)]
#[allow(non_snake_case)]
fn LIGHT_V2() -> String {
    decl("commands", "command", &[
        ("ON", "Turn on the NAME"), ("OFF", "Turn off the NAME"), ("SET_LEVEL", "Set Level on the NAME to INTEGER"), ("RAMP_TO_LEVEL", "Ramp to Level INTEGER on the NAME over TIME STRING"), ("TOGGLE", "Toggle the NAME"), ("SET_ALL_LED", "Set all LEDs on the NAME to COLOR"),
        ("SET_BUTTON_ON_COLOR", "Set BTN_NAME LED on the NAME to COLOR when on"), ("CLICK_BUTTON", "Click the BTN_NAME button on the NAME"), ("RAMP_TO_PRESET", "Ramp to Preset Level on the NAME over TIME STRING"), ("SET_BRIGHTNESS_TARGET", "WHAT the brightness to VALUE on the NAME TIME_STRING"), ("SET_COLOR_TARGET", "WHAT the color COLOR on the NAME TIME_STRING"),
        ("SET_BRIGHTNESS_ON_MODE", "Set the Brightness On Mode to VALUE on the NAME"), ("SET_COLOR_ON_MODE", "Set the Color On Mode to VALUE on the NAME"), ("SET_BRIGHTNESS_STOP", "Stop Brightness transition on the NAME"), ("SET_COLOR_STOP", "Stop Color transition on the NAME"),
        ("SET_COLOR_TARGET_TO_VARIABLE", "WHAT Color Target on the NAME = VAR_DEVICE->VARIABLE TIME_STRING"), ("SET_BRIGHTNESS_TARGET_TO_VARIABLE", "WHAT the brightness on the NAME = VAR_DEVICE->VARIABLE TIME_STRING"),
    ]) + &decl("conditionals", "conditional", &[
        ("LOAD_ON", "NAME is on"), ("LOAD_OFF", "NAME is off"), ("IS_BRIGHTNESS_CURRENT", "NAME current brightness LOGIC VALUE TYPE"), ("IS_BRIGHTNESS_TARGET", "NAME brightness target LOGIC VALUE TYPE"), ("BUTTON_PRESSED", "NAME BTN_NAME is pressed"),
        ("IS_COLOR_CURRENT", "NAME current color is COLOR"), ("IS_COLOR_TARGET", "NAME color target is COLOR"), ("IS_BRIGHTNESS_ON_MODE", "NAME brightness on mode is MODE"), ("IS_COLOR_ON_MODE", "NAME color on mode is MODE"),
    ]) + "<events>" + &[(5000, "When NAME level changes"), (1, "When NAME BTN_NAME button is released"), (2, "When NAME BTN_NAME button is pushed"), (3, "When NAME BTN_NAME button is single tapped"), (100, "When NAME turns on"), (3001, "When NAME brightness starts to change"), (4001, "When NAME color starts to change")]
        .map(|(i, d)| format!("<event><id>{i}</id><description>{d}</description></event>")).concat() + "</events>"
}

/// The house with its scripts. It answers the ops as the controller would.
pub struct Sample { p: Proj, next: i64 }
impl Default for Sample { fn default() -> Self { Sample { p: house(0), next: 1 } } }
impl Sample {
    fn lines(&self, at: (i64, i64)) -> Vec<Line> { self.p.code.iter().find(|e| (e.device_id, e.event_id) == at).map(|e| e.steps.clone()).unwrap_or_default() }
    pub fn run(&mut self, op: &str, args: &Value) -> AreaResult {
        let a = Args::new(args.clone());
        let at = || -> AreaResult<(i64, i64)> { Ok((a.i64("device")?, a.i64("event")?)) };
        let p = &self.p;
        match op {
            "tree" => Ok(crate::tree_json(p)),
            "replace_list" => { let t = at()?; let v = a.opt_i64("find_variable")?; Ok(crate::edit::replace_list(p, &self.lines(t), a.opt_i64("find")?.map(|f| (f, v)))) }
            "events" => crate::events_json(p, a.i64("id")?, a.opt_i64("variable")?),
            "actions" => crate::actions_json(p, a.i64("id")?, a.opt_i64("variable")?),
            "script" => { let t = at()?; let l = self.lines(t); let mut v = crate::script_json(p, t.0, t.1, &l); if l.is_empty() && !crate::actions::is_there(p, t.0, t.1) { v["gone"] = json!(true) } Ok(v) }
            "suggest" => Ok(crate::suggest::here(p, a.str("text")?, 12, a.get("device").and_then(Value::as_i64).zip(a.get("event").and_then(Value::as_i64)).map(|(d, e)| crate::suggest::Around::of(p, d, e)).as_ref())),
            "export" => crate::paste::given(p, "sample", self.lines(at()?), if a.has("steps") { Some(a.list_i64("steps")?) } else { None }),
            "check_paste" => crate::paste::look(p, "sample", &a),
            "history" => { let l = self.lines(at()?); let s = crate::script_json(p, a.i64("device")?, a.i64("event")?, &l); Ok(json!({ "mark": s["mark"], "versions": [{ "at": 1_798_000_000_000u64, "what": "delete 2 lines", "mark": s["mark"], "now": true, "step_count": s["step_count"], "text": s["text"], "script": s["lines"] }, { "at": 1_797_990_000_000u64, "what": "as it was before the first change here", "mark": "old", "now": false, "step_count": 1, "text": "Turn on the Kitchen->Lights", "script": [] }] })) }
            "execute" | "run_steps" => Ok(json!({ "sent": true, "tests": self.lines(at()?).iter().any(|l| l.kind == 2) })),
            _ => {
                let t = at()?;
                let old = self.lines(t);
                if a.opt_str("expect")?.is_some_and(|e| e != crate::script::print(&old)) { return Err(c4_ctx::AreaError::conflict("Somebody else changed this script in the meantime, so nothing was done. Look at it as it is now and try again.")) }
                let extra = match op { "paste" => crate::paste::ready(p, "sample", &a)?, "copy_steps" => crate::edit::picked(&self.lines((a.i64("from_device")?, a.i64("from_event")?)), &a.list_i64("steps")?)?, _ => vec![] };
                let mut now = old.clone();
                let what = crate::edit::work(p, &mut now, op, &a, extra)?;
                crate::script::sound(&now)?;
                let mut added = vec![];
                fn number(l: &mut [Line], next: &mut i64, added: &mut Vec<i64>, inside: bool) { for l in l { let new = l.id == 0; if new { *next += 1; l.id = *next; if !inside { added.push(l.id) } } number(&mut l.steps, next, added, inside || new) } }
                number(&mut now, &mut self.next, &mut added, false);
                let added = crate::edit::asked(&a, &now, added);
                let out = crate::edit::answer(p, t, &old, &crate::script::Applied { now: now.clone(), added }, &what);
                let mut code = (*self.p.code).clone();
                code.retain(|e| (e.device_id, e.event_id) != t);
                code.push(Script { device_id: t.0, event_id: t.1, steps: now, off: false });
                self.p.code = Arc::new(code);
                Ok(out)
            }
        }
    }
}
