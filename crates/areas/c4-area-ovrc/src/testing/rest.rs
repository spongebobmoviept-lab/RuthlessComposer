//! Entertainment, the people and the rest for the stand-in: `native/OVRC-FULL.md`, slices 10 to 12. All made up; the names are the
//! ones OvrC's page reads and sends. A body the page would not send is refused.
use super::{device, message, new_token, only, Answer, Stand, World, AMP, COMPANY, EMAIL, LAKE, MAIN, WATTBOX};
use c4_ctx::{json, Value};
use std::collections::BTreeMap;

/// They are in Main House after [`Stand::entertainment`]: a home amplifier, a MoIP system, a SunBrite TV, a Lynk speaker, a Lutron
/// bridge. The music mixer is [`AMP`].
pub const HOME_AMP: &str = "aaaaaaaaaaaaaaaaaaaaaa51";
pub const MOIP: &str = "aaaaaaaaaaaaaaaaaaaaaa52";
pub const TV: &str = "aaaaaaaaaaaaaaaaaaaaaa53";
pub const LYNK: &str = "aaaaaaaaaaaaaaaaaaaaaa54";
pub const LUTRON: &str = "aaaaaaaaaaaaaaaaaaaaaa55";
/// The mixer's sign-in, the way in for a colleague and the code for the Lutron app: each may stand in one answer, and nowhere else.
pub const MIXER_PASSWORD: &str = "MADE-UP-MIXER-1";
pub const MIXER_KEY: &str = "MADE-UP-KEY-1";
pub const WAY_IN: &str = "https://made-up.example.invalid/way-in-1";
pub const LUTRON_CODE: &str = "MADE-UP-778899";
/// Somebody with the app of Lake House, a button of Main House, a colleague and his group.
pub const APP_PERSON: &str = "made-up-person-1";
pub const BUTTON: &str = "made-up-button-1";
pub const COLLEAGUE: &str = "made-up-colleague-2";
pub const GROUP: &str = "made-up-group-2";

pub struct Rest {
    /// The answers of the gear, by path, and by the number of the one thing asked about where there are many.
    pub av: BTreeMap<String, Value>,
    pub app: Vec<Value>,
    pub buttons: Vec<Value>,
    /// How far the move to a newer plan is.
    pub up: Value,
    pub people: Vec<Value>,
    pub groups: Vec<Value>,
    pub choices: Value,
    pub banners: Vec<Value>,
    pub links: Vec<Value>,
    pub lynk: Value,
}

