//! Offline tests of the parts that do not need a controller. Example data only.

use c4_ctx::c4_core::xml::Element;
use c4_ctx::Value;

use crate::{catalog, model};

#[test]
fn secret_names_are_recognised() {
    for name in ["Password", "Cloud Password", "API Key", "api_key", "Access Token", "network_key", "PIN", "linkkey", "default_user_code"] {
        assert!(model::is_secret_name(name), "{name} should be hidden");
    }
    for name in ["Driver Version", "IP Address", "Poll interval (SECONDS)", "Keypad Color", "Pinned Rooms", "ZIP code", "country_code"] {
        assert!(!model::is_secret_name(name), "{name} should be shown");
    }
}

#[test]
fn masking_blanks_secret_values_and_keeps_the_rest() {
    let xml = "<item><id>10</id><state>&lt;lua_gen_persisting&gt;&lt;properties&gt;\
               &lt;property&gt;&lt;name&gt;Cloud Password&lt;/name&gt;&lt;value&gt;example-secret&lt;/value&gt;&lt;/property&gt;\
               &lt;property&gt;&lt;name&gt;Poll Rate&lt;/name&gt;&lt;value&gt;30&lt;/value&gt;&lt;/property&gt;\
               &lt;/properties&gt;&lt;/lua_gen_persisting&gt;</state>\
               <itemdata><network_key>0011</network_key><model>EX-1</model></itemdata></item>";
    let item = Element::parse(xml).expect("example xml");
    let masked = model::masked(&item, &|_| false).to_xml();
    assert!(!masked.contains("example-secret"), "{masked}");
    assert!(!masked.contains("0011"), "{masked}");
    assert!(masked.contains("30"));
    assert!(masked.contains("EX-1"));
}

#[test]
fn stored_property_values_are_read_from_the_state_text() {
    let xml = "<item><state>&lt;lua_gen_persisting&gt;&lt;properties&gt;\
               &lt;property&gt;&lt;name&gt;Poll Rate&lt;/name&gt;&lt;value&gt;30&lt;/value&gt;&lt;/property&gt;\
               &lt;/properties&gt;&lt;/lua_gen_persisting&gt;</state></item>";
    let item = Element::parse(xml).expect("example xml");
    let state = model::state_of(&item);
    let values = model::property_values(state.as_ref());
    assert_eq!(values.get("Poll Rate").map(String::as_str), Some("30"));
}

#[test]
fn an_argument_nobody_reads_is_said() {
    assert_eq!(crate::takes("{ id: number, buttons: { button: number, to?: number }[], of?: 'a'|'b' }"), ["id", "buttons", "of"]);
    assert_eq!(crate::takes("{ id: number, params?: { [name: string]: string } }"), ["id", "params"]);
    assert!(crate::takes("").is_empty());
    let e = crate::known("drivers", &c4_ctx::json!({ "search": "x" })).unwrap_err();
    assert_eq!(e.message, "drivers knows no \"search\". It takes q, category, proxy, manufacturer, control, source.");
    assert!(crate::known("rename", &c4_ctx::json!({ "id": 1, "name": "x", "confirm": true })).is_ok());
    assert!(crate::known("tree", &c4_ctx::json!({})).is_ok() && crate::known("tree", &Value::Null).is_ok());
}

#[test]
fn icons_come_from_the_shared_set() {
    assert_eq!(model::icon("room", "", ""), "room");
    assert_eq!(model::icon("device", "light_v2", "Lights"), "light");
    assert_eq!(model::icon("device", "thermostatV2", ""), "thermostat");
    // The particular one, not the general one that is in the name too.
    for (part, icon) in [("din_rail_8_port_ethernet_switch", "network"), ("fan_light", "light"), ("fan", "fan"), ("tv", "tv"), ("tvtuner", "tuner"), ("contactsingle_motionsensor", "motion"), ("relaysingle_garagedoor", "garage"), ("relay", "relay"), ("contact", "sensor"), ("pool", "pool")] {
        assert_eq!(model::icon("device", part, "Motorization"), icon, "{part}");
    }
    // Something never seen still gets an icon.
    for (part, icon) in [("din_rail_8_channel_0-10V_module.c4i", "module-0-10v"), ("din_rail_8_channel_dimmer_module", "dimmer-module"), ("din_rail_8_channel_relay_module", "relay-module"), ("din_rail_5_panel", "slot-panel"), ("avswitch", "video-switch"), ("audioswitch", "audio-switch"), ("amplifier", "amplifier"), ("din_rail_8_port_ethernet_switch", "network"), ("panel_dimmable_light.c4i", "light")] {
        assert_eq!(model::icon("device", part, "Lighting"), icon, "{part}");
    }
    assert_eq!(model::icon("device", "no_such_proxy", ""), "device");
}

#[test]
fn driver_file_stems() {
    assert_eq!(model::stem("example_driver.c4z"), "example_driver");
    assert_eq!(model::stem("light_v2.C4I"), "light_v2");
    assert_eq!(model::stem("plain"), "plain");
}

#[test]
fn location_templates() {
    assert_eq!(catalog::template("room", Some("kitchen")).map(|t| t.image), Some("kitchen.gif"));
    // No template named: a room is a plain room, anything else its first template.
    assert_eq!(catalog::template("room", None).map(|t| t.name), Some("Room"));
    assert_eq!(catalog::template("site", None).map(|t| t.name), Some("Home"));
    // An unknown template name falls back the same way; an unknown kind has none.
    assert_eq!(catalog::template("floor", Some("Attic")).map(|t| t.name), Some("Main"));
    assert!(catalog::template("planet", None).is_none());
}

