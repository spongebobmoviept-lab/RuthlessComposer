//! Amplifiers, mixers, MoIP systems and TVs. `native/OVRC-FULL.md`, slice 10.
use super::control::{files, last, program, typed_yes};
use super::*;
use crate::KEY;
use c4_ctx::Run;

const FOUR: [&str; 4] = [HOME_AMP, AMP, MOIP, TV];

fn on() -> Desk {
    let d = Desk::on();
    d.stand.entertainment();
    d
}
async fn page(d: &Desk, id: &str, p: &str, item: &str) -> Value {
    d.ok("av_page", json!({ "device": id, "page": p, "item": item, "again": true })).await
}
fn item<'a>(v: &'a Value, k: &str) -> &'a Value {
    v["items"].as_array().unwrap().iter().find(|i| i["item"] == k).unwrap_or(&Value::Null)
}
fn field<'a>(v: &'a Value, i: &str, k: &str) -> &'a Value {
    item(v, i)["fields"].as_array().unwrap().iter().find(|f| f["key"] == k).unwrap_or(&Value::Null)
}
async fn set(d: &Desk, id: &str, p: &str, i: &str, k: &str, v: Value) -> (Value, Value) {
    typed_yes(d, "av_set", json!({ "device": id, "page": p, "item": i, "key": k, "value": v })).await
}
/// Something else than what stands there.
fn other(f: &Value) -> Option<Value> {
    let v = &f["value"];
    match f["kind"].as_str().unwrap() {
        "switch" => Some(json!(v != true)),
        "number" => Some(if v.as_f64() == f["from"].as_f64() { f["to"].clone() } else { f["from"].clone() }),
        "text" => Some(json!("Other name")),
        _ => f["choices"].as_array().unwrap().iter().map(|c| c["value"].clone()).find(|c| c != v),
    }
}