impl Default for Rest {
    fn default() -> Self {
        let mut av = BTreeMap::new();
        let mut put = |k: &str, v: Value| _ = av.insert(k.to_string(), v);
        // ---- the home amplifier
        put("outputsV2", json!({ "outputs": [{ "currentBindingId": 4001, "name": "Den", "roomId": "room-1", "volume": 30, "defaultVolume": 20, "delay": 0, "maxVolume": 80, "muted": false, "monoSum": false, "testToneVolume": -20, "trigger": { "index": 0, "assignment": "none" } }],
            "hdmi": [{ "currentBindingId": 4100, "videoResolution": "1080p@30" }], "triggerOptions": [{ "value": "none", "label": "Nothing" }, { "value": "zone1", "label": "Den" }] }));
        put("inputs", json!({ "inputs": [{ "name": "Turntable", "currentBindingId": 3001, "bindings": [{ "id": 3001, "class": "RCA", "label": "RCA 1" }], "gain": 0, "delay": 0, "mode": 3, "arc": { "currentValue": "off", "options": [{ "value": "off", "label": "Off" }, { "value": "arc", "label": "On" }] }, "cec": true }],
            "tvAudio": { "currentBindingId": 3100, "bindings": [{ "id": 3100, "class": "HDMI", "label": "HDMI" }, { "id": 3101, "class": "TOSLINK", "label": "Optical" }] } }));
        put("speaker", json!([{ "output": 0, "gain": { "surroundLeft": 0, "surroundRight": 0, "sub": 0 }, "distance": { "soundbar": 300, "surroundLeft": 200, "surroundRight": 200, "surroundSub": 250 }, "currentPresetIndex": 1, "presets": [{ "value": 1, "label": "EX-S1" }, { "value": 2, "label": "EX-S2" }] }]));
        put("sub", json!([{ "output": 0, "enabled": true, "gain": 0, "phase": 0, "crossover": { "freq": 80, "type": "Butterworth" }, "bands": [{ "enabled": false, "freq": 50, "gain": 0, "q": 1.0 }] }]));
        put("toneControl", json!([{ "output": 0, "lowshelf": { "enabled": true, "freq": 100, "gain": 0 }, "highshelf": { "enabled": true, "freq": 10000, "gain": 0 }, "loudness": false }]));
        put("roomEQ", json!({ "output": 0, "currentPresetIndex": 0, "presets": [{ "value": 0, "label": "Flat" }, { "value": 1, "label": "Movie" }], "bands": [{ "enabled": true, "freq": 60, "gain": -3, "q": 1.2 }], "defaultDolbyMode": { "currentValue": "off", "options": [{ "value": "off", "label": "Off" }, { "value": "music", "label": "Music" }] }, "defaultRyffDolbyMode": { "currentValue": "off", "options": [{ "value": "off", "label": "Off" }, { "value": "music", "label": "Music" }] } }));
        put("irState", json!({ "armed": false, "learned": { "VOLUME_UP": true, "MUTE": false } }));
        put("triggers", json!({ "triggers": [{ "index": 0, "assignment": "none", "active": false }], "options": [{ "value": "none", "label": "Nothing" }, { "value": "zone1", "label": "Den" }] }));
        put("audioQuality", json!({ "current": "high", "supported": [{ "value": "high", "label": "High" }, { "value": "low", "label": "Low" }] }));
        // ---- the music mixer
        let band = json!({ "enabled": true, "filter": 4, "frequency": 1000, "gain": 0, "q": 1.0, "x": "of its own" });
        put("v1/ebms/metadata", json!({ "isMixAmp": false, "isMatrix": true }));
        put("v1/ebms/zones", json!({ "zones": [{ "id": 0, "name": "Patio", "gain": -20, "isMuted": false, "source": 1, "maxVolume": 0, "turnOnVolumeEnabled": false, "turnOnVolume": -20, "isMono": false, "trim": 0, "delay": 0 }, { "id": 1, "name": "Pool", "gain": -30, "isMuted": true, "source": -1, "maxVolume": -5, "turnOnVolumeEnabled": false, "turnOnVolume": -20, "isMono": true, "trim": 0, "delay": 0 }] }));
        put("v1/ebms/sources", json!({ "sources": [{ "id": 0, "name": "Microphone" }, { "id": 1, "name": "Streamer" }] }));
        put("v1/ebms/source?0", json!({ "name": "Microphone", "gain": 0, "isMuted": false, "preAmpGain": 20, "isMono": true, "sourceType": 0, "phantomPower": false, "delay": 0, "physicalInput": 255, "other": 7 }));
        put("v1/ebms/source?1", json!({ "name": "Streamer", "gain": 0, "isMuted": false, "isMono": false, "sourceType": 2, "delay": 0, "physicalInput": 2, "other": 7 }));
        put("v1/ebms/moiprx?1", json!({ "mac": "000FFF0000B1" }));
        put("v1/ebms/moipsources", json!({ "moipSources": [{ "mac": "000FFF0000B1", "name": "Den TV" }, { "mac": "000FFF0000B2", "name": "Bar TV" }] }));
        put("v1/ebms/moiptxs", json!({ "moipTxs": [] }));
        put("v1/ebms/inputs", json!({ "inputs": [{ "ch": 0, "inputname": "Line 1", "pre_gain": 0, "pre_mute": false, "ch_count": 2 }] }));
        put("v1/ebms/inputsensitivity?0", json!({ "inputSensitivity": 0 }));
        put("v1/ebms/outputs", json!({ "outputs": [{ "ch": 0, "outputName": "Patio left" }] }));
        put("v1/ebms/output?0", json!({ "outputName": "Patio left", "volume": -10, "mute": false, "hpf": false, "signalGenerator": { "enabled": false, "frequency": 1000 }, "compressor": { "enabled": false, "threshold": -10, "ratio": 2, "attackMs": 10, "releaseMs": 100, "makeUp": 0 }, "other": 7 }));
        put("v1/ebms/inputoutput?0/0", json!({ "gain": -100 }));
        put("v1/ebms/scenes", json!({ "scenes": [{ "id": 0, "name": "Party", "isActive": true, "zoneConfigs": [{ "id": 0, "enabled": true, "sourceId": 1, "preset": 0, "isVolumeApplied": true, "volume": -10 }] }, { "id": 1, "name": "Old one", "isActive": false, "zoneConfigs": [] }, { "id": 2, "name": "Dinner", "isActive": true, "zoneConfigs": [] }] }));
        put("v1/ebms/presets", json!({ "presets": [{ "id": 0, "name": "EX-S1" }, { "id": 1, "name": "EX-S2" }] }));
        for k in ["v1/ebms/preset?0", "v1/ebms/preset?1"] {
            put(k, json!({ "eqEnabled": true, "biquads": [band], "crossover": { "frequency": 80 } }));
        }
        put("v1/ebms/messages", json!({ "messages": [{ "id": 0, "isActive": true, "order": 0, "name": "Closing time", "preDelay": 0, "postDelay": 0, "ducking": -40, "repeats": 0, "playbackZones": [0], "audioEntities": [{ "audioFileId": 5 }] }] }));
        put("v1/ebms/audiofiles", json!({ "audioFiles": [{ "id": 5, "name": "closing.mp3" }, { "id": 6, "name": "old.mp3" }] }));
        put("v1/ebms/priorities?0", json!({ "priorities": [{ "id": 0, "isActive": true, "enabled": true, "sourceId": 0, "holdTime": 1000, "threshold": -40, "duckAmount": -30 }] }));
        put("v1/ebms/priorities?1", json!({ "priorities": [] }));
        put("v1/ebms/mixes", json!({ "mixes": [{ "id": 0, "name": "Both", "isMono": false, "inputs": [0, 1] }] }));
        for k in ["v1/ebms/zonebiquad?0", "v1/ebms/zonebiquad?1", "v1/ebms/sourcebiquad?0", "v1/ebms/sourcebiquad?1", "v1/ebms/outputbiquad?0"] {
            put(k, json!((0..10).map(|_| band.clone()).collect::<Vec<_>>()));
        }
        put("v1/ebms/remote", json!({ "enabled": true, "inverted": false, "action": 3, "messageToPlay": 0, "sourceToPlay": 0, "sceneToRun": 0 }));
        put("v1/ebms/bluetooth", json!({ "isNfcPairingEnabled": true, "pairButtonHoldTime": 3, "ledBrightness": 50 }));
        put("v1/ebms/rca", json!({ "gain": 0, "preampGain": 0, "ledBrightness": 50 }));
        put("v1/ebms/xlr", json!({ "gain": 0, "preampGain": 0, "ledBrightness": 50, "isPhantomPowerEnabled": false }));
        put("v1/ebms/spldatareadrate", json!({ "linkedDspZones": [{ "dspZoneId": 0, "dspZoneName": "Patio", "dataReadRate": 1, "thresholdLevelAlert": 90 }] }));
        put("v1/ebms/spldata", json!({ "levels": [62] }));
        put("v1/ebms/splmaptozone", json!({ "map": [0] }));
        put("v1/ebms/spl", json!({ "meters": 1 }));
        put("v1/ebms/credentials", json!({ "username": "admin", "password": MIXER_PASSWORD }));
        put("v1/ebms/networkkey", json!({ "networkKey": MIXER_KEY }));
        // ---- pictures over the network
        let tx = json!([{ "id": 1, "groupId": 1, "name": "Cable box", "index": 0, "videoEndpointId": 11, "model": "EX-TX" }, { "id": 2, "groupId": 2, "name": "Player", "index": 1, "videoEndpointId": 12, "model": "EX-TX" }]);
        put("v1/moip/transmitters", json!({ "transmitters": tx }));
        put("v1/moip/receivers", json!({ "receivers": [{ "endpointId": 21, "name": "Den TV", "index": 0, "pairedTx": 1, "supportedTx": tx }, { "endpointId": 22, "name": "Bar TV", "index": 1, "pairedTx": 0, "supportedTx": tx }] }));
        put("v1/moip/group_rx", json!({ "settings": { "name": "Den TV" }, "status": "online" }));
        put("v1/moip/vidwall", json!({ "vidwall": [{ "id": 31, "settings": { "name": "Bar wall", "index": 0 }, "associations": { "paired_tx": 1 } }] }));
        put("v1/moip/vidwalldetails", json!({ "width": 2, "height": 1 }));
        put("v1/moip/unit", json!({ "id": 7, "controllerDeviceId": MOIP, "status": { "model": "EA-MOIP-AMP-6D-50" }, "settings": { "zoneconfig": ["2p1"] }, "associations": { "audio": { "rx": [41] } } }));
        put("v1/moip/units", json!({ "units": [{ "name": "EX-TX", "status": "online" }] }));
        put("v1/moip/system", json!({ "firmware": "2.0", "status": "ok" }));
        put("v1/moip/audio_rx?41", json!({ "settings": { "name": "Terrace", "volume": 20, "maxvolume": 60, "mute": [], "delay": 0, "supported_volume": { "range": [0, 100] }, "supported_output": ["left", "right"], "supported_channel_volume_offset": { "range": [-10, 10] }, "sub": { "crossover_freq": 80, "crossover_slope": 24, "crossover_type": "lr" } } }));
        put("v1/moip/audio_rx/mainbiquad?41/6", json!({ "gain": 0, "freq": 100, "q": 0.7 }));
        put("v1/moip/audio_rx/mainbiquad?41/7", json!({ "gain": 0, "freq": 10000, "q": 0.7 }));
        for c in ["left", "right"] {
            put(&format!("v1/moip/audio_rx/channel?41/{c}"), json!({ "volume_offset": 0 }));
            put(&format!("v1/moip/speakerpreset?41/{c}"), json!({ "brand": "Example", "speakerName": "EX-S1" }));
        }
        put("v1/moip/audio_profiles_detail", json!({ "profiles": [{ "id": 51, "name": "Soft", "channels": [{ "biquads": [{ "type": "lowshelf", "gain": -2, "freq": 100, "q": 0.7 }] }] }] }));
        put("v1/audio/speakers", json!({ "speakers": [{ "family": "x", "brand": "Example", "speakerName": "EX-S1" }, { "family": "x", "brand": "Example", "speakerName": "EX-S2" }] }));
        put("v1/audio/metadata", json!({ "genreEQs": [{ "name": "Rock" }] }));
        put("v1/switch/getmoipacl", json!({ "enabled": true }));
        // ---- the TV
        put("v1/sunbrite/status", json!({ "response": { "mute": false, "pictureMode": "day", "volume": 20 } }));
        put("v1/sunbrite/inputs", json!({ "inputs": [{ "name": "HDMI 1" }] }));
        put("v1/sunbrite/output", json!({ "output": "variable" }));
        put("v1/sunbrite/picturesettings", json!({ "backlight": 80 }));

        let group = |id: &str, name: &str, admin: bool| json!({ "groupId": id, "name": name, "description": "Made up", "hasAdministrationActions": admin, "hasDeleteActions": admin, "hasSurveillanceActions": admin, "hasFirmwareUpdates": true, "hasAllCustomers": admin, "userCount": 1, "customerCount": 1, "customers": if admin { json!([]) } else { json!([{ "customerId": LAKE, "name": "Lake House", "hasAllLocations": true }]) } });
        Rest {
            av,
            app: vec![json!({ "id": APP_PERSON, "firstName": "Reed", "lastName": "Lake", "email": "reed@example.invalid", "status": "INVITED", "allLocations": false, "locations": [MAIN], "applications": "connect" })],
            buttons: vec![json!({ "commandId": BUTTON, "locationId": MAIN, "name": "TV is stuck", "icon": "sofa", "delayAfterRun": 60, "displayOrder": 0, "steps": [{ "action": "REBOOT_OUTLET", "continueOnFail": true, "delay": 0, "deviceId": WATTBOX, "outlets": [1] }] })],
            up: Value::Null,
            people: vec![
                json!({ "userId": "made-up-colleague-1", "firstName": "Made", "lastName": "Up", "username": EMAIL, "status": "ACTIVE", "groups": ["Everybody"] }),
                json!({ "userId": COLLEAGUE, "firstName": "Ash", "lastName": "Hill", "username": "ash@example.invalid", "status": "INVITED", "groups": ["Lake only"] }),
            ],
            groups: vec![group("made-up-group-1", "Everybody", true), group(GROUP, "Lake only", false)],
            choices: json!({ "notificationsEnabled": true, "deviceOnline": false, "deviceOffline": true, "deviceDegraded": false, "emailEnabled": true, "inAppEnabled": true, "userId": "x" }),
            banners: vec![json!({ "bannerId": "banner-1", "titleText": "New", "bannerText": "Made up", "callToActionUrl": "https://made-up.example.invalid/new" })],
            links: vec![json!({ "id": "link-1", "name": "Rack drawing", "url": "https://made-up.example.invalid/rack.pdf", "type": "file", "isFavorite": true, "dateModified": "2026-01-02T03:04:05Z", "locationId": MAIN })],
            lynk: json!({ "deviceName": "Den Lynk", "webPagePort": 80, "interfaces": [{ "name": "eth0", "ipAddress": "192.0.2.60", "dhcpEnabled": true }] }),
        }
    }
}