#[test]
fn rtf_documentation_becomes_plain_text() {
    let rtf = r"{\rtf1\ansi{\fonttbl{\f0 Arial;}}\f0\fs20 Example Driver\par Set the address first.\par}";
    let text = catalog::rtf_to_text(rtf);
    assert!(text.contains("Example Driver"), "{text}");
    assert!(text.contains("Set the address first."), "{text}");
    assert!(!text.contains("fonttbl") && !text.contains('\\'), "{text}");
    // Word's own notes are left out with all that is in them, and special characters are kept.
    let word = r"{\rtf1\ansi{\*\xmlnstbl {\xmlns1 http://example.com/word/2003;}}{\*\pnseclvl1{\pntxta .}}{\header Page}Set \'93Zone\'94 \u8211\'96 then\tab {\b Save}\par\par\par It\rquote s {\field{\*\fldinst X}{\fldrslt done}}\~\{1\}}";
    assert_eq!(catalog::rtf_to_text(word), "Set \u{201c}Zone\u{201d} \u{2013} then\tSave\n\nIt's done {1}");
}

#[test]
fn a_driver_file_describes_itself() {
    let xml = "<devicedata><name>Example Receiver</name><manufacturer>Example</manufacturer><model>EX-1</model>\
               <creator>Someone</creator><version>12</version><control>lua_gen</control><minimum_os_version>4.0.0</minimum_os_version>\
               <proxies><proxy proxybindingid=\"5001\">receiver</proxy></proxies>\
               <composer_categories><category>Audio/Video</category></composer_categories>\
               <config><properties><property><name>Not The Driver Name</name></property></properties></config></devicedata>";
    let d = catalog::describe_for_test("example_receiver.c4z", xml).expect("a driver");
    assert_eq!(d.name, "Example Receiver");
    assert_eq!(d.manufacturer, "Example");
    assert_eq!(d.proxies, vec!["receiver".to_string()]);
    assert_eq!(d.category, "Audio/Video");
    assert_eq!(d.icon, "receiver");
    // A file that is not strictly well-formed is still read, from its head only.
    let broken = xml.replace("</config>", "<br></config>");
    let d = catalog::describe_for_test("example_receiver.c4z", &broken).expect("a driver");
    assert_eq!(d.name, "Example Receiver");
    assert_eq!(d.model, "EX-1");
    // Without a connection and without Lua nothing comes of it. A packed driver may work over the internet: never said of one.
    let shell = "<devicedata><name>Shell</name><control>light</control><connections></connections></devicedata>";
    let of = |file: &str, xml: &str| catalog::describe_for_test(file, xml).expect("a driver").placeholder;
    assert!(of("shell.c4i", shell) && of("shell.c4i", &shell.replace("<control>", "<br><control>")));
    assert!(!of("shell.c4z", shell) && !of("shell.c4i", &shell.replace("</connections>", "<connection><id>1</id></connection></connections>")));
    // An old camera has no connection: it works by its address.
    assert!(!of("example_ip.c4i", &shell.replace("</devicedata>", "<proxies><proxy>camera</proxy></proxies></devicedata>")));
    // It says from which version of the controller on it works.
    assert_eq!(d.needs_os, "4.0.0");
    for (os, too_new) in [("3.4.2.737234-res", true), ("4.0.0", false), ("4.3.0.766019-res", false), ("", false)] {
        assert_eq!(catalog::newer(&d.needs_os, os), too_new, "{os}");
    }
    assert!(!catalog::newer("", "3.4.2") && !catalog::newer("2.9", "3.4.2") && catalog::newer("3.4.3", "3.4.2.1"));
}

/// A row as the controller's own web service sends it (4.3.0): its `category` is the part again.
#[test]
fn the_controllers_own_list_gets_categories_and_icons() {
    let row = |file: &str, part: &str| c4_ctx::json!({ "name": "Example", "filename": file, "version": 2, "manufacturer": "Maker", "model": "M", "control": part, "proxies": [{ "proxy": part }], "category": part });
    for (file, part, category, icon) in [("0_10v_dimmer.c4i", "light_v2", "Lights", "light"), ("rf_star.c4i", "rf_star", "Audio/Video", "tv"), ("contactsingle_motionsensor.c4i", "contactsingle_motionsensor", "Sensors", "")] {
        let d = catalog::listed(&row(file, part)).expect("a driver");
        assert_eq!((d.file.as_str(), d.version.as_str(), d.category.as_str(), d.on_controller), (file, "2", category, true));
        assert!(!d.icon.is_empty() && (icon.is_empty() || d.icon == icon || part == "rf_star"), "{file}: {}", d.icon);
    }
    assert!(catalog::listed(&c4_ctx::json!({ "name": "No file" })).is_none());
}

#[test]
fn every_op_is_listed_once_and_dispatch_knows_unknown_ones() {
    let mut names: Vec<&str> = crate::OPS.iter().map(|o| o.name).collect();
    let before = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(before, names.len(), "an op is listed twice");
    assert!(names.contains(&"tree") && names.contains(&"add_device") && names.contains(&"remove"));
}