#[tokio::test]
async fn an_ai_sees_no_picture_and_no_password_and_deletes_nothing() {
    let d = on();
    let p = program(&d);
    d.stand.forget();
    for (op, a) in [
        ("av_set_own", json!({ "device": AMP, "page": "back", "item": "xlr", "key": "isPhantomPowerEnabled", "value": true })),
        ("av_delete", json!({ "device": AMP, "page": "scenes", "item": "0", "do": "delete" })),
        ("av_picture", json!({ "device": MOIP, "source": 11 })),
        ("av_secrets", json!({ "device": AMP })),
        ("av_sign_in_set", json!({ "device": AMP, "user": "x", "password_secret": "y" })),
        ("av_key_set", json!({ "device": AMP, "key_secret": "y" })),
        ("av_sound_new", json!({ "device": AMP, "file": "/x.wav" })),
    ] {
        assert_eq!(p.run(KEY, op, a, Run::ai(0)).await.unwrap_err().code, "person_only", "{op}");
    }
    assert!(d.stand.asked().is_empty());
    // The way around: the ops an AI may ask with do none of it either.
    for (op, a) in [
        ("av_set", json!({ "device": AMP, "page": "back", "item": "xlr", "key": "isPhantomPowerEnabled", "value": true })),
        ("av_set", json!({ "device": AMP, "page": "sources", "item": "0", "key": "phantomPower", "value": true })),
        ("av_set", json!({ "device": AMP, "page": "first", "item": "0:0", "key": "enabled", "value": false })),
        ("av_do", json!({ "device": AMP, "page": "scenes", "item": "0", "do": "delete" })),
        ("av_do", json!({ "device": MOIP, "page": "walls", "item": "31", "do": "delete" })),
        ("av_set", json!({ "device": MOIP, "page": "layout", "item": "zones", "key": "zones", "value": [] })),
    ] {
        assert_eq!(d.err(op, a).await.code, "person_only", "{op}");
    }
    assert!(d.changes().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_devices_of_a_house_and_their_pages() {
    let d = on();
    let v = d.ok("av", json!({ "location": MAIN })).await;
    let mut is: Vec<&str> = v["devices"].as_array().unwrap().iter().map(|x| x["is"].as_str().unwrap()).collect();
    is.sort();
    assert_eq!((is, &v["says"]), (vec!["Home amplifier", "Music mixer", "Outdoor TV", "Pictures over the network"], &json!("4 devices for sound and pictures.")));
    let v = d.ok("av_device", json!({ "device": AMP })).await;
    assert_eq!((v["pages"].as_array().unwrap().len(), &v["secrets"], &v["walls"], &v["back"]), (12, &json!(true), &json!(false), &Value::Null));
    assert_eq!(d.err("av_device", json!({ "device": SWITCH })).await.code, "bad_request");
    assert_eq!(d.err("av_page", json!({ "device": TV, "page": "zones" })).await.code, "bad_request");
    // Every page says something, and a page the device has nothing for says so.
    for id in FOUR {
        for p in d.ok("av_device", json!({ "device": id })).await["pages"].as_array().unwrap() {
            let v = page(&d, id, p["page"].as_str().unwrap(), "").await;
            assert!(v["known"] == true && !v["items"].as_array().unwrap().is_empty(), "{v}");
        }
    }
    d.stand.change(|w| _ = w.rest.av.remove("v1/ebms/mixes"));
    let v = page(&d, AMP, "mixes", "").await;
    assert!(v["known"] == false && v["says"].as_str().unwrap().contains("cannot do this"), "{v}");
    assert!(d.changes().is_empty(), "looking changes nothing");
}

/// Every setting there is, once: asked, sent the way OvrC's page sends it, read again, and put back.
/// The stand-in refuses a body with a field too many or too few.
#[tokio::test(start_paused = true)]
async fn every_setting_is_changed_and_put_back() {
    let d = on();
    let (mut n, mut own) = (0, 0);
    for id in FOUR {
        for p in d.ok("av_device", json!({ "device": id })).await["pages"].as_array().unwrap() {
            let p = p["page"].as_str().unwrap();
            let items: Vec<String> = page(&d, id, p, "").await["items"].as_array().unwrap().iter().map(|i| i["item"].as_str().unwrap().to_string()).collect();
            // "What goes first" has its rows below the zone that is open.
            let mut all = Vec::new();
            for i in items {
                all.extend(page(&d, id, p, &i).await["items"].as_array().unwrap().iter().filter(|x| x["item"].as_str().unwrap().starts_with(&i) && x["closed"] == false).cloned());
            }
            for x in all {
                let i = x["item"].as_str().unwrap();
                for f in x["fields"].as_array().unwrap() {
                    let at = format!("{p} {i} {}", f["key"]);
                    let new = other(f).unwrap_or_else(|| panic!("{at} has nothing to choose"));
                    let mut a = json!({ "device": id, "page": p, "item": i, "key": f["key"], "value": new });
                    let person = f["person"] == true;
                    let (q, v) = typed_yes(&d, if person { "av_set_own" } else { "av_set" }, a.clone()).await;
                    assert!(q["says"].as_str().unwrap().contains("instead of"), "{at}: {q}");
                    assert_eq!(v["done"], true, "{at}: {v}");
                    assert_eq!(last(&d).body.get("deviceId").is_none(), id == HOME_AMP, "{at}");
                    if person {
                        a["value"] = f["value"].clone();
                        typed_yes(&d, "av_set_own", a).await;
                        own += 1;
                    } else {
                        let (_, v) = typed_yes(&d, "av_back", json!({ "device": id })).await;
                        assert_eq!(v["done"], true, "{at}: {v}");
                    }
                    let now = page(&d, id, p, i).await;
                    let now = &field(&now, i, f["key"].as_str().unwrap())["value"];
                    assert!(*now == f["value"] || now.as_f64().is_some() && now.as_f64() == f["value"].as_f64(), "{at}: {now}");
                    n += 1;
                }
            }
        }
    }
    assert!(n > 200 && own == 7, "{n} settings, {own} for a person");
}

/// What goes out whole goes out whole: also what the page does not know.
#[tokio::test(start_paused = true)]
async fn a_whole_record_keeps_what_nobody_touched() {
    let d = on();
    set(&d, AMP, "sources", "0", "gain", json!(-6)).await;
    let b = last(&d).body;
    assert_eq!((&b["gain"], &b["other"], &b["phantomPower"], &b["id"]), (&json!(-6), &json!(7), &json!(false), &json!(0)));
    set(&d, AMP, "zones", "0", "gain", json!(-10)).await;
    assert_eq!(last(&d).body, json!({ "deviceId": AMP, "id": 0, "gain": -10 }));
    set(&d, HOME_AMP, "rooms", "4001", "volume", json!(40)).await;
    let a = last(&d);
    assert_eq!((a.call(), a.body), (format!("PUT v1/ryff/{HOME_AMP}/settings/outputs/volume"), json!({ "setting": { "value": { "bindingId": 4001, "volume": 40 } } })));
    set(&d, MOIP, "tvs", "22", "shows", json!(2)).await;
    assert_eq!(last(&d).body, json!({ "deviceId": MOIP, "endpointId": 22, "associations": { "paired_tx": 2 } }));
    // Too loud, not a choice, not there, or like that already.
    for (id, p, i, k, v, code) in [
        (HOME_AMP, "rooms", "4001", "volume", json!(81), "bad_request"),
        (HOME_AMP, "rooms", "4001", "volume", json!("loud"), "bad_request"),
        (AMP, "zones", "0", "gain", json!(1), "bad_request"),
        (AMP, "zones", "0", "source", json!(9), "bad_request"),
        (AMP, "zones", "0", "gain", json!(-10), "bad_request"),
        (AMP, "zones", "0", "nonsense", json!(1), "not_found"),
        (AMP, "zones", "9", "gain", json!(1), "not_found"),
        (TV, "tv", "tv", "pictureMode", json!("cinema"), "bad_request"),
    ] {
        let n = d.changes().len();
        assert_eq!(d.err("av_set", json!({ "device": id, "page": p, "item": i, "key": k, "value": v })).await.code, code, "{p} {i} {k}");
        assert_eq!(d.changes().len(), n);
    }
    // One that is not there now is not changed at all.
    d.stand.device(AMP, |x| x["connectionState"] = json!("STATE4"));
    d.ctx.invalidate("");
    assert_eq!(d.err("av_set", json!({ "device": AMP, "page": "zones", "item": "0", "key": "gain", "value": -1 })).await.status, 409);
}

#[tokio::test(start_paused = true)]
async fn the_test_tone_ends_by_itself() {
    let d = on();
    let (q, v) = typed_yes(&d, "av_do", json!({ "device": HOME_AMP, "page": "rooms", "item": "4001", "do": "tone" })).await;
    assert!(q["warnings"].to_string().contains("ends by itself") && v["says"].as_str().unwrap().contains("ended"), "{q} {v}");
    let tones: Vec<bool> = d.stand.changes().iter().map(|a| a.body["setting"]["value"]["testToneEnabled"].as_bool().unwrap()).collect();
    assert_eq!(tones, [true, false]);
    // The answer to the end is lost: once more, and when that is lost too, it says what to do.
    let d = on();
    let call = format!("PUT v1/ryff/{HOME_AMP}/settings/outputs/testToneEnabled");
    d.stand.lose(&call);
    let (_, v) = typed_yes(&d, "av_do", json!({ "device": HOME_AMP, "page": "rooms", "item": "4001", "do": "tone" })).await;
    assert!(d.stand.count(&call) >= 2 && last(&d).body["setting"]["value"]["testToneEnabled"] == false, "{v}");
    let (_, v) = typed_yes(&d, "av_do", json!({ "device": MOIP, "page": "sound", "item": "41", "do": "tone" })).await;
    assert!(v["says"].as_str().unwrap().contains("ended") && last(&d).body["settings"] == json!({ "test": { "enabled": false } }), "{v}");
}

#[tokio::test(start_paused = true)]
async fn what_a_mixer_does_and_what_is_deleted() {
    let d = on();
    for (p, i, act, call) in [("scenes", "0", "run", "POST v1/ebms/runscene"), ("messages", "0", "play", "PUT v1/ebms/message/start"), ("messages", "stop", "stop", "PUT v1/ebms/message/stop")] {
        let (_, v) = typed_yes(&d, "av_do", json!({ "device": AMP, "page": p, "item": i, "do": act })).await;
        assert!(v["sent"] == true && last(&d).call() == call, "{v}");
    }
    // The button of the remote, and stop.
    typed_yes(&d, "av_do", json!({ "device": HOME_AMP, "page": "remote", "item": "MUTE", "do": "learn" })).await;
    assert_eq!(last(&d).body["setting"]["value"], json!({ "function": "MUTE" }));
    typed_yes(&d, "av_do", json!({ "device": HOME_AMP, "page": "remote", "item": "stop", "do": "stop" })).await;
    assert_eq!(d.stand.sound("irState")["armed"], false);
    // Deleting: a person who types the name.
    assert!(item(&page(&d, AMP, "messages", "").await, "file:5")["acts"].as_array().unwrap().is_empty(), "a file a message plays stays");
    for (id, p, i, typed) in [(AMP, "scenes", "0", "Party"), (AMP, "messages", "file:6", "Sound file: old.mp3"), (AMP, "messages", "0", "Closing time"), (AMP, "first", "0:0", "Patio: number 1"), (MOIP, "walls", "31", "Bar wall")] {
        let a = json!({ "device": id, "page": p, "item": i, "do": "delete" });
        let q = detail(&d.err("av_delete", a.clone()).await);
        assert_eq!(q["type"], typed);
        assert_eq!(d.err("answer", json!({ "ask": q["ask"], "yes": true, "typed": "x" })).await.code, "wrong_name");
        let (_, v) = typed_yes(&d, "av_delete", a).await;
        assert_eq!(v["done"], true, "{p}: {v}");
        assert!(item(&page(&d, id, p, i).await, i).is_null());
    }
    // A scene is not deleted by OvrC, it is switched off, with all of it.
    let off = d.stand.changes().into_iter().find(|a| a.call() == "POST v1/ebms/scene").unwrap().body;
    assert_eq!((&off["isActive"], off["zoneConfigs"].as_array().unwrap().len()), (&json!(false), 1));
}

#[tokio::test(start_paused = true)]
async fn a_new_wall_and_a_new_profile() {
    let d = on();
    let (q, v) = typed_yes(&d, "av_wall_new", json!({ "device": MOIP, "name": "Two", "tvs": [21, 22], "wide": 2, "high": 1 })).await;
    assert!(q["says"].as_str().unwrap().contains("Den TV, Bar TV") && v["done"] == true, "{q} {v}");
    assert_eq!(last(&d).body["associations"], json!({ "group_rx": [21, 22] }));
    assert_eq!(d.err("av_wall_new", json!({ "device": MOIP, "name": "X", "tvs": [21, 22], "wide": 2, "high": 2 })).await.code, "bad_request");
    assert_eq!(d.err("av_wall_new", json!({ "device": MOIP, "name": "X", "tvs": [21, 99], "wide": 2, "high": 1 })).await.code, "not_found");
    assert_eq!(d.err("av_wall_new", json!({ "device": AMP, "name": "X", "tvs": [21, 22], "wide": 2, "high": 1 })).await.code, "bad_request");
    let (_, v) = typed_yes(&d, "av_profile_new", json!({ "device": MOIP, "name": "Loud", "from": "51" })).await;
    assert_eq!((&v["done"], &last(&d).body["channels"][0]["biquads"][0]["gain"]), (&json!(true), &json!(-2)));
    assert_eq!(d.err("av_profile_new", json!({ "device": MOIP, "name": "soft", "from": "51" })).await.code, "bad_request");
}

/// The mixer's sign-in, its key and the picture: shown to a person, once, and written nowhere.
#[tokio::test(start_paused = true)]
async fn what_is_secret_is_kept_nowhere() {
    let d = on();
    let v = d.ok("av_secrets", json!({ "device": AMP })).await;
    assert_eq!((&v["user"], &v["password"], &v["key"]), (&json!("admin"), &json!(MIXER_PASSWORD), &json!(MIXER_KEY)));
    assert_eq!(d.err("av_secrets", json!({ "device": MOIP })).await.code, "bad_request");
    let v = d.ok("av_picture", json!({ "device": MOIP, "source": 11 })).await;
    assert_eq!((&v["mime"], &v["data"]), (&json!("image/jpeg"), &json!("TUFERS1VUA==")));
    let (q, v) = typed_yes(&d, "av_sign_in_set", json!({ "device": AMP, "user": "boss", "password_secret": "MADE-UP-NEW-2" })).await;
    assert_eq!((&q["type"], &v["sent"]), (&json!("Patio Amplifier"), &json!(true)));
    assert_eq!(d.stand.sound("v1/ebms/credentials"), json!({ "username": "boss", "password": "MADE-UP-NEW-2" }));
    typed_yes(&d, "av_key_set", json!({ "device": AMP, "key_secret": "MADE-UP-NEW-3" })).await;
    assert_eq!(last(&d).body, json!({ "deviceId": AMP, "networkKey": "MADE-UP-NEW-3", "saveToLocation": false }));
    let all = files(d.dir.path());
    assert!([MIXER_PASSWORD, MIXER_KEY, "MADE-UP-NEW-2", "MADE-UP-NEW-3", "TUFERS1VUA"].iter().all(|s| !all.contains(s)));
    assert!(!q.to_string().contains("MADE-UP-NEW-2"));
}

#[tokio::test(start_paused = true)]
async fn the_rooms_of_a_moip_amplifier() {
    let d = on();
    let v = page(&d, MOIP, "layout", "").await;
    let info: Vec<&str> = item(&v, "zones")["info"].as_array().unwrap().iter().map(|i| i["value"].as_str().unwrap()).collect();
    assert_eq!(info, ["stereo with a powered subwoofer, speaker outputs 1 to 2", "4 of 6 speaker outputs, 2 of 3 subwoofer outputs"]);
    let f = field(&v, "zones", "zones");
    let labels: Vec<&str> = f["choices"].as_array().unwrap().iter().map(|c| c["label"].as_str().unwrap()).collect();
    assert!(labels.contains(&"one more: stereo") && labels.contains(&"without the last one (stereo with a powered subwoofer)"));
    assert!(!labels.iter().any(|l| l.contains("surround") || l.contains("as one")), "five outputs are not free, and only the big one couples two: {labels:?}");
    // Nothing else than what fits can be asked for.
    assert_eq!(d.err("av_set_own", json!({ "device": MOIP, "page": "layout", "item": "zones", "key": "zones", "value": ["2p1", "5p1"] })).await.code, "bad_request");
    let (q, _) = typed_yes(&d, "av_set_own", json!({ "device": MOIP, "page": "layout", "item": "zones", "key": "zones", "value": ["2p1", "2p0"] })).await;
    assert!(q.to_string().contains("The amplifier restarts"));
    assert_eq!((last(&d).call(), last(&d).body), ("PUT v1/moip/unit".into(), json!({ "deviceId": MOIP, "unitId": 7, "settings": { "zoneconfig": ["2p1", "2p0"] } })));
    let v = page(&d, MOIP, "layout", "").await;
    assert_eq!(field(&v, "zones", "zones")["value"], json!(["2p1", "2p0"]));
}

/// A WAV with nothing in it but how it was made.
fn sound(channels: u16, rate: u32, bits: u16) -> Vec<u8> {
    let mut b = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0".to_vec();
    b.extend(channels.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * channels as u32 * bits as u32 / 8).to_le_bytes());
    b.extend((channels * bits / 8).to_le_bytes());
    b.extend(bits.to_le_bytes());
    b.extend(b"data\x04\0\0\0\0\xff\r\n");
    b
}

#[tokio::test(start_paused = true)]
async fn a_sound_file_goes_on_the_mixer_and_an_announcement_plays_it() {
    let d = on();
    let at = |n: &str| d.dir.path().join(n);
    let good = sound(1, 48000, 16);
    std::fs::write(at("welcome.wav"), &good).unwrap();
    std::fs::write(at("cd.wav"), sound(2, 44100, 16)).unwrap();
    std::fs::write(at("song.mp3"), b"ID3 made up").unwrap();
    std::fs::write(at("long.wav"), vec![0; (1 << 20) + 1]).unwrap();
    for f in ["cd.wav", "song.mp3", "long.wav"] {
        assert_eq!(d.err("av_sound_new", json!({ "device": AMP, "file": at(f) })).await.code, "bad_request", "{f}");
    }
    assert!(d.changes().is_empty());
    let (_, v) = typed_yes(&d, "av_sound_new", json!({ "device": AMP, "file": at("welcome.wav") })).await;
    assert!(v["says"].as_str().unwrap().contains("is on the mixer"), "{v}");
    // Every byte of it arrives, as a form.
    let a = d.stand.asked().into_iter().rfind(|a| a.method == "POST" && a.path.ends_with("v1/ebms/audiofiles")).unwrap();
    assert_eq!(a.body, json!({ "deviceId": AMP, "audioFile": { "name": "welcome.wav", "type": "audio/wav", "size": good.len() } }));
    assert!(a.headers.iter().any(|h| h.0.eq_ignore_ascii_case("content-type") && h.1.starts_with("multipart/form-data; boundary=")));
    // The name is there now.
    assert_eq!(d.err("av_sound_new", json!({ "device": AMP, "file": at("welcome.wav") })).await.code, "bad_request");

    typed_yes(&d, "av_message_new", json!({ "device": AMP, "name": "Welcome", "file": 7, "zones": [1] })).await;
    let b = last(&d).body;
    assert_eq!((&b["id"], &b["order"], &b["audioEntities"]), (&json!(1), &json!(1), &json!([{ "order": 0, "audioFileId": 7, "volume": 0, "postGapDuration": 0 }])));
    assert_eq!(b["playbackZones"], json!([{ "zoneId": 0, "name": "Patio", "volume": 0, "enabled": false }, { "zoneId": 1, "name": "Pool", "volume": 0, "enabled": true }]));
    assert_eq!(item(&page(&d, AMP, "messages", "").await, "1")["title"], "Welcome");
    for (a, code) in [(json!({ "device": AMP, "name": "welcome", "file": 7, "zones": [1] }), "bad_request"), (json!({ "device": AMP, "name": "B", "file": 99, "zones": [1] }), "not_found"), (json!({ "device": AMP, "name": "B", "file": 7, "zones": [9] }), "not_found"), (json!({ "device": AMP, "name": "B", "file": 7, "zones": [] }), "bad_request")] {
        assert_eq!(d.err("av_message_new", a).await.code, code);
    }
}