impl Stand {
    /// The mixer of Main House answers, and there are a home amplifier, a MoIP system, a TV, a Lynk speaker and a Lutron bridge.
    pub fn entertainment(&self) {
        self.device(AMP, |d| d["connectionState"] = json!("STATE1"));
        self.change(|w| {
            if w.devices.iter().any(|d| d["deviceId"] == MOIP) {
                return;
            }
            w.devices.push(device(HOME_AMP, 0x51, "Den Amplifier", "RYFF", "EX-RYFF", "STATE1"));
            let mut m = device(MOIP, 0x52, "Picture Rack", "MOIP", "EX-MOIP", "STATE1");
            m["moipSystemManagement"] = json!({ "moipDeviceId": MOIP });
            w.devices.push(m);
            let mut t = device(TV, 0x53, "Patio TV", "TELEVISION", "EX-TV", "STATE1");
            t["settings"] = json!([{ "settingName": "pictureMode", "valueMetaData": [{ "value": "day", "label": "Day" }, { "value": "night", "label": "Night" }] }]);
            w.devices.push(t);
            w.devices.push(device(LYNK, 0x54, "Den Lynk", "OTHER", "EX-LYNK", "STATE1"));
            w.devices.push(device(LUTRON, 0x55, "Lutron Bridge", "LUTRON_BRIDGE", "EX-L", "STATE1"));
        });
    }
    /// One answer of the gear.
    pub fn sound(&self, key: &str) -> Value {
        let mut out = Value::Null;
        self.change(|w| out = w.rest.av[key].clone());
        out
    }
}

/// The calls of `v1/users/` that go out before there is a token.
pub(super) fn before_the_token(path: &str) -> bool {
    ["v1/users/login", "v1/users/mfasendtoken", "v1/users/mfaverifytoken", "v1/users/forgotpassword", "v1/users/forgotpasswordcomplete", "v1/users/accepttermsofservice", "v1/termsofservice", "v1/privacypolicy"].contains(&path)
}

/// A new value into the one of a list with this number.
fn into(l: &mut Value, k: &str, id: &Value, at: &str, v: &Value) -> bool {
    match l.as_array_mut().into_iter().flatten().find(|x| x[k] == *id) {
        Some(x) => {
            x[at] = v.clone();
            true
        }
        None => false,
    }
}
fn merge(old: &mut Value, new: &Value, but: &[&str]) {
    for (k, v) in new.as_object().into_iter().flatten().filter(|(k, _)| !but.contains(&k.as_str())) {
        old[k] = v.clone();
    }
}
/// The page sends the whole record back: every field it had, and its number.
fn all_of(old: &Value, b: &Value, more: &[&str]) -> bool {
    let (Some(o), Some(b)) = (old.as_object(), b.as_object()) else { return false };
    o.keys().all(|k| b.contains_key(k)) && b.keys().all(|k| o.contains_key(k) || more.contains(&k.as_str())) && more.iter().all(|k| b.contains_key(*k))
}