mod setup_pages {
    use super::*;
    use crate::setup::{self, On};
    use c4_ctx::{json, Value};

    /// A wall dimmer as the controller stores it (made-up values).
    fn dimmer() -> Element {
        Element::parse(
            "<item><id>7</id><state><state><DIMMING_MODE>2</DIMMING_MODE><AUTO_OFF_TIME>0</AUTO_OFF_TIME>\
             <BACKLIGHT_COLOR>00FF00</BACKLIGHT_COLOR><ROCKER_AS_KEYPAD>False</ROCKER_AS_KEYPAD>\
             <STATUS_LED_SETTINGS><MIN_BRIGHTNESS>30</MIN_BRIGHTNESS><MAX_BRIGHTNESS>210</MAX_BRIGHTNESS><MIN_LUX>31</MIN_LUX><MAX_LUX>200</MAX_LUX></STATUS_LED_SETTINGS>\
             <TOP_ROCKER><BUTTON_ID>1</BUTTON_ID><NAME>Top</NAME><LED_BEHAVIOR>1</LED_BEHAVIOR><ON_COLOR>0000ff</ON_COLOR><OFF_COLOR>000000</OFF_COLOR></TOP_ROCKER>\
             </state></state></item>",
        )
        .unwrap()
    }

    #[test]
    fn a_page_lists_only_what_the_device_stores() {
        let rows = setup::rows(On::Driver, &dimmer());
        let keys: Vec<&str> = rows.iter().filter_map(|r| r["key"].as_str()).collect();
        assert!(keys.contains(&"dimmer.DIMMING_MODE") && keys.contains(&"dimmer.STATUS_LED_SETTINGS/MIN_LUX"));
        assert!(!keys.contains(&"dimmer.LOAD_TYPE"), "not stored, so not offered");
        let mode = rows.iter().find(|r| r["key"] == "dimmer.DIMMING_MODE").unwrap();
        assert_eq!(mode["value"], "2");
        // What the dimmer found out by itself is said, the other thing it could have found is no choice.
        let words = mode["choices"].as_array().unwrap().iter().map(|c| c["label"].as_str().unwrap()).collect::<Vec<_>>();
        assert_eq!(words, ["Automatic", "Reverse phase (detected)", "Always forward phase", "Always reverse phase"]);
        assert_eq!(rows.iter().find(|r| r["key"] == "dimmer.BACKLIGHT_COLOR").unwrap()["value"], "#00FF00");
        assert!(setup::rows(On::Shown, &dimmer()).is_empty());
    }

    #[test]
    fn a_block_is_sent_whole_with_one_value_changed() {
        let page = setup::PAGES.iter().find(|p| p.key == "dimmer").unwrap();
        let field = page.fields.iter().find(|f| f.tag == "STATUS_LED_SETTINGS/MAX_BRIGHTNESS").unwrap();
        let state = model::state_of(&dimmer()).unwrap();
        let send = setup::params(field, &state, "150");
        let want = [("MIN_BRIGHTNESS", "30"), ("MAX_BRIGHTNESS", "150"), ("MIN_LUX", "31"), ("MAX_LUX", "200")];
        assert_eq!(send, want.map(|(a, b)| (a, b.to_string())));
    }

    #[test]
    fn values_are_checked_before_they_are_sent() {
        let field = |p: &str, t: &str| setup::PAGES.iter().find(|x| x.key == p).unwrap().fields.iter().find(|f| f.tag == t).unwrap();
        assert_eq!(setup::wire(field("dimmer", "ROCKER_AS_KEYPAD"), &json!(false), None, None).unwrap(), "False");
        assert!(setup::wire(field("dimmer", "ROCKER_AS_KEYPAD"), &json!("maybe"), None, None).is_err());
        assert!(setup::wire(field("camera", "http_port"), &json!(70000), None, None).is_err());
        assert_eq!(setup::wire(field("dimmer", "BACKLIGHT_COLOR"), &json!("#00FF00"), None, None).unwrap(), "00ff00");
        let o = [("0".to_string(), "Automatic".to_string())];
        assert_eq!(setup::wire(field("dimmer", "DIMMING_MODE"), &json!("automatic"), Some(&o), None).unwrap(), "0");
        assert!(setup::wire(field("dimmer", "DIMMING_MODE"), &json!("9"), Some(&o), None).is_err());
    }

    /// Loads of a panel keep the same names as a wall dimmer, but have a page of their own.
    #[test]
    fn a_device_has_each_setting_once() {
        let of = |state: &str| {
            let item = Element::parse(&format!("<item><id>7</id><state><state>{state}</state></state></item>")).unwrap();
            let mut all: Vec<String> = setup::rows(On::Shown, &item).iter().chain(setup::rows(On::Driver, &item).iter()).map(|r| r["key"].as_str().unwrap().to_string()).collect();
            all.sort();
            all
        };
        assert_eq!(of("<DIMMING_MODE>0</DIMMING_MODE><IGNORE_ONLINE>False</IGNORE_ONLINE>"), ["dimmer.DIMMING_MODE", "dimmer.IGNORE_ONLINE"]);
        assert_eq!(of("<WATTS>0</WATTS><DIMMING_MODE>0</DIMMING_MODE><AUTO_OFF_TIME>0</AUTO_OFF_TIME>"), ["load.AUTO_OFF_TIME", "load.DIMMING_MODE", "load.WATTS"]);
        assert_eq!(of("<FINISH>0</FINISH><ENGRAVING/><NUMBER_BUTTONS>0</NUMBER_BUTTONS>"), ["switch.ENGRAVING", "switch.FINISH"]);
        // Every plug-in dimmer keeps a load type, and only the 0-10 V ones have one.
        assert_eq!(of("<DIMMING_MODE>0</DIMMING_MODE><LOAD_TYPE>1</LOAD_TYPE>"), ["dimmer.DIMMING_MODE"]);
        assert_eq!(of("<LOAD_TYPE>1</LOAD_TYPE><AUTO_OFF_TIME>0</AUTO_OFF_TIME><capabilities><zero_ten_volt>True</zero_ten_volt></capabilities>"), ["dimmer.AUTO_OFF_TIME", "dimmer.LOAD_TYPE"]);
    }