fn home_amp(av: &mut BTreeMap<String, Value>, path: &str, v: &Value) -> bool {
    let last = path.rsplit('/').next().unwrap_or("");
    match path {
        "outputs/testToneEnabled" => only(v, &["bindingId", "testToneEnabled"]) && v["testToneEnabled"].is_boolean(),
        "outputs/videoResolution" => only(v, &["bindingId", "videoResolution"]) && into(&mut av.get_mut("outputsV2").unwrap()["hdmi"], "currentBindingId", &v["bindingId"], last, &v[last]),
        "outputs/room" => only(v, &["bindingId", "roomId"]) && into(&mut av.get_mut("outputsV2").unwrap()["outputs"], "currentBindingId", &v["bindingId"], "roomId", &v["roomId"]),
        "outputs/defaultVolume" => only(v, &["bindingId", "value"]) && into(&mut av.get_mut("outputsV2").unwrap()["outputs"], "currentBindingId", &v["bindingId"], last, &v["value"]),
        _ if path.starts_with("outputs/") => only(v, &["bindingId", last]) && into(&mut av.get_mut("outputsV2").unwrap()["outputs"], "currentBindingId", &v["bindingId"], last, &v[last]),
        "triggers" => {
            if only(v, &["trigger", "assignment"]) {
                av.get_mut("outputsV2").unwrap()["outputs"][0]["trigger"]["assignment"] = v["assignment"].clone();
                return into(&mut av.get_mut("triggers").unwrap()["triggers"], "index", &v["trigger"], "assignment", &v["assignment"]);
            }
            false
        }
        "audioQuality" => {
            av.get_mut("audioQuality").unwrap()["current"] = v.clone();
            v.is_string()
        }
        "inputs/hdmiarc" => {
            av.get_mut("inputs").unwrap()["inputs"][0]["arc"]["currentValue"] = v.clone();
            v.is_string()
        }
        "inputs/hdmicec" => {
            av.get_mut("inputs").unwrap()["inputs"][0]["cec"] = v.clone();
            v.is_boolean()
        }
        "inputs/tvaudio" => {
            av.get_mut("inputs").unwrap()["tvAudio"]["currentBindingId"] = v["bindingId"].clone();
            only(v, &["bindingId", "bindingClass", "enabled"]) && v["enabled"] == true
        }
        "inputs/name" => only(v, &["bindingId", "bindingClass", "name"]) && into(&mut av.get_mut("inputs").unwrap()["inputs"], "currentBindingId", &v["bindingId"], "name", &v["name"]),
        _ if path.starts_with("inputs/") => only(v, &["bindingId", last]) && into(&mut av.get_mut("inputs").unwrap()["inputs"], "currentBindingId", &v["bindingId"], last, &v[last]),
        "speaker/gain" | "speaker/distance" => {
            let c = v["channel"].as_str().unwrap_or("").to_string();
            av.get_mut("speaker").unwrap()[0][last][&c] = v[last].clone();
            only(v, &[last, "channel", "output"]) && v["output"] == 0
        }
        "irLearnArm" => {
            let s = av.get_mut("irState").unwrap();
            (s["armed"], s["armedFunction"]) = (json!(true), v["function"].clone());
            only(v, &["function"])
        }
        "roomEQ/defaultDolbyMode" | "roomEQ/defaultRyffDolbyMode" => {
            av.get_mut("roomEQ").unwrap()[last]["currentValue"] = v.clone();
            v.is_string()
        }
        _ if path.contains("/band/") => {
            let list = av.get_mut(path.split('/').next().unwrap()).unwrap();
            let r = if list.is_array() { &mut list[0] } else { list };
            let n = v["index"].as_u64().unwrap_or(9) as usize;
            let good = only(v, &["index", "output", last]) && r["bands"].as_array().is_some_and(|b| n < b.len());
            if good {
                r["bands"][n][last] = v[last].clone();
            }
            good
        }
        _ if path.starts_with("toneControl/shelf/") => {
            let s = v["shelf"].as_str().unwrap_or("").to_string();
            av.get_mut("toneControl").unwrap()[0][&s][last] = v[last].clone();
            only(v, &["output", "shelf", last]) && ["lowshelf", "highshelf"].contains(&s.as_str())
        }
        _ => {
            let Some(r) = av.get_mut(path.split('/').next().unwrap()) else { return false };
            let r = if r.is_array() { &mut r[0] } else { r };
            let r = if path.contains("/crossover/") { &mut r["crossover"] } else { r };
            let good = only(v, &["output", last]) && r.get(last).is_some();
            r[last] = v[last].clone();
            good
        }
    }
}