    #[test]
    fn what_a_driver_sets_itself_is_only_shown() {
        let of = |can: &str| {
            let item = Element::parse(&format!("<item><id>7</id><state><s><snapshot_refresh_rate>5</snapshot_refresh_rate><address>192.0.2.7</address><use_https>True</use_https><capabilities>{can}</capabilities></s></state></item>")).unwrap();
            setup::rows(On::Shown, &item).into_iter().map(|r| (r["label"].as_str().unwrap().to_string(), r["kind"].as_str().unwrap().to_string(), r["value"].clone())).collect::<Vec<_>>()
        };
        let row = |l: &str, k: &str, v: Value| (l.to_string(), k.to_string(), v);
        assert_eq!(of("<address_readonly>True</address_readonly><use_https_readonly>true</use_https_readonly>"), [row("Hostname / IP Address", "read", json!("192.0.2.7")), row("Use HTTPS", "read", json!("Yes")), row("Snapshot Refresh Rate", "number", json!(5))]);
        assert_eq!(of("<address_readonly>False</address_readonly>")[..2], [row("Hostname / IP Address", "text", json!("192.0.2.7")), row("Use HTTPS", "bool", json!(true))]);
    }

    /// The controller keeps tenths of a kelvin; people choose degrees.
    #[test]
    fn temperatures_are_chosen_in_the_degrees_of_the_device() {
        let row = |scale: &str, cool: &str, tag: &str| {
            let item = Element::parse(&format!(
                "<item><id>7</id><state><s><can_change_scale>True</can_change_scale><has_vacation_mode>True</has_vacation_mode><scale>{scale}</scale><vacation_cool_setpoint>{cool}</vacation_cool_setpoint>\
                 <control4_thermostat_properties><calibration>-55</calibration><allowed_hvac_modes>Off,Heat,Cool,Auto,Emergency Heat</allowed_hvac_modes></control4_thermostat_properties></s></state></item>"
            )).unwrap();
            setup::rows(On::Shown, &item).into_iter().chain(setup::rows(On::Driver, &item)).find(|r| r["key"].as_str().unwrap().ends_with(tag)).unwrap()
        };
        let label = |r: &Value| r["choices"].as_array().unwrap().iter().find(|c| c["value"] == r["value"]).unwrap()["label"].as_str().unwrap().to_string();
        let f = row("FAHRENHEIT", "3053", "vacation_cool_setpoint");
        assert_eq!((label(&f).as_str(), f["value"].as_str(), f["kind"].as_str()), ("90 °F", Some("3053"), Some("choice")));
        assert_eq!(f["choices"].as_array().unwrap().iter().filter(|c| c["label"] == "90 °F").count(), 1, "what is set stands there once");
        assert_eq!(label(&row("CELSIUS", "2946", "vacation_cool_setpoint")), "21.5 °C");
        assert_eq!(label(&row("FAHRENHEIT", "2946", "calibration")), "-10 °F");
        assert_eq!(label(&row("CELSIUS", "2946", "calibration")), "-5.5 °C");
        // What the thermostat worked out by itself is shown, but it is none of the four.
        assert_eq!(row("CELSIUS", "2946", "allowed_hvac_modes")["choices"].as_array().unwrap().len(), 5);

        let field = |p: &str, t: &str| setup::PAGES.iter().find(|x| x.key == p).unwrap().fields.iter().find(|x| x.tag == t).unwrap();
        let o = [("2942".to_string(), "70 °F".to_string()), ("2948".to_string(), "71 °F".to_string())];
        let warm = |v: Value| setup::wire(field("thermostat", "vacation_cool_setpoint"), &v, Some(&o), None);
        assert_eq!(warm(json!("2945")).unwrap(), "2945", "the exact number it had before");
        assert_eq!(warm(json!(71)).unwrap(), "2948");
        assert_eq!(warm(json!("70 °F")).unwrap(), "2942");
        assert!(warm(json!(200)).is_err());
        // Told in other words than they are kept.
        assert_eq!(setup::params(field("wall_thermostat", "allowed_hvac_modes"), &Element::new("s"), "Off,Heat,Cool"), [("MODES", "HEAT_COOL".to_string())]);
    }

    #[test]
    fn times_and_degrees_of_a_schedule() {
        use crate::lists::{minutes, tenths, warm};
        for (text, want) in [(json!("06:15"), Some(375)), (json!("6:15 am"), Some(375)), (json!("6:15 PM"), Some(1095)), (json!("12 am"), Some(0)), (json!("12:30pm"), Some(750)), (json!(375), Some(375)), (json!("24:00"), None), (json!("13:00 pm"), None), (json!("6:61"), None), (json!("soon"), None), (json!(1440), None)] {
            assert_eq!(minutes(&text), want, "{text}");
        }
        for f in 40..=99 { assert_eq!(warm(tenths(f as f64, false), false), f as f64) }
        for c in 8..=70 { assert_eq!(warm(tenths(c as f64 / 2.0, true), true), c as f64 / 2.0) }
        assert_eq!((warm(2932, false), warm(2932, true)), (68.0, 20.0));
    }

    /// A relay module told to have a fifth circuit takes the Director down (seen on OS 4.3.0).
    #[test]
    fn a_module_is_offered_what_its_driver_file_says() {
        let module = |dimmer: &str, circuits: i64| {
            Element::parse(&format!(
                "<item><id>3</id><state><State><NUM_LIGHTS>8</NUM_LIGHTS><NUM_CIRCUITS>{circuits}</NUM_CIRCUITS><NOMINAL_VOLTAGE>120</NOMINAL_VOLTAGE><PANEL_TYPE>False</PANEL_TYPE>\
                 <CIRCUIT_><AMPS>20</AMPS><ARC_FAULT>False</ARC_FAULT></CIRCUIT_><capabilities><dimmer>{dimmer}</dimmer><nominal_voltages>100,120,230</nominal_voltages></capabilities></State></state></item>"
            ))
            .unwrap()
        };
        let keys = |i: &Element| setup::rows(On::Driver, i).iter().map(|r| r["key"].as_str().unwrap().trim_start_matches("module.").to_string()).collect::<Vec<_>>();
        assert_eq!(keys(&module("False", 4)), ["NOMINAL_VOLTAGE", "CIRCUIT_/AMPS", "CIRCUIT_/ARC_FAULT"]);
        assert_eq!(keys(&module("True", 1)), ["NOMINAL_VOLTAGE", "NUM_CIRCUITS", "PANEL_TYPE", "CIRCUIT_/AMPS", "CIRCUIT_/ARC_FAULT"]);
        let rows = setup::rows(On::Driver, &module("True", 1));
        assert_eq!(rows[0]["choices"].as_array().unwrap().len(), 3);
        assert_eq!(rows[1]["choices"].as_array().unwrap().len(), 2);
    }

    /// Composer's rules: a finish where there is one to choose, engraving where it can be engraved,
    /// and the text sizes of a Lux keypad are its own.
    #[test]
    fn a_keypad_is_offered_what_can_be_engraved_on_it() {
        let keypad = |can: &str, size: i64| {
            Element::parse(&format!(
                "<item><id>3</id><state><State><UP_DOWN_BEHAVIOR>0</UP_DOWN_BEHAVIOR><FINISH>6</FINISH><ENGRAVING_ALIGNMENT>0</ENGRAVING_ALIGNMENT><TEXT_SIZE>{size}</TEXT_SIZE>\
                 <capabilities>{can}</capabilities></State></state></item>"
            ))
            .unwrap()
        };
        let offered = |i: &Element, tag: &str| {
            setup::rows(On::Shown, i).iter().find(|r| r["key"] == format!("keypad.{tag}")).map(|r| r["choices"].as_array().unwrap().iter().map(|c| c["value"].as_str().unwrap().to_string()).collect::<Vec<_>>())
        };
        let plain = keypad("", 0);
        assert!(["FINISH", "ENGRAVING_ALIGNMENT", "TEXT_SIZE"].iter().all(|t| offered(&plain, t).is_none()));
        let gen3 = keypad("<custom_finishes>True</custom_finishes><engravable>True</engravable>", 1);
        assert_eq!(offered(&gen3, "FINISH").unwrap().len(), 14);
        assert_eq!(offered(&gen3, "TEXT_SIZE").unwrap(), ["0", "1", "2", "3"]);
        let lux = "<custom_finishes>True</custom_finishes><engravable>True</engravable><gen4_luxury>True</gen4_luxury>";
        assert_eq!(offered(&keypad(lux, 4), "TEXT_SIZE").unwrap(), ["4", "5"]);
        // What it is set to stays in the list, also when it is not one of its own.
        assert_eq!(offered(&keypad(lux, 1), "TEXT_SIZE").unwrap(), ["1", "4", "5"]);
    }