/// `None`: no such call of the mixer, the MoIP system or the TV. The number of the device was looked at.
fn other_gear(av: &mut BTreeMap<String, Value>, method: &str, path: &str, b: &Value) -> Option<bool> {
    let n = |k: &str| b[k].to_string().trim_matches('"').to_string();
    let bands = ["enabled", "frequency", "filter", "gain", "q"];
    Some(match (method, path) {
        ("POST", "v1/ebms/zone") => {
            let l = &mut av.get_mut("v1/ebms/zones").unwrap()["zones"];
            // Only what changes goes along.
            let k: Vec<String> = b.as_object()?.keys().filter(|k| !["deviceId", "id"].contains(&k.as_str())).cloned().collect();
            k.len() == 1 && into(l, "id", &b["id"], &k[0], &b[&k[0]])
        }
        ("POST", "v1/ebms/source") => {
            let r = av.get_mut(&format!("{path}?{}", n("id")))?;
            let good = all_of(r, b, &["deviceId", "id"]);
            merge(r, b, &["deviceId", "id"]);
            let (id, name) = (b["id"].clone(), b["name"].clone());
            good && into(&mut av.get_mut("v1/ebms/sources").unwrap()["sources"], "id", &id, "name", &name)
        }
        ("PUT", "v1/ebms/moiprx") => {
            let r = av.get_mut(&format!("{path}?{}", n("id")))?;
            r["mac"] = b["mac"].clone();
            only(b, &["deviceId", "id", "mac"])
        }
        ("PUT", "v1/ebms/input") => {
            let r = &mut av.get_mut("v1/ebms/inputs").unwrap()["inputs"][0];
            merge(r, b, &["deviceId"]);
            only(b, &["deviceId", "ch", "inputname", "pre_gain", "pre_mute"])
        }
        ("PUT", "v1/ebms/inputsensitivity") => {
            av.get_mut(&format!("{path}?{}", n("ch")))?["inputSensitivity"] = b["inputSensitivity"].clone();
            only(b, &["deviceId", "ch", "inputSensitivity"])
        }
        ("PUT", "v1/ebms/inputoutput") => {
            av.get_mut(&format!("{path}?{}/{}", n("inputCh"), n("outputCh")))?["gain"] = b["gain"].clone();
            only(b, &["deviceId", "inputCh", "outputCh", "gain"]) && (b["gain"] == 0 || b["gain"] == -100)
        }
        ("PUT", "v1/ebms/output") => {
            let r = av.get_mut(&format!("{path}?{}", n("ch")))?;
            let good = all_of(r, b, &["deviceId", "ch"]);
            merge(r, b, &["deviceId", "ch"]);
            good
        }
        ("PUT", "v1/ebms/zonebiquad" | "v1/ebms/sourcebiquad" | "v1/ebms/outputbiquad") => {
            let k = if path.contains("zone") { "zoneId" } else if path.contains("source") { "sourceId" } else { "outputId" };
            let i = b["biquadId"].as_u64()? as usize;
            let r = &mut av.get_mut(&format!("{path}?{}", n(k)))?[i];
            merge(r, b, &["deviceId", k, "biquadId"]);
            only(b, &["deviceId", k, "biquadId", bands[0], bands[1], bands[2], bands[3], bands[4]])
        }
        ("POST", "v1/ebms/mix") => {
            let r = &mut av.get_mut("v1/ebms/mixes").unwrap()["mixes"][0];
            let good = only(b, &["deviceId", "mix"]) && all_of(r, &b["mix"], &[]);
            *r = b["mix"].clone();
            good
        }
        ("PUT", "v1/ebms/preset") => {
            let r = av.get_mut(&format!("{path}?{}", n("presetId")))?;
            merge(r, b, &["deviceId", "presetId"]);
            only(b, &["deviceId", "presetId", "eqEnabled", "biquads", "crossover"])
        }
        ("POST", "v1/ebms/scene" | "v1/ebms/messages") => {
            let k = if path.ends_with("scene") { "scenes" } else { "messages" };
            let l = av.get_mut(&format!("v1/ebms/{k}")).unwrap()[k].as_array_mut()?;
            let Some(r) = l.iter_mut().find(|r| r["id"] == b["id"]) else {
                // A new announcement: the next number, and every zone goes along.
                let good = k == "messages" && only(b, &["deviceId", "isActive", "id", "order", "name", "preDelay", "postDelay", "ducking", "repeats", "playbackZones", "audioEntities"]) && b["playbackZones"].as_array()?.len() == 2;
                let mut new = json!({});
                merge(&mut new, b, &["deviceId"]);
                l.push(new);
                return Some(good);
            };
            let good = all_of(r, b, &["deviceId"]);
            merge(r, b, &["deviceId"]);
            good
        }
        ("POST", "v1/ebms/audiofiles") => {
            let l = av.get_mut(path)?["audioFiles"].as_array_mut()?;
            l.push(json!({ "id": 7, "name": b["audioFile"]["name"] }));
            only(b, &["deviceId", "audioFile"]) && b["audioFile"]["type"] == "audio/wav"
        }
        ("PUT", "v1/moip/unit") => {
            let r = av.get_mut(path)?;
            r["settings"]["zoneconfig"] = b["settings"]["zoneconfig"].clone();
            only(b, &["deviceId", "unitId", "settings"]) && b["unitId"] == r["id"] && only(&b["settings"], &["zoneconfig"])
        }
        ("POST", "v1/ebms/runscene") => only(b, &["deviceId", "id"]),
        ("PUT", "v1/ebms/message/start") => only(b, &["deviceId", "messageId"]),
        ("PUT", "v1/ebms/message/stop") => only(b, &["deviceId"]),
        ("DELETE", "v1/ebms/audiofiles") => {
            av.get_mut(path)?["audioFiles"].as_array_mut()?.retain(|f| f["id"] != b["id"]);
            only(b, &["deviceId", "id"])
        }
        ("POST", "v1/ebms/priorities") => {
            let r = av.get_mut(&format!("{path}?{}", n("zoneId")))?;
            let good = only(b, &["deviceId", "zoneId", "priorities"]) && r["priorities"].as_array()?.len() == b["priorities"].as_array()?.len();
            r["priorities"] = b["priorities"].clone();
            good
        }
        ("DELETE", "v1/ebms/priority") => {
            av.get_mut(&format!("v1/ebms/priorities?{}", n("zoneId")))?["priorities"].as_array_mut()?.retain(|f| f["id"] != b["priorityId"]);
            only(b, &["deviceId", "priorityId", "zoneId"])
        }
        ("POST", "v1/ebms/remote" | "v1/ebms/bluetooth" | "v1/ebms/xlr" | "v1/ebms/credentials") => {
            let r = av.get_mut(path)?;
            let good = all_of(r, b, &["deviceId"]);
            merge(r, b, &["deviceId"]);
            good
        }
        ("POST", "v1/ebms/spldatareadrate") => {
            let r = &mut av.get_mut(path)?["linkedDspZones"][0];
            let good = all_of(r, b, &["deviceId"]);
            merge(r, b, &["deviceId"]);
            good
        }
        ("PUT", "v1/ebms/networkkey") => {
            av.get_mut(path)?["networkKey"] = b["networkKey"].clone();
            only(b, &["deviceId", "networkKey", "saveToLocation"])
        }
        ("PUT", "v1/moip/group_rx") => {
            let l = &mut av.get_mut("v1/moip/receivers").unwrap()["receivers"];
            match b.get("associations") {
                Some(a) => only(b, &["deviceId", "endpointId", "associations"]) && only(a, &["paired_tx"]) && into(l, "endpointId", &b["endpointId"], "pairedTx", &a["paired_tx"]),
                None => only(b, &["deviceId", "endpointId", "settings"]) && only(&b["settings"], &["name", "index"]) && into(l, "endpointId", &b["endpointId"], "name", &b["settings"]["name"]),
            }
        }
        ("PUT", "v1/moip/group_tx") => only(b, &["deviceId", "endpointId", "type", "settings"]) && only(&b["settings"], &["name", "index"]) && into(&mut av.get_mut("v1/moip/transmitters").unwrap()["transmitters"], "groupId", &b["endpointId"], "name", &b["settings"]["name"]),
        ("POST", "v1/moip/vidwall") => {
            let l = av.get_mut(path)?["vidwall"].as_array_mut()?;
            l.push(json!({ "id": 32, "settings": { "name": b["settings"]["name"], "index": 1 }, "associations": { "paired_tx": 0 } }));
            only(b, &["deviceId", "associations", "settings"]) && only(&b["associations"], &["group_rx"]) && only(&b["settings"], &["name", "width", "height"])
        }
        ("PUT", "v1/moip/vidwall") => {
            let r = av.get_mut(path)?["vidwall"].as_array_mut()?.iter_mut().find(|r| r["id"] == b["vidwallId"])?;
            let k = if b.get("associations").is_some() { "associations" } else { "settings" };
            merge(&mut r[k], &b[k], &[]);
            only(b, &["deviceId", "vidwallId", k])
        }
        ("DELETE", "v1/moip/vidwall") => {
            av.get_mut(path)?["vidwall"].as_array_mut()?.retain(|r| r["id"] != b["vidwallId"]);
            only(b, &["deviceId", "vidwallId"])
        }
        ("PUT", "v1/moip/audio_rx") => {
            let r = &mut av.get_mut(&format!("{path}?{}", n("endpointId")))?["settings"];
            for (k, v) in b["settings"].as_object()? {
                if k == "sub" { merge(&mut r["sub"], v, &[]) } else { r[k] = v.clone() }
            }
            only(b, &["deviceId", "endpointId", "settings"]) && b["settings"].as_object()?.len() == 1
        }
        ("PUT", "v1/moip/audio_rx/channel") => {
            av.get_mut(&format!("{path}?{}/{}", n("endpointId"), n("channelId")))?["volume_offset"] = b["volume_offset"].clone();
            only(b, &["deviceId", "endpointId", "channelId", "volume_offset"])
        }
        ("PUT", "v1/moip/audio_rx/mainbiquad") => {
            av.get_mut(&format!("{path}?{}/{}", n("endpointId"), n("biquadId")))?["gain"] = b["gain"].clone();
            only(b, &["deviceId", "endpointId", "biquadId", "freq", "q", "gain", "type"])
        }
        ("PUT", "v1/moip/speakerpreset") => {
            let c = b["channelIds"][0].as_str()?.to_string();
            merge(av.get_mut(&format!("{path}?{}/{c}", n("endpointId")))?, b, &["deviceId", "endpointId", "channelIds", "family"]);
            only(b, &["deviceId", "endpointId", "channelIds", "family", "brand", "speakerName"])
        }
        ("POST", "v1/moip/audio_profile") => {
            let l = av.get_mut("v1/moip/audio_profiles_detail").unwrap()["profiles"].as_array_mut()?;
            l.push(json!({ "id": 52, "name": b["name"], "channels": b["channels"] }));
            only(b, &["deviceId", "name", "channels"])
        }
        ("PUT", "v1/moip/audio_profile") => {
            let r = &mut av.get_mut("v1/moip/audio_profiles_detail").unwrap()["profiles"][0];
            r["channels"] = b["channels"].clone();
            only(b, &["deviceId", "profileId", "name", "channels"])
        }
        ("POST", "v1/sunbrite/mute" | "v1/sunbrite/picturemode") => {
            let k = if path.ends_with("mute") { "mute" } else { "pictureMode" };
            av.get_mut("v1/sunbrite/status").unwrap()["response"][k] = b[k].clone();
            only(b, &["deviceId", k])
        }
        _ => return None,
    })
}