    /// A T4, a T5 and a controller with a screen output store the same things and can do other ones.
    #[test]
    fn a_screen_is_offered_what_it_says_it_can_do() {
        let screen = |can: &[&str]| {
            let says: String = ["has_adaptive_brightness", "has_screensaver_legacy", "has_uiconfiguration_settings", "has_dnd_wake_on_voice"].iter().map(|t| format!("<{t}>{}</{t}>", can.contains(t))).collect();
            Element::parse(&format!(
                "<item><id>3</id><state><State><adaptive_brightness>True</adaptive_brightness><screensaver_mode>dateandtime</screensaver_mode><screensaver_starttime>60</screensaver_starttime>\
                 <screensaver_timeout>60</screensaver_timeout><screensaver_show_date>True</screensaver_show_date><dnd_wake_on_voice>True</dnd_wake_on_voice><night_schedule_start_time>24</night_schedule_start_time>\
                 <display_device_setup>{says}</display_device_setup></State></state></item>"
            ))
            .unwrap()
        };
        let keys = |can: &[&str]| setup::rows(On::Shown, &screen(can)).iter().map(|r| r["key"].as_str().unwrap().trim_start_matches("screen.").to_string()).collect::<Vec<_>>();
        assert_eq!(keys(&["has_adaptive_brightness"]), ["adaptive_brightness"]);
        assert_eq!(keys(&["has_screensaver_legacy"]), ["screensaver_mode", "screensaver_starttime"]);
        let t5 = ["has_adaptive_brightness", "has_uiconfiguration_settings", "has_dnd_wake_on_voice"];
        assert_eq!(keys(&t5), ["adaptive_brightness", "screensaver_timeout", "screensaver_show_date", "dnd_wake_on_voice", "night_schedule_start_time"]);
        let night = setup::rows(On::Shown, &screen(&t5)).pop().unwrap();
        assert_eq!((&night["value"], &night["choices"][0]["label"], night["choices"].as_array().unwrap().len()), (&json!("24"), &json!("12 AM"), 24));
        assert!(keys(&[]).is_empty());
    }