/// A form with one file in it, as a browser sends it: the file by its name, its kind and how many bytes it has.
pub(super) fn form(b: &[u8]) -> Option<Value> {
    let s: String = b.iter().map(|b| *b as char).collect();
    let mark = s.lines().next()?.strip_prefix("--")?.to_string();
    let mut out = json!({});
    for part in s.split(&format!("--{mark}")).skip(1).filter(|p| !p.starts_with("--")) {
        let (head, inside) = part.strip_prefix("\r\n")?.strip_suffix("\r\n")?.split_once("\r\n\r\n")?;
        let word = |k: &str| head.split(&format!("; {k}=\"")).nth(1).and_then(|r| r.split('"').next()).map(str::to_string);
        out[word("name")?] = match word("filename") {
            Some(f) => json!({ "name": f, "type": head.split("Content-Type: ").nth(1)?, "size": inside.chars().count() }),
            None => json!(inside),
        };
    }
    Some(out)
}

/// `None`: not one of these calls.
pub(super) fn answer(w: &mut World, method: &str, path: &str, query: &dyn Fn(&str) -> String, body: &Value) -> Option<Answer> {
    let ok = |mut v: Value| {
        v["message"] = message(200, "")["message"].clone();
        Some(Answer::Json(200, v))
    };
    let bad = |why: &str| Some(Answer::Json(400, message(400, why)));
    let done = |good: bool| if good { ok(json!({})) } else { bad("the form") };
    let parts: Vec<&str> = path.split('/').collect();
    let ids = || body["ids"].as_array().cloned().unwrap_or_default();
    match (method, parts.as_slice()) {
        // ---- the home amplifier
        ("GET", ["v1", "ryff", HOME_AMP, "audio", "status"]) => return ok(json!({ "playing": "radio" })),
        ("GET", ["v1", "ryff", HOME_AMP, "accessories"]) => return ok(json!({ "accessories": [{ "name": "EX-SUB" }] })),
        ("GET", ["v1", "ryff", HOME_AMP, "settings", k]) => return match w.rest.av.get(*k) { Some(v) => ok(json!({ "setting": { "value": v } })), None => bad("setting") },
        ("PUT", ["v1", "ryff", HOME_AMP, "settings", "irLearnCancel"]) => {
            w.rest.av.get_mut("irState").unwrap()["armed"] = json!(false);
            return done(*body == json!({}));
        }
        ("PUT", [v, "ryff", HOME_AMP, "settings", rest @ ..]) => {
            let p = rest.join("/");
            if (*v == "v2") != (p == "outputs/defaultVolume") || !only(body, &["setting"]) || !only(&body["setting"], &["value"]) {
                return bad("the envelope");
            }
            return done(home_amp(&mut w.rest.av, &p, &body["setting"]["value"]));
        }
        _ => {}
    }
    let gear = [("v1/ebms/", AMP), ("v1/moip/", MOIP), ("v1/sunbrite/", TV), ("v1/switch/getmoipacl", MOIP), ("v1/audio/", "")].iter().find(|g| path.starts_with(g.0) && path != "v1/moip/rebootdevice").map(|g| g.1);
    if let Some(id) = gear {
        let named = if method == "GET" { query("deviceId") } else { body["deviceId"].as_str().unwrap_or("").to_string() };
        if named != id || !id.is_empty() && !w.devices.iter().any(|d| d["deviceId"] == id && d["connectionState"] == "STATE1") {
            return Some(Answer::Json(404, message(404, "")));
        }
        if method != "GET" {
            let was = w.rest.av.clone();
            return match other_gear(&mut w.rest.av, method, path, body) {
                Some(true) => ok(json!({})),
                // Refused, so nothing is different.
                _ => {
                    w.rest.av = was;
                    bad("the form")
                }
            };
        }
        if path == "v1/moip/video_tx/preview" {
            return ok(json!({ "image": "TUFERS1VUA==" }));
        }
        let item: Vec<String> = ["zoneId", "sourceId", "outputId", "presetId", "id", "inputCh", "outputCh", "ch", "endpointId", "channelId"].iter().map(|k| query(k)).filter(|v| !v.is_empty()).collect();
        let band = query("biquadId");
        let item = if path == "v1/moip/audio_rx/mainbiquad" { format!("{}/{band}", item.join("/")) } else { item.join("/") };
        let v = w.rest.av.get(&format!("{path}?{item}")).or_else(|| w.rest.av.get(path));
        return match v {
            Some(v) if path.starts_with("v1/ebms/") && !band.is_empty() => ok(v[band.parse::<usize>().unwrap_or(99)].clone()),
            Some(v) => ok(v.clone()),
            None => Some(Answer::Json(404, message(404, ""))),
        };
    }
    let r = &mut w.rest;
    match (method, parts.as_slice()) {
        // ---- the customer's app
        ("GET", ["v1", "connect", "ovrcconnectusers"]) => ok(json!({ "items": if query("customerId") == LAKE { r.app.clone() } else { Vec::new() } })),
        ("GET", ["v1", "connect", "users"]) => ok(json!({ "items": r.app.iter().filter(|p| p["id"] == query("connectUserId")).collect::<Vec<_>>() })),
        ("PUT", ["v1", "connect", "ovrcconnectusers"]) => {
            let Some(p) = r.app.iter_mut().find(|p| p["id"] == body["connectUserId"]) else { return bad("person") };
            merge(p, body, &["connectUserId"]);
            done(only(body, &["connectUserId", "allLocations", "locations", "applications"]))
        }
        ("PUT", ["v1", "connect", "users"]) => {
            let Some(p) = r.app.iter_mut().find(|p| p["id"] == body["connectUserId"]) else { return bad("person") };
            (p["firstName"], p["lastName"], p["name"], p["status"]) = (Value::Null, Value::Null, body["name"].clone(), body["status"].clone());
            done(only(body, &["connectUserId", "name", "email", "password", "status"]) && body["password"].is_null())
        }
        ("POST", ["v1", "connect", "adduser"]) => {
            if !only(body, &["username", "applications", "customerId", "locationsAccess"]) || !only(&body["locationsAccess"], &["allLocations", "locations"]) {
                return bad("the form");
            }
            r.app.push(json!({ "id": "made-up-person-2", "email": body["username"], "status": "INVITED", "allLocations": body["locationsAccess"]["allLocations"], "locations": body["locationsAccess"]["locations"], "applications": body["applications"] }));
            ok(json!({}))
        }
        ("POST", ["v1", "connect", "inviteresend"]) => done(only(body, &["ovrcConnectUserId"])),
        ("DELETE", ["v1", "connect", "users"]) => {
            r.app.retain(|p| !ids().contains(&p["id"]));
            done(only(body, &["ids"]))
        }
        ("GET", ["v1", "connect", "activities"]) => ok(json!({ "items": [{ "dateTime": "2026-01-02T03:04:05Z", "display": "TV is stuck was pressed", "details": { "name": "Reed Lake" } }] })),
        ("GET", ["v1", "connect", "devices"]) => ok(json!({ "items": [{ "deviceId": WATTBOX, "deviceName": "Rack WattBox", "actions": { "commands": ["REBOOT_OUTLET"] } }, { "deviceId": super::SWITCH, "deviceName": "Rack Switch", "actions": { "commands": ["REBOOT"] } }] })),
        ("GET", ["v1", "connect", "commands"]) => ok(json!({ "items": r.buttons.iter().filter(|b| b["locationId"] == query("locationId")).collect::<Vec<_>>() })),
        ("POST" | "PUT", ["v1", "connect", "commands"]) => {
            let new = method == "POST";
            let f = ["locationId", "name", "icon", "delayAfterRun", "steps", "replaceIfExists", "commandId"];
            if !only(body, &f[..if new { 6 } else { 7 }]) || body["replaceIfExists"] == new {
                return bad("the form");
            }
            let mut b = body.clone();
            b.as_object_mut().unwrap().remove("replaceIfExists");
            if new {
                (b["commandId"], b["displayOrder"]) = (json!("made-up-button-2"), json!(r.buttons.len()));
                r.buttons.push(b);
            } else {
                let Some(old) = r.buttons.iter_mut().find(|x| x["commandId"] == b["commandId"]) else { return bad("button") };
                merge(old, &b, &[]);
            }
            ok(json!({}))
        }
        ("PUT", ["v1", "connect", "commands", "reorder"]) => {
            let all = &mut json!(r.buttons);
            let good = only(body, &["commandId", "displayOrder"]) && into(all, "commandId", &body["commandId"], "displayOrder", &body["displayOrder"]);
            r.buttons = all.as_array().cloned().unwrap_or_default();
            done(good)
        }
        ("DELETE", ["v1", "connect", "commands"]) => {
            r.buttons.retain(|p| !ids().contains(&p["commandId"]));
            done(only(body, &["ids"]))
        }
        ("POST", ["v1", "connect", "commands", "run"]) => done(only(body, &["commandId"])),
        ("PUT", ["v1", "customers"]) if body["items"][0].get("hasCommandsEnabled").is_some() => done(only(body, &["items"]) && only(&body["items"][0], &["customerId", "hasCommandsEnabled"])),
        ("POST", ["v1", "customers", "data-requests"]) => done(only(body, &["customerId"])),
        // ---- his plan
        ("GET", ["v1", "systemsubscriptions"]) => ok(json!({ "items": [{ "sku": "C4-EX", "status": "active" }] })),
        ("GET", ["v1", "systemsubscriptions", "subscriptionPlan", _]) => ok(json!({ "name": "Made-up plan", "expirationDate": "2027-01-01" })),
        ("GET", ["v1", "locations", _, "legacy-subscriptions"]) => ok(json!({ "items": [] })),
        ("GET", ["v1", "accounts", "automation", "legacy-upgrades", _]) => ok(if r.up.is_null() { json!({}) } else { r.up.clone() }),
        ("POST", ["v1", "accounts", "automation", "legacy-upgrades"]) => {
            r.up = json!({ "inviteStatus": "SENT", "preselectedSubscription": body["preselectedSubscription"] });
            done(only(body, &["locationId", "excludeAssist", "preselectedSubscription"]))
        }
        ("PATCH", ["v1", "accounts", "automation", "legacy-upgrades", _]) => done(!r.up.is_null() && body["resendInvite"].is_boolean() && body.get("locationId").is_none()),
        ("POST", ["v1", "accounts", "automation", "x4-upgrades"]) => done(only(body, &["locationId", "preselectedSubscription"])),
        // ---- your people
        ("GET", ["v1", "users"]) => ok(json!({ "items": r.people })),
        ("GET", ["v1", "groups"]) => ok(json!({ "items": r.groups })),
        ("POST", ["v1", "customers", "locationaccessread"]) => if only(body, &["groupIds"]) { ok(json!({ "customers": [{ "name": "Lake House", "locations": 2 }] })) } else { bad("the form") },
        ("POST" | "PUT", ["v2", "groups"]) => {
            let mut b = body.clone();
            let own = b.as_object_mut()?.remove(if method == "POST" { "companyId" } else { "groupId" });
            let every = ["name", "description", "hasAdministrationActions", "hasDeleteActions", "hasSurveillanceActions", "hasAllCustomers", "userIds", "customerIds", "locationIds"];
            if own.is_none() || !every.iter().all(|k| b.get(*k).is_some()) || b.as_object()?.keys().any(|k| !every.contains(&k.as_str()) && k != "hasFirmwareUpdates") {
                return bad("the form");
            }
            let was = r.groups.iter().find(|g| Some(&g["groupId"]) == own.as_ref()).map(|g| g["name"].clone());
            for p in &mut r.people {
                let there = b["userIds"].as_array()?.contains(&p["userId"]);
                let l = p["groups"].as_array_mut()?;
                l.retain(|g| Some(g) != was.as_ref());
                if there {
                    l.push(b["name"].clone());
                }
            }
            b["customers"] = json!(b["customerIds"].as_array()?.iter().map(|c| json!({ "customerId": c, "hasAllLocations": true })).collect::<Vec<_>>());
            if method == "POST" {
                b["groupId"] = json!("made-up-group-3");
                r.groups.push(b);
            } else {
                *r.groups.iter_mut().find(|g| Some(&g["groupId"]) == own.as_ref())? = { b["groupId"] = own.clone()?; b };
            }
            ok(json!({}))
        }
        ("DELETE", ["v1", "groups"]) => {
            r.groups.retain(|p| !ids().contains(&p["groupId"]));
            done(only(body, &["ids"]))
        }
        ("POST", ["v1", "users", "addusercheck"]) => if only(body, &["username"]) { ok(json!({ "available": true })) } else { bad("the form") },
        ("POST", ["v1", "users", "resendinvite"]) => done(only(body, &["userId"])),
        ("GET", ["v1", "users", "generateactivationlink"]) => ok(json!({ "activationLink": WAY_IN })),
        ("PUT", ["v1", "users"]) if only(body, &["data"]) && only(&body["data"], &["userId", "firstName", "lastName"]) => {
            let Some(p) = r.people.iter_mut().find(|p| p["userId"] == body["data"]["userId"]) else { return bad("person") };
            merge(p, &body["data"], &[]);
            ok(json!({}))
        }
        ("DELETE", ["v1", "users"]) => {
            r.people.retain(|p| !ids().contains(&p["userId"]));
            done(only(body, &["ids"]))
        }
        ("POST", ["v1", "users", "transferownership"]) => done(only(body, &["newOwnerUserId", "transferOwnerToGroupIds"])),
        ("POST", ["v1", "accounts", "dealermapping"]) => done(only(body, &["username", "password"])),
        ("DELETE", ["v1", "accounts", "dealermapping"]) => done(only(body, &["username"])),
        // ---- you
        ("GET", ["v1", "users", "preferences"]) => ok(r.choices.clone()),
        ("POST", ["v1", "users", "preferences"]) => {
            merge(&mut r.choices, body, &[]);
            done(only(body, &["notificationsEnabled", "deviceOnline", "deviceOffline", "deviceDegraded", "emailEnabled", "inAppEnabled"]))
        }
        ("GET", ["v1", "users", "banners"]) => ok(json!({ "items": r.banners })),
        ("POST", ["v1", "users", "banners"]) => {
            r.banners.retain(|b| b["bannerId"] != body["bannerId"]);
            done(only(body, &["bannerId"]))
        }
        ("POST", ["v1", "users", "validatepassword"]) if only(body, &["password"]) => done(body["password"].as_str().is_some_and(|p| p.len() > 9)),
        ("POST", ["v1", "users", "changepassword"]) if only(body, &["oldPassword", "newPassword", "username"]) && body["oldPassword"] == w.password.as_str() && body["username"] == EMAIL => {
            w.password = body["newPassword"].as_str()?.into();
            ok(json!({}))
        }
        ("POST", ["v1", "users", "mfaconfirmsettings"]) => done(only(body, &["mfaCode"])),
        ("POST", ["v1", "users", "logout"]) => {
            // The token is dead from here on.
            w.token = "NONE-IS-GOOD".into();
            done(*body == json!({}))
        }
        ("POST", ["v1", "users", "forgotpassword"]) => done(only(body, &["username"])),
        ("POST", ["v1", "users", "forgotpasswordcomplete"]) if only(body, &["forgotPasswordId", "newPassword"]) && body["forgotPasswordId"] == "made-up-mail-1" => {
            w.password = body["newPassword"].as_str()?.into();
            ok(json!({}))
        }
        ("POST", ["v1", "users", "accepttermsofservice"]) if only(body, &["termsOfServiceId", "privacyPolicyId", "nextActionId"]) && body["termsOfServiceId"] == "terms-1" && body["privacyPolicyId"] == "privacy-1" && body["nextActionId"] == "TERMS-1" => Some(new_token(w, false)),
        ("GET", ["v1", "termsofservice"]) => ok(json!({ "items": [{ "termsOfServiceId": "terms-1", "html": "<style>p{color:red}</style><h1>Terms</h1><p>Made up &amp; short.</p>" }] })),
        ("GET", ["v1", "privacypolicy"]) => ok(json!({ "items": [{ "privacyPolicyId": "privacy-1", "html": "<p>Made up, too.</p>" }] })),
        // ---- your company
        ("PUT", ["v1", "companies"]) => {
            let m = body.as_object()?;
            let good = body["companyId"] == COMPANY && m.len() == 2 && m.keys().all(|k| ["companyId", "name", "contactName", "supportProfile1", "supportProfile2"].contains(&k.as_str())) && ["supportProfile1", "supportProfile2"].iter().all(|k| m.get(*k).is_none_or(|h| only(h, &["phone", "phoneExt", "email"])));
            if !good {
                return bad("the form");
            }
            if w.companies == json!([]) {
                w.companies = json!([{ "companyId": COMPANY }]);
            }
            merge(&mut w.companies[0], body, &[]);
            ok(json!({}))
        }
        ("GET", ["v1", "companies", "supportprofiles"]) => ok(json!({ "supportProfile1": { "phone": "555-0130", "phoneExt": "", "email": "help@example.invalid" }, "supportProfile2": null })),
        ("PUT", ["v1", "companies", "logo"]) => {
            if !only(body, &["file", "originalName", "type", "size"]) || !body["file"].as_str()?.starts_with("data:image/png;base64,iVBORw0KGg") {
                return bad("the form");
            }
            ok(json!({ "companyLogo": { "s3Url": "https://made-up.example.invalid/logo.png" } }))
        }
        ("DELETE", ["v1", "companies", "logo"]) => ok(json!({})),
        ("GET", ["v1", "reports", "customers"]) => {
            if !["Connect", "Assist", "Premium"].contains(&query("plan").as_str()) || query("month").parse::<u8>().ok()? > 11 {
                return bad("the form");
            }
            ok(json!({ "results": { "insights": [{ "systemId": "system-1", "customerName": "Lake House", "score": 9 }], "plan": { "total": 12, "new": 2, "canceled": 1 }, "ticket": { "total": 3 } } }))
        }
        ("GET", ["v1", "reports", "customers", "updateinfo"]) => ok(json!({ "lastUpdated": "2026-01-01" })),
        ("GET", ["v1", "reports", "customers", "download"]) => ok(json!({ "results": { "url": "https://made-up.example.invalid/report.pdf" } })),
        // ---- the rest of a house
        ("GET", ["v1", "locations", "linkedresources"]) => ok(json!({ "items": r.links.iter().filter(|l| l["locationId"] == query("locationId")).collect::<Vec<_>>() })),
        ("POST", ["v1", "locations", "linkedresources"]) => {
            let mut l = body.clone();
            l["id"] = json!("link-2");
            r.links.push(l);
            done(only(body, &["name", "url", "type", "locationId", "isFavorite"]))
        }
        ("PUT", ["v1", "locations", "linkedresources"]) => {
            let Some(l) = r.links.iter_mut().find(|l| l["id"] == body["id"]) else { return bad("link") };
            merge(l, body, &[]);
            done(only(body, &["id", "name", "type", "url", "locationId", "isFavorite"]))
        }
        ("DELETE", ["v1", "locations", "linkedresources"]) => {
            r.links.retain(|l| l["id"] != body["id"]);
            done(only(body, &["id", "locationId"]))
        }
        ("GET", ["v1", "bulbs", "prerequisites"]) => ok(json!({ "isReady": true })),
        ("GET", ["v1", "bulbs", "groups"]) => ok(json!({ "response": { "groups": [{ "id": "bulbs-1", "name": "Porch lights" }] } })),
        ("POST", ["v1", "bulbs", "devices", "flash"]) => done(only(body, &["locationId", "bulb_or_group_ids", "duration"]) && body["duration"] == 40),
        ("GET", ["v1", "lynk", _]) if query("deviceId") != LYNK => Some(Answer::Json(404, message(404, ""))),
        ("GET", ["v1", "lynk", "details"]) => ok(json!({ "model": "EX-LYNK" })),
        ("GET", ["v1", "lynk", "services"]) => ok(json!({ "services": [{ "name": "Radio", "enabled": true }] })),
        ("GET", ["v1", "lynk", "network"]) => ok(r.lynk.clone()),
        ("PUT", ["v1", "lynk", "network"]) => {
            let good = body["deviceId"] == LYNK && all_of(&r.lynk, body, &["deviceId"]);
            merge(&mut r.lynk, body, &["deviceId"]);
            done(good)
        }
        ("GET", ["v1", "lutron", "pairingstatus"]) if query("macAddress").replace("%3A", ":") == "00:0F:FF:00:00:55" => ok(json!({ "data": { "deviceId": "x" } })),
        ("POST", ["v1", "lutron", "remoteaccess"]) if only(body, &["deviceId"]) && body["deviceId"] == LUTRON => ok(json!({ "data": { "accessCode": LUTRON_CODE } })),
        _ => None,
    }
}