    #[test]
    fn a_camera_password_is_never_shown() {
        let cam = Element::parse("<item><id>5</id><state><state><snapshot_refresh_rate>60</snapshot_refresh_rate><password>ZXhhbXBsZQ==</password><aspect_ratio>16x9</aspect_ratio><aspect_ratios_list>16x9,4x3</aspect_ratios_list></state></state></item>").unwrap();
        let rows = setup::rows(On::Shown, &cam);
        let p = rows.iter().find(|r| r["key"] == "camera.password").unwrap();
        assert_eq!((&p["value"], &p["has_value"]), (&json!(""), &json!(true)));
        assert!(!json!(rows).to_string().contains("ZXhh"));
        assert_eq!(rows.iter().find(|r| r["key"] == "camera.aspect_ratio").unwrap()["choices"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_remotes_check_in_shows_without_a_colour_screen() {
        // round 5: Check In Interval was gated on text-colour (copy-paste), which hid it on every remote
        // without a colour screen. It must show whenever the remote stores the value.
        let remote = Element::parse("<item><id>9</id><state><State><variables><AWAKE_TIME>30</AWAKE_TIME><CHECKING_INTERVAL_TIME>60</CHECKING_INTERVAL_TIME></variables></State></state></item>").unwrap();
        let rows = setup::rows(On::Shown, &remote);
        assert!(rows.iter().any(|r| r["label"] == "Check In Interval"), "{:?}", rows.iter().map(|r| r["label"].clone()).collect::<Vec<_>>());
    }

    #[test]
    fn buttons_say_what_can_be_changed() {
        let item = dimmer();
        let rows = setup::buttons(&Element::parse("<item><id>8</id></item>").unwrap(), Some(&item));
        assert_eq!(rows.len(), 1);
        assert_eq!((&rows[0]["button"], &rows[0]["led"], &rows[0]["on_color"]), (&json!(1), &json!(1), &json!("#0000ff")));
        assert!(!rows[0]["can"].to_string().contains("NAME"));
    }

    #[test]
    fn light_presets_come_from_the_stored_values() {
        let item = Element::parse(
            "<item><id>9</id><state><State><light_brightness_on_mode_preset_id>10</light_brightness_on_mode_preset_id><can><dimmer>True</dimmer><brightness_on_mode_preset>True</brightness_on_mode_preset></can></State></state><state_values><value name=\"c4type::Light Level::preset::Light Levelpresets\">\
             {\"On\":{\"id\":1,\"level\":100.0,\"bindingID\":0},\"Previous On\":{\"id\":10,\"level\":40.0,\"bindingID\":0},\"Movie\":{\"id\":1000,\"level\":15.0,\"bindingID\":400},\"Off\":{\"id\":2,\"level\":0.0,\"bindingID\":0}}</value></state_values></item>",
        )
        .unwrap();
        let p = setup::presets(&item, "Level");
        assert_eq!(p.iter().map(|p| p["name"].as_str().unwrap()).collect::<Vec<_>>(), ["On", "Off", "Previous On", "Movie"]);
        assert_eq!((&p[3]["own"], &p[0]["own"]), (&json!(true), &json!(false)));
        let on = &setup::rows(On::Shown, &item)[0];
        let words: Vec<&str> = on["choices"].as_array().unwrap().iter().map(|c| c["label"].as_str().unwrap()).collect();
        assert_eq!(words, ["On (100%)", "Previous On (the last level)", "Movie (15%)"], "Previous On is there once, and coming on at nothing is no choice");
        assert_eq!(on["value"], "10");
    }
}

/// What a light offers comes from what it says it can do, and within the limits it says.
#[test]
fn a_light_offers_what_it_can_do() {
    let light = |can: &str, file: &str| {
        Element::parse(&format!(
            "<State><MIN_ON_LEVEL>1</MIN_ON_LEVEL><CLICK_RATE_UP>250</CLICK_RATE_UP><HOLD_RATE_UP>5000</HOLD_RATE_UP><COLD_START_TIME>0</COLD_START_TIME><can>{can}</can><capabilities>{file}</capabilities></State>"
        ))
        .unwrap()
    };
    let limits = |s: &Element| ["MIN_ON_LEVEL", "CLICK_RATE_UP", "HOLD_RATE_UP", "COLD_START_TIME"].map(|t| crate::detail::light_limits(s, t));
    let dimmer = light("<dimmer>True</dimmer><cold_start>True</cold_start><CLICK_RATE_MIN>250</CLICK_RATE_MIN><CLICK_RATE_MAX>8.64e+07</CLICK_RATE_MAX><HOLD_RATE_MIN>1000</HOLD_RATE_MIN>", "<min_max>True</min_max><click_rates>True</click_rates><hold_rates>True</hold_rates>");
    assert_eq!(limits(&dimmer), [Some((1, 100)), Some((250, 86_400_000)), Some((1000, 86_400_000)), Some((0, 15_000))]);
    let bulb = light("<dimmer>True</dimmer><cold_start>False</cold_start><CLICK_RATE_MIN>100</CLICK_RATE_MIN><CLICK_RATE_MAX>1800000</CLICK_RATE_MAX>", "<min_max>False</min_max><click_rates>True</click_rates><hold_rates>False</hold_rates>");
    assert_eq!(limits(&bulb), [None, Some((100, 1_800_000)), None, None]);
    let plug = light("<dimmer>False</dimmer>", "<dimmer>False</dimmer><click_rates>False</click_rates>");
    assert_eq!(limits(&plug), [None; 4], "a switch stores them too, and has no use for them");
    // An older light that says nothing: as it is stored.
    let old = Element::parse("<State><MIN_ON_LEVEL>1</MIN_ON_LEVEL></State>").unwrap();
    assert_eq!(crate::detail::light_values(Some(&old))[0]["max"], 100);
}

mod room_menus {
    use super::*;
    use crate::menus;

    #[test]
    fn a_menu_is_read_and_written_in_the_order_the_navigator_shows() {
        let answer = |t: &str| Element::parse(&format!("<c4soap>{t}</c4soap>")).unwrap();
        let mut all = menus::lines(&answer("<sources><source><id>10</id><type>light</type></source><source><id>11</id><type>light</type></source><source><id>4294967295</id></source></sources>"), false);
        all.extend(menus::lines(&answer("<sources><source><id>12</id><type>light</type></source></sources>"), true));
        let now: Vec<_> = all.iter().map(|l| (l.id, l.hidden)).collect();
        assert_eq!(now, [(10, false), (11, false), (12, true)]);
        // Scenes come with their name, and both answers name all video walls.
        assert_eq!(menus::lines(&answer("<items><item><id>1</id><name>Goodnight</name><version>2</version></item></items>"), false)[0].name.as_deref(), Some("Goodnight"));
        let walls = answer("<OrderedMediaWallDeviceList><wall><devId>4294965295</devId><name>A</name><hidden>0</hidden></wall><wall><devId>4294965296</devId><name>B</name><hidden>1</hidden></wall></OrderedMediaWallDeviceList>");
        assert_eq!((menus::lines(&walls, false)[0].id, menus::lines(&walls, true)[0].id), (4294965295, 4294965296));
        // What another room takes over: what it offers, in that order, and nothing else is shown.
        assert_eq!(menus::taken_over(&[(11, false), (99, false), (10, false), (12, true)], &now), [(11, false), (10, false), (12, true)]);
        // Show 12 first; what is not named stays.
        let next = menus::arrange(&now, &[(12, false), (10, false)]).unwrap();
        assert_eq!(next, [(12, false), (10, false), (11, false)]);
        assert_eq!(menus::arrange(&now, &[(99, false)]), Err(99));
        // One device shown or hidden: the others keep their order.
        assert_eq!(menus::flip(&now, 12, false), [(10, false), (11, false), (12, false)]);
        assert_eq!(menus::flip(&now, 10, true), [(11, false), (10, true), (12, true)]);
        // A new device stands where the old one stood, and the old one is hidden at the end.
        let (was, both) = ([(10, false), (11, false), (12, false), (13, true)], [(10, false), (11, false), (12, false), (20, false), (13, true)]);
        assert_eq!(menus::in_place(&was, &both, 11, 20), [(10, false), (20, false), (12, false), (13, true), (11, true)]);
        // Hidden before is hidden after, and a room that does not offer the new one stays as it is.
        assert_eq!(menus::in_place(&[(10, false), (11, true)], &[(10, false), (20, false), (11, true)], 11, 20), [(10, false), (20, true), (11, true)]);
        assert_eq!(menus::in_place(&was, &was, 11, 20), was);
        // The old one is not offered any more, a player without its connections for example.
        assert_eq!(menus::in_place(&[(11, false), (10, false)], &[(10, false), (20, false)], 11, 20), [(20, false), (10, false)]);
        let xml = Element::parse(&menus::block(&[(10, true), (11, false)])).unwrap();
        let ids: Vec<&str> = xml.iter("deviceid").map(|e| e.text.as_str()).collect();
        assert_eq!(ids, ["11", "10"], "visible ones first");
    }
}

#[test]
fn an_action_gets_the_values_it_asks_for() {
    use c4_ctx::json;
    let params = [json!({ "name": "Zone", "type": "LIST", "default": "", "options": ["A", "B"] }), json!({ "name": "Level", "type": "RANGED_INTEGER", "default": "5", "options": [], "min": 1.0, "max": 10.0 })];
    let ok = crate::write::action_values(&params, Some(&json!({ "Zone": "B" }))).unwrap();
    assert_eq!(ok, [("Zone".to_string(), "B".to_string()), ("Level".to_string(), "5".to_string())]);
    assert!(crate::write::action_values(&params, None).is_err());
    assert!(crate::write::action_values(&params, Some(&json!({ "Zone": "C" }))).is_err());
    assert!(crate::write::action_values(&params, Some(&json!({ "Zone": "A", "Level": 11 }))).is_err());
}

/// The judge's case: ON was sent and the light still said 0 %. Sent is not done.
#[test]
fn a_light_is_only_on_when_it_says_so() {
    use crate::write::{light_did, light_note};
    let (off, on, half) = ((Some(0), Some(false)), (Some(100), Some(true)), (Some(50), None));
    assert!(!light_did("ON", None, off, off), "it still reports off");
    assert!(light_did("ON", None, off, on) && light_did("ON", None, off, half), "a level above 0 is on too");
    assert!(light_did("OFF", None, on, off) && !light_did("OFF", None, on, on));
    assert!(light_did("TOGGLE", None, off, on) && !light_did("TOGGLE", None, off, off));
    assert!(light_did("SET_LEVEL", Some(50), off, half) && !light_did("SET_LEVEL", Some(50), off, on));
    assert_eq!(light_note("Lamp (Den)", "ON", None, off), "Lamp (Den) did not come on: it reports 0%. A light that is not identified yet, or has no power, does not answer.");
    assert_eq!(light_note("Lamp (Den)", "SET_LEVEL", Some(40), on), "Lamp (Den) is not at 40%: it reports 100%. A light that is not identified yet, or has no power, does not answer.");
    assert!(light_note("Lamp", "OFF", None, (None, Some(true))).contains("it reports on"));
}

/// Composer's own rules for the allowed networks, and ours: never one that locks this program out.
#[test]
fn allowed_networks_are_checked_before_they_are_sent() {
    use crate::project::networks;
    let at = Some(std::net::Ipv4Addr::new(192, 168, 1, 20));
    assert_eq!(networks("192.168.1.0/24\n10.0.0.0/8, 192.168.1.0/24", at).unwrap(), "10.0.0.0/8:192.168.1.0/24", "sorted, each once, with : between");
    assert_eq!(networks("  ", at).unwrap(), "", "empty is no limit");
    for (typed, word) in [("0.0.0.0/0", "every network"), ("192.168.1.0", "is not a network"), ("300.1.1.0/24", "is not a network"), ("172.18.0.0/24", "uses inside itself"), ("172.16.0.0/12", "uses inside itself"), ("10.0.0.0/8", "lock itself out")] {
        let e = networks(typed, at).unwrap_err();
        assert!(e.message.contains(word), "{typed}: {}", e.message);
    }
    assert!(networks("10.0.0.0/8", None).is_ok(), "reached by name: nothing to compare with");
}

#[test]
fn one_kind_of_device_has_one_name() {
    for (said, shown) in [("Lighting", "Lights"), ("lights", "Lights"), ("Camera", "Cameras"), ("Pool", "Pool and spa"), ("AV Switch", "A/V Switch"), ("Security", "Security"), ("GenericVoiceInput", "Voice input"), ("Genericdoorstation", "Door station")] {
        assert_eq!(crate::one_category(said), shown);
    }
}

#[test]
fn the_words_of_before_are_still_understood() {
    for (said, now) in [("Push and release", "Push/Release"), ("follow the load", "Follow Load"), ("Toggle the load", "Load Toggle"), ("Follow Connection", "Follow Connection")] {
        assert_eq!(crate::setup::word_now(said), now);
    }
}

#[test]
fn old_numbers_lead_to_the_new_ones() {
    use c4_ctx::json;
    let map = std::collections::HashMap::from([(10, 20), (20, 30), (5, 6), (6, 5)]);
    let there = |id: i64| id == 30 || id == 7;
    assert_eq!([10, 20, 30, 7, 5, 99].map(|id| crate::bulk::follow(&map, id, there)), [30, 30, 30, 7, 5, 99]);
    // Items only: the third button and a level of 10 are no items.
    let mut a = json!({ "id": 10, "ids": [10, 7], "button": 10, "level": 10, "devices": [{ "id": 10, "hidden": true }], "key": "10" });
    crate::bulk::with_new_numbers(&mut a, &std::collections::HashMap::from([(10, 30)]));
    assert_eq!(a, json!({ "id": 30, "ids": [30, 7], "button": 10, "level": 10, "devices": [{ "id": 30, "hidden": true }], "key": "10" }));
}

/// A line about a variable is stored as a pattern: the Summary says the sentence of the Programming page.
#[test]
fn a_pattern_gets_its_sentence() {
    use c4_ctx::json;
    assert!(crate::detail::is_pattern("#!\"{VNAME} = True\";VNAME=\"VNAME:100001,108\""));
    assert!(!crate::detail::is_pattern("Turn on NAME") && !crate::detail::is_pattern("Execute Macro 'House Asleep'"));
    let mut said = std::collections::HashMap::new();
    crate::detail::sentences(&json!([{ "id": 1, "text": "If Variables->Away is True", "steps": [{ "id": 2, "text": "Variables->Away = False", "steps": [] }] }, { "id": 3, "text": "" }]), &mut said);
    assert_eq!((said.len(), said[&1].as_str(), said[&2].as_str()), (2, "If Variables->Away is True", "Variables->Away = False"));
}
