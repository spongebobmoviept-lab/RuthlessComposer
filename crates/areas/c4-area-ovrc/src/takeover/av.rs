//! Entertainment: the home amplifier, the music mixer, pictures over the network (MoIP) and a SunBrite TV.
//! `native/OVRC-FULL.md`, slice 10. Not tried on real gear.
//!
//! A page is made of what the device answers. Each setting carries the one request that changes it, with everything that has to
//! go along, so what is asked, what is sent and what is read afterwards cannot part.
use super::control::{label, plain};
use super::gear::for_a_person;
use super::step::Step;
use super::{first_time, is, layer, told, Todo as Any};
use crate::house::{kind, name, number, text, Place};
use crate::wire::{Id, Rest, Secret};
use crate::{now, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    Set { device: Id, page: &'static str, item: String, key: String, value: Value, person: bool },
    Back { device: Id },
    Do { device: Id, page: &'static str, item: String, act: String, gone: bool },
    Wall { device: Id, name: String, tvs: Vec<i64>, wide: i64, high: i64 },
    Profile { device: Id, name: String, from: String },
    Message { device: Id, name: String, file: i64, zones: Vec<i64> },
    Sound { device: Id, file: String },
    SignIn { device: Id, user: String, password: Secret },
    Key { device: Id, key: Secret, house: bool },
}

impl Todo {
    pub fn op(&self) -> &'static str {
        match self {
            Todo::Set { person: false, .. } => "av_set",
            Todo::Set { .. } => "av_set_own",
            Todo::Back { .. } => "av_back",
            Todo::Do { gone: false, .. } => "av_do",
            Todo::Do { .. } => "av_delete",
            Todo::Wall { .. } => "av_wall_new",
            Todo::Profile { .. } => "av_profile_new",
            Todo::Message { .. } => "av_message_new",
            Todo::Sound { .. } => "av_sound_new",
            Todo::SignIn { .. } => "av_sign_in_set",
            Todo::Key { .. } => "av_key_set",
        }
    }
    pub(super) fn device(&self) -> &Id {
        match self {
            Todo::Set { device, .. } | Todo::Back { device } | Todo::Do { device, .. } | Todo::Wall { device, .. } | Todo::Profile { device, .. } | Todo::Message { device, .. } | Todo::Sound { device, .. } | Todo::SignIn { device, .. } | Todo::Key { device, .. } => device,
        }
    }
    pub fn ids(&self) -> Vec<(&'static str, String)> {
        let mut out = vec![("device", self.device().to_string())];
        if let Todo::Set { page, .. } | Todo::Do { page, .. } = self {
            out.push(("page", page.to_string()));
        }
        out
    }
}

pub(super) fn from(op: &str, a: &Args) -> AreaResult<Option<Todo>> {
    let device = || Id::new(a.str("device")?);
    let item = || a.str_or("item", "").map(str::to_string);
    Ok(Some(match op {
        "av_set" | "av_set_own" => Todo::Set { device: device()?, page: page_of(a.str("page")?)?.key, item: item()?, key: a.str("key")?.into(), value: a.value("value")?.clone(), person: op == "av_set_own" },
        "av_back" => Todo::Back { device: device()? },
        "av_do" | "av_delete" => Todo::Do { device: device()?, page: page_of(a.str("page")?)?.key, item: item()?, act: a.str("do")?.into(), gone: op == "av_delete" },
        "av_wall_new" => {
            let (tvs, wide, high) = (a.list_i64("tvs")?, a.i64("wide")?, a.i64("high")?);
            if wide < 1 || high < 1 || tvs.len() as i64 != wide * high {
                return Err(bad("A wall of so many TVs across and down needs exactly that many TVs."));
            }
            Todo::Wall { device: device()?, name: label(a.str("name")?, 32)?, tvs, wide, high }
        }
        "av_profile_new" => Todo::Profile { device: device()?, name: label(a.str("name")?, 32)?, from: a.str("from")?.into() },
        "av_message_new" => {
            let zones = a.list_i64("zones")?;
            if zones.is_empty() {
                return Err(bad("Choose at least one zone that plays it."));
            }
            Todo::Message { device: device()?, name: label(a.str("name")?, 32)?, file: a.i64("file")?, zones }
        }
        "av_sound_new" => Todo::Sound { device: device()?, file: a.str("file")?.trim().into() },
        "av_sign_in_set" => Todo::SignIn { device: device()?, user: label(a.str("user")?, 64)?, password: secret(a.str("password_secret")?)? },
        "av_key_set" => Todo::Key { device: device()?, key: secret(a.str("key_secret")?)?, house: a.bool_or("house", false)? },
        _ => return Ok(None),
    }))
}

pub(super) fn bad(m: impl Into<String>) -> AreaError {
    AreaError::bad_request(m)
}
pub(super) fn secret(s: &str) -> AreaResult<Secret> {
    if s.trim().is_empty() || s.len() > 128 || s.chars().any(char::is_control) { Err(bad("It has 1 to 128 characters.")) } else { Ok(Secret::new(s)) }
}

// ------------------------------------------------------------------- what stands on a page

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fam {
    Amp,
    Mixer,
    Moip,
    Tv,
}
fn family(v: &Value) -> Option<Fam> {
    let k = kind(v).0.replace(['_', '-'], " ");
    Some(match k.as_str() {
        "RYFF" => Fam::Amp,
        "AMPLIFIER" => Fam::Mixer,
        "MOIP" | "MATRIX" | "AUDIO TRANSMITTER" | "AUDIO RECEIVER" | "VIDEO TRANSMITTER" | "VIDEO RECEIVER" => Fam::Moip,
        "TELEVISION" => Fam::Tv,
        _ => return None,
    })
}
fn word_of(f: Fam) -> &'static str {
    match f {
        Fam::Amp => "Home amplifier",
        Fam::Mixer => "Music mixer",
        Fam::Moip => "Pictures over the network",
        Fam::Tv => "Outdoor TV",
    }
}

struct Page {
    fam: Fam,
    key: &'static str,
    title: &'static str,
    says: &'static str,
}
const fn page(fam: Fam, key: &'static str, title: &'static str, says: &'static str) -> Page {
    Page { fam, key, title, says }
}
const PAGES: &[Page] = &[
    page(Fam::Amp, "rooms", "Rooms", "How loud each room plays, how loud it may get, and how it starts."),
    page(Fam::Amp, "inputs", "Inputs", "What is plugged in, and how loud and how late it comes."),
    page(Fam::Amp, "speakers", "Speakers", "The speaker model, how far each one is away, and how loud it is beside the others."),
    page(Fam::Amp, "sub", "Subwoofer", "How low the sound goes, and from which tone on the subwoofer takes over."),
    page(Fam::Amp, "tone", "Bass and treble", "Bass, treble and loudness."),
    page(Fam::Amp, "eq", "Room tuning", "Takes out what this room makes too loud or too quiet."),
    page(Fam::Amp, "remote", "Remote control", "Teaches the amplifier the buttons of a remote that is there."),
    page(Fam::Amp, "more", "Triggers and quality", "What switches on together with it, and how well it streams."),
    page(Fam::Mixer, "zones", "Zones", "How loud each part of the house plays, and what it plays."),
    page(Fam::Mixer, "sources", "Sources", "What is plugged in, and how loud it comes."),
    page(Fam::Mixer, "inputs", "Inputs", "The inputs at the back."),
    page(Fam::Mixer, "outputs", "Outputs", "The speakers and amplifiers at the back, and which input each one plays."),
    page(Fam::Mixer, "scenes", "Scenes", "One press sets many zones."),
    page(Fam::Mixer, "messages", "Announcements", "Messages it plays over the music."),
    page(Fam::Mixer, "first", "What goes first", "Which source pushes the music aside, and for how long."),
    page(Fam::Mixer, "mixes", "Mixes", "Sources that play together."),
    page(Fam::Mixer, "tuning", "Tuning", "The sound of an output, a source, a zone or a speaker preset, band by band."),
    page(Fam::Mixer, "wall", "Remote on the wall", "What the wired remote does."),
    page(Fam::Mixer, "back", "Bluetooth and microphone", "Pairing by touch, and power for a microphone."),
    page(Fam::Mixer, "noise", "Noise in the room", "How often it measures, and from when on it tells you."),
    page(Fam::Moip, "tvs", "TVs", "Which TV shows what."),
    page(Fam::Moip, "sources", "Sources", "What can be shown."),
    page(Fam::Moip, "walls", "Video walls", "TVs that show one picture together."),
    page(Fam::Moip, "sound", "Sound", "How loud each amplifier zone plays, and its bass and treble."),
    page(Fam::Moip, "layout", "Amplifier zones", "Which rooms a MoIP amplifier is split into, and how many speakers each one has."),
    page(Fam::Moip, "profiles", "Sound profiles", "Sound settings that can be used again."),
    page(Fam::Moip, "system", "The system", "What the system says about itself and its units."),
    page(Fam::Tv, "tv", "TV", "Sound, picture and what is plugged in."),
];
fn page_of(k: &str) -> AreaResult<&'static Page> {
    PAGES.iter().find(|p| p.key == k).ok_or_else(|| bad("There is no such page. av_device says which ones there are."))
}

#[derive(Clone, Debug)]
enum K {
    Flag,
    /// A switch that is something else for OvrC: what on is, and what off is.
    Switch(Value, Value),
    Num(f64, f64),
    Pick(Vec<(Value, String)>),
    Text(usize),
}
/// The one request that changes a setting: `body` as it goes out, with the new value put at `at`.
#[derive(Clone)]
struct Go {
    what: Rest,
    on: Vec<String>,
    body: Value,
    at: Vec<String>,
}
struct Field {
    key: String,
    label: String,
    kind: K,
    value: Value,
    go: Go,
    warn: &'static str,
    /// Only a person changes this one.
    person: bool,
}
impl Field {
    fn warn(mut self, w: &'static str) -> Field {
        self.warn = w;
        self
    }
    fn person(mut self) -> Field {
        self.person = true;
        self
    }
    fn words(&self, v: &Value) -> String {
        match (&self.kind, v) {
            (K::Flag, v) => if v == true { "on" } else { "off" }.into(),
            (K::Switch(on, _), v) => if v == on { "on" } else { "off" }.into(),
            (K::Pick(l), v) => l.iter().find(|x| same(&x.0, v)).map(|x| x.1.clone()).or_else(|| plain(v)).unwrap_or_else(|| "nothing".into()),
            (_, v) => plain(v).unwrap_or_else(|| "nothing".into()),
        }
    }
    fn told(&self) -> Value {
        let (word, from, to) = match &self.kind {
            K::Flag | K::Switch(..) => ("switch", None, None),
            K::Num(a, b) => ("number", Some(*a), Some(*b)),
            K::Pick(_) => ("choice", None, None),
            K::Text(m) => ("text", None, Some(*m as f64)),
        };
        let value = if let K::Switch(on, _) = &self.kind { json!(same(on, &self.value)) } else { self.value.clone() };
        let choices: Vec<Value> = if let K::Pick(l) = &self.kind { l.iter().map(|(v, w)| json!({ "value": v, "label": w })).collect() } else { Vec::new() };
        json!({ "key": self.key, "label": self.label, "kind": word, "value": value, "words": self.words(&self.value), "from": from, "to": to, "choices": choices, "person": self.person })
    }
    /// The new value as OvrC wants it, or what is wrong with it.
    fn new(&self, v: &Value) -> AreaResult<Value> {
        let wrong = |s: String| bad(format!("{}: {s}", self.label));
        match &self.kind {
            K::Flag => v.as_bool().map(Value::Bool).ok_or_else(|| wrong("give true or false.".into())),
            K::Switch(on, off) => v.as_bool().map(|b| if b { on.clone() } else { off.clone() }).ok_or_else(|| wrong("give true or false.".into())),
            K::Num(a, b) => {
                let n = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| n.is_finite() && (*a..=*b).contains(n)).ok_or_else(|| wrong(format!("give a number from {a} to {b}.")))?;
                let n = (n * 100.0).round() / 100.0;
                Ok(if n.fract() == 0.0 { json!(n as i64) } else { json!(n) })
            }
            K::Pick(l) => l.iter().find(|x| same(&x.0, v)).map(|x| x.0.clone()).ok_or_else(|| wrong(format!("choose one of: {}.", l.iter().map(|x| x.1.as_str()).collect::<Vec<_>>().join(", ")))),
            K::Text(m) => Ok(json!(label(v.as_str().unwrap_or(""), *m)?)),
        }
    }
}
/// 3 and 3.0 are the same volume.
fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 0.001,
        _ => a == b,
    }
}

struct Act {
    key: &'static str,
    label: String,
    says: String,
    warn: &'static str,
    go: Go,
    /// It deletes: a person only, who types the name.
    gone: bool,
    /// The same request with this in it ends it, some seconds later.
    end: Option<Value>,
    done: &'static str,
}
#[derive(Default)]
struct Item {
    key: String,
    title: String,
    /// It is read when somebody opens it.
    closed: bool,
    fields: Vec<Field>,
    acts: Vec<Act>,
    info: Vec<(String, String)>,
}
impl Item {
    fn new(key: impl Into<String>, title: impl Into<String>) -> Item {
        Item { key: key.into(), title: title.into(), ..Default::default() }
    }
    fn told(&self) -> Value {
        json!({
            "item": self.key, "title": self.title, "closed": self.closed,
            "fields": self.fields.iter().map(Field::told).collect::<Vec<_>>(),
            "acts": self.acts.iter().map(|a| json!({ "do": a.key, "label": a.label, "person": a.gone })).collect::<Vec<_>>(),
            "info": self.info.iter().map(|(k, v)| json!({ "label": k, "value": v })).collect::<Vec<_>>(),
        })
    }
}

fn at<'a>(v: &'a Value, path: &str) -> &'a Value {
    path.split('.').filter(|p| !p.is_empty()).fold(v, |v, p| match p.parse::<usize>() { Ok(n) if v.is_array() => &v[n], _ => &v[p] })
}
fn put(v: &mut Value, path: &[String], new: Value) {
    let mut v = v;
    for p in path {
        v = match (p.parse::<usize>(), v.is_array()) {
            (Ok(n), true) => &mut v[n],
            _ => &mut v[p.as_str()],
        };
    }
    match (v.as_object_mut(), new) {
        // A choice of more than one field: they go in beside what always goes along.
        (Some(old), Value::Object(new)) => old.extend(new),
        (_, new) => *v = new,
    }
}
/// Fields out of a record that goes back whole: only what stands in it, and only when it is of that kind.
fn of_record(r: &Value, go: &Go, all: &[(&str, &str, K)]) -> Vec<Field> {
    all.iter()
        .filter(|(k, _, kind)| {
            let v = at(r, k);
            match kind {
                K::Flag => v.is_boolean(),
                K::Num(..) => v.is_number(),
                K::Text(_) => v.is_string(),
                K::Pick(_) | K::Switch(..) => !v.is_null() && !v.is_object(),
            }
        })
        .map(|(k, l, kind)| {
            let mut go = go.clone();
            go.at.extend(k.split('.').map(str::to_string));
            Field { key: k.to_string(), label: l.to_string(), kind: kind.clone(), value: at(r, k).clone(), go, warn: "", person: false }
        })
        .collect()
}
/// A record without OvrC's envelope and with the device it belongs to.
fn whole(r: &Value, device: &str) -> Value {
    let mut b = if r.is_object() { r.clone() } else { json!({}) };
    if let Some(m) = b.as_object_mut() {
        m.remove("message");
    }
    b["deviceId"] = json!(device);
    b
}
fn list<'a>(v: &'a Value, k: &str) -> Vec<&'a Value> {
    layer(v).get(k).or_else(|| v.get(k)).and_then(Value::as_array).or(layer(v).as_array()).into_iter().flatten().collect()
}
/// Names and values, for what is only shown. Whatever could be a password is not among them.
pub(super) fn info(v: &Value) -> Vec<(String, String)> {
    fn go(v: &Value, name: &str, out: &mut Vec<(String, String)>) {
        let low = name.to_ascii_lowercase();
        if out.len() >= 60 || low == "message" || ["password", "secret", "token", "key", "psk", "credential"].iter().any(|w| low.contains(w)) {
            return;
        }
        match v {
            Value::Object(m) => m.iter().for_each(|(k, v)| go(v, &if name.is_empty() { words(k) } else { format!("{name}, {}", words(k)) }, out)),
            Value::Array(l) => l.iter().enumerate().for_each(|(i, v)| go(v, &format!("{name} {}", i + 1), out)),
            Value::Null => {}
            Value::Bool(b) => out.push((name.into(), if *b { "yes" } else { "no" }.into())),
            v => out.extend(plain(v).map(|v| (name.to_string(), v.chars().take(120).collect()))),
        }
    }
    let mut out = Vec::new();
    go(v, "", &mut out);
    out
}
fn words(k: &str) -> String {
    let mut s = String::new();
    for c in k.chars() {
        match c {
            '_' | '-' => s.push(' '),
            c if c.is_uppercase() && s.chars().last().is_some_and(|l| l.is_lowercase()) => s.extend([' ', c.to_ascii_lowercase()]),
            c => s.push(c),
        }
    }
    s
}
fn picks(l: &[(i64, &str)]) -> K {
    K::Pick(l.iter().map(|(v, w)| (json!(v), w.to_string())).collect())
}
/// `[{value, label}]`, as OvrC sends its choices.
fn offered(v: &Value) -> Vec<(Value, String)> {
    v.as_array().into_iter().flatten().filter_map(|o| Some((o.get("value")?.clone(), text(o, "label").or_else(|| text(o, "display")).or_else(|| text(o, "name")).or_else(|| plain(&o["value"]))?))).collect()
}

const LOUD: &str = "Somebody may be listening there now.";
const NOW: &str = "It is heard or seen in the house at once.";

/// What a page needs to be made.
struct Of<'a> {
    id: &'a Id,
    /// The number the requests name: of a MoIP unit it is its controller.
    to: String,
    place: &'a Place,
    device: &'a Value,
    /// The one item that is open.
    item: &'a str,
    again: bool,
}

impl Desk {
    /// A device of Entertainment, in a house of yours.
    async fn his_av(&self, id: &Id, fresh: bool) -> AreaResult<(Value, Place, Fam)> {
        let (v, place) = self.his_device(id, fresh).await?;
        let f = family(&v).ok_or_else(|| bad("This is no amplifier, mixer, MoIP system or SunBrite TV."))?;
        Ok((v, place, f))
    }
    async fn see_av(&self, o: &Of<'_>, what: Rest, ask: &[(&'static str, String)]) -> AreaResult<Option<Value>> {
        let about = format!("av:{}", o.id);
        if what.path().contains("{id}") {
            return self.look_soft(&about, what, &[o.id.as_str()], &[], o.again).await;
        }
        let mut all = vec![("deviceId", o.to.clone())];
        all.extend(ask.iter().cloned());
        self.look_soft(&about, what, &[], &all, o.again).await
    }
    /// `setting.value` of the home amplifier.
    async fn amp(&self, o: &Of<'_>, what: Rest) -> AreaResult<Option<Value>> {
        Ok(self.see_av(o, what, &[]).await?.map(|v| layer(&v)["setting"]["value"].clone()).filter(|v| !v.is_null()))
    }
    /// The number of the controller a MoIP unit belongs to.
    async fn moip_id(&self, id: &Id, v: &Value) -> AreaResult<Id> {
        if let Some(m) = text(&v["moipSystemManagement"], "moipDeviceId") {
            return Id::new(&m);
        }
        let unit = self.look_soft(&format!("av:{id}"), Rest::MoipUnit, &[], &[("deviceId", id.to_string()), ("unitId", "0".into())], false).await?;
        match unit.and_then(|u| text(layer(&u), "controllerDeviceId")) {
            Some(c) => Id::new(&c),
            None => Ok(id.clone()),
        }
    }

    // --------------------------------------------------------------- the home amplifier

    async fn amp_page(&self, o: &Of<'_>, p: &str) -> AreaResult<Option<Vec<Item>>> {
        let on = vec![o.id.to_string()];
        // `{setting: {value: ..}}` with what always goes along; the new value stands under `k`, or is the value itself.
        let go = |what: Rest, along: Value, k: &str| {
            let at = ["setting", "value"].into_iter().chain((!k.is_empty()).then_some(k)).map(str::to_string).collect();
            Go { what, on: on.clone(), body: json!({ "setting": { "value": along } }), at }
        };
        let one = |key: &str, label: &str, kind: K, value: &Value, go: Go| Field { key: key.into(), label: label.into(), kind, value: value.clone(), go, warn: "", person: false };
        let mut items = Vec::new();
        match p {
            "rooms" => {
                let Some(v) = self.amp(o, Rest::AmpOutputs).await? else { return Ok(None) };
                let rooms = self.house_rooms(&Id::new(&o.place.id)?, false).await.unwrap_or_default();
                for r in list(&v, "outputs") {
                    let b = &r["currentBindingId"];
                    let mut i = Item::new(plain(b).unwrap_or_default(), text(r, "name").unwrap_or_else(|| "A room without a name".into()));
                    let most = number(r, "maxVolume").unwrap_or(100) as f64;
                    for (k, l, kind, what) in [
                        ("volume", "Volume now", K::Num(0.0, most), Rest::SetVolume),
                        ("muted", "Muted", K::Flag, Rest::SetMuted),
                        ("maxVolume", "Never louder than", K::Num(0.0, 100.0), Rest::SetMost),
                        ("defaultVolume", "Volume when it starts (0: the last one)", K::Num(0.0, most), Rest::SetStart),
                        ("delay", "Delay in milliseconds", K::Num(-80.0, 80.0), Rest::SetOutDelay),
                        ("monoSum", "Both sides the same (mono)", K::Flag, Rest::SetMono),
                        ("testToneVolume", "Volume of the test tone", K::Num(-50.0, 0.0), Rest::SetToneVolume),
                    ] {
                        if r.get(k).is_some_and(|v| v.is_boolean() || v.is_number()) {
                            let f = one(k, l, kind, &r[k], go(what, json!({ "bindingId": b }), if k == "defaultVolume" { "value" } else { k }));
                            i.fields.push(if ["volume", "muted", "maxVolume"].contains(&k) { f.warn(LOUD) } else { f });
                        }
                    }
                    if r.get("roomId").is_some() && !rooms.is_empty() {
                        let all = rooms.iter().filter_map(|x| Some((json!(text(x, "id")?), text(x, "name")?))).collect();
                        i.fields.push(one("roomId", "Room in OvrC", K::Pick(all), &r["roomId"], go(Rest::SetRoom, json!({ "bindingId": b }), "roomId")));
                    }
                    let options = offered(&v["triggerOptions"]);
                    if r["trigger"].is_object() && !options.is_empty() {
                        i.fields.push(one("trigger", "Switches on with it", K::Pick(options), &r["trigger"]["assignment"], go(Rest::SetTrigger, json!({ "trigger": r["trigger"]["index"] }), "assignment")));
                    }
                    let mut tone = go(Rest::TestTone, json!({ "bindingId": b, "testToneEnabled": true }), "testToneEnabled");
                    tone.body["setting"]["value"]["testToneEnabled"] = json!(true);
                    i.acts.push(Act {
                        key: "tone",
                        label: "Test tone for 4 seconds".into(),
                        says: format!("Play the test tone in \"{}\" for 4 seconds? Its volume is {}, the room itself stands at {}.", i.title, plain(&r["testToneVolume"]).unwrap_or_else(|| "not known".into()), plain(&r["volume"]).unwrap_or_else(|| "not known".into())),
                        warn: "It is loud. Tell the people in the room first. It ends by itself.",
                        go: tone,
                        gone: false,
                        end: Some(json!(false)),
                        done: "The tone was played and ended.",
                    });
                    items.push(i);
                }
                for (n, h) in list(&v, "hdmi").into_iter().enumerate() {
                    if h.get("videoResolution").is_some_and(Value::is_string) {
                        let mut i = Item::new(format!("hdmi{n}"), "Picture at the HDMI output");
                        let all = ["1080p@30", "1080p@24", "1080p@25"].map(|x| (json!(x), x.to_string())).to_vec();
                        i.fields.push(one("videoResolution", "Picture", K::Pick(all), &h["videoResolution"], go(Rest::SetPicture, json!({ "bindingId": h["currentBindingId"] }), "videoResolution")).warn("The picture goes away for a moment."));
                        items.push(i);
                    }
                }
            }
            "inputs" => {
                let Some(v) = self.amp(o, Rest::AmpInputs).await? else { return Ok(None) };
                for r in list(&v, "inputs") {
                    let b = &r["currentBindingId"];
                    let mut i = Item::new(plain(b).unwrap_or_default(), text(r, "name").unwrap_or_else(|| "An input without a name".into()));
                    let class = r["bindings"].as_array().into_iter().flatten().find(|x| x["id"] == *b).map(|x| x["class"].clone());
                    if let (Some(c), true) = (class, r.get("name").is_some_and(Value::is_string) && is(&r["metadata"]["name"], "readOnly") != Some(true)) {
                        i.fields.push(one("name", "Name", K::Text(32), &r["name"], go(Rest::SetInName, json!({ "bindingId": b, "bindingClass": c }), "name")));
                    }
                    for (k, l, kind, what) in [
                        ("gain", "Louder or quieter", K::Num(-12.0, 12.0), Rest::SetInGain),
                        ("delay", "Delay in milliseconds", K::Num(0.0, 80.0), Rest::SetInDelay),
                        ("mode", "Goes to", picks(&[(3, "By itself"), (2, "This amplifier and other rooms"), (1, "Other rooms only")]), Rest::SetInMode),
                    ] {
                        if r.get(k).is_some_and(Value::is_number) {
                            i.fields.push(one(k, l, kind, &r[k], go(what, json!({ "bindingId": b }), k)).warn(NOW));
                        }
                    }
                    let arc = offered(&r["arc"]["options"]);
                    if !arc.is_empty() {
                        i.fields.push(one("arc", "Sound back from the TV (ARC)", K::Pick(arc), &r["arc"]["currentValue"], go(Rest::SetArc, Value::Null, "")).warn(NOW));
                    }
                    if r.get("cec").is_some_and(Value::is_boolean) {
                        i.fields.push(one("cec", "TV and amplifier switch each other (CEC)", K::Flag, &r["cec"], go(Rest::SetCec, Value::Null, "")));
                    }
                    items.push(i);
                }
                let tv = &v["tvAudio"];
                let all: Vec<(Value, String)> = tv["bindings"].as_array().into_iter().flatten().filter_map(|b| Some((json!({ "bindingId": b.get("id")?, "bindingClass": b.get("class")? }), text(b, "label")?))).collect();
                if !all.is_empty() {
                    let mut i = Item::new("tv", "Sound of the TV");
                    let now = all.iter().find(|a| a.0["bindingId"] == tv["currentBindingId"]).map(|a| a.0.clone()).unwrap_or_default();
                    i.fields.push(one("tvAudio", "Comes in at", K::Pick(all), &now, go(Rest::SetTvSound, json!({ "enabled": true }), "")).warn(NOW));
                    items.push(i);
                }
            }
            "speakers" => {
                let Some(v) = self.amp(o, Rest::AmpSpeakers).await?.map(|v| v[0].clone()).filter(Value::is_object) else { return Ok(None) };
                let out = &v["output"];
                let mut i = Item::new("speakers", "Speakers");
                let models = offered(&v["presets"]);
                if !models.is_empty() {
                    i.fields.push(one("model", "Speaker model", K::Pick(models), &v["currentPresetIndex"], go(Rest::SetSpeaker, json!({ "output": out }), "currentPresetIndex")).warn("The wrong model can sound bad, and too loud it can harm the speakers."));
                }
                for (k, l) in [("surroundLeft", "back left"), ("surroundRight", "back right"), ("sub", "subwoofer")] {
                    if v["gain"][k].is_number() {
                        i.fields.push(one(&format!("gain.{k}"), &format!("Louder or quieter: {l}"), K::Num(-12.0, 12.0), &v["gain"][k], go(Rest::SetSpeakerGain, json!({ "channel": k, "output": out }), "gain")).warn(NOW));
                    }
                }
                for (k, l) in [("soundbar", "sound bar"), ("surroundLeft", "back left"), ("surroundRight", "back right"), ("surroundSub", "subwoofer")] {
                    if v["distance"][k].is_number() {
                        i.fields.push(one(&format!("distance.{k}"), &format!("Centimeters to the seat: {l}"), K::Num(0.0, 3000.0), &v["distance"][k], go(Rest::SetSpeakerAway, json!({ "output": 0, "channel": k }), "distance")));
                    }
                }
                i.info = self.see_av(o, Rest::AmpParts, &[]).await?.map(|v| layer(&v)["accessories"].as_array().into_iter().flatten().filter_map(|a| Some(("Belongs to it".to_string(), text(a, "name")?))).collect()).unwrap_or_default();
                items.push(i);
            }
            "sub" => {
                let Some(v) = self.amp(o, Rest::AmpSub).await?.map(|v| v[0].clone()).filter(Value::is_object) else { return Ok(None) };
                let out = &v["output"];
                let along = json!({ "output": out });
                let mut i = Item::new("sub", "Subwoofer");
                if v["enabled"].is_boolean() {
                    i.fields.push(one("enabled", "On", K::Flag, &v["enabled"], go(Rest::SubOn, along.clone(), "enabled")).warn(NOW));
                }
                if v["gain"].is_number() {
                    i.fields.push(one("gain", "Louder or quieter", K::Num(-12.0, 12.0), &v["gain"], go(Rest::SubGain, along.clone(), "gain")).warn(NOW));
                }
                if v["phase"].is_number() {
                    i.fields.push(one("phase", "Phase", picks(&[(0, "0"), (180, "180")]), &v["phase"], go(Rest::SubPhase, along.clone(), "phase")));
                }
                if v["crossover"]["freq"].is_number() {
                    i.fields.push(one("freq", "Takes over below (Hz)", K::Num(20.0, 300.0), &v["crossover"]["freq"], go(Rest::SubCrossFreq, along.clone(), "freq")));
                }
                let kinds = [("Butterworth", "Softly (Butterworth, 12 dB)"), ("LinkwitzRiley", "Sharply (Linkwitz-Riley, 24 dB)")].map(|(v, w)| (json!(v), w.to_string())).to_vec();
                if v["crossover"]["type"].is_string() {
                    i.fields.push(one("type", "How it takes over", K::Pick(kinds), &v["crossover"]["type"], go(Rest::SubCrossType, along, "type")));
                }
                items.push(i);
                items.extend(bands(&v["bands"], out, [Rest::SubBandOn, Rest::SubBandFreq, Rest::SubBandGain, Rest::SubBandQ], &go));
            }
            "tone" => {
                let Some(v) = self.amp(o, Rest::AmpTone).await?.map(|v| v[0].clone()).filter(Value::is_object) else { return Ok(None) };
                let out = &v["output"];
                let mut i = Item::new("tone", "Bass and treble");
                for (shelf, word) in [("lowshelf", "Bass"), ("highshelf", "Treble")] {
                    let s = &v[shelf];
                    for (k, l, kind, what) in [("enabled", "", K::Flag, Rest::ToneOn), ("gain", ": how much", K::Num(-12.0, 12.0), Rest::ToneGain), ("freq", ": around (Hz)", K::Num(20.0, 20000.0), Rest::ToneFreq)] {
                        if s[k].is_boolean() || s[k].is_number() {
                            i.fields.push(one(&format!("{shelf}.{k}"), &format!("{word}{l}"), kind, &s[k], go(what, json!({ "output": out, "shelf": shelf }), k)).warn(NOW));
                        }
                    }
                }
                if v["loudness"].is_boolean() {
                    i.fields.push(one("loudness", "More bass when it is quiet", K::Flag, &v["loudness"], go(Rest::ToneLoud, json!({ "output": out }), "loudness")).warn(NOW));
                }
                items.push(i);
            }
            "eq" => {
                let Some(v) = self.amp(o, Rest::AmpEq).await? else { return Ok(None) };
                let v = if v.is_array() { v[0].clone() } else { v };
                let mut i = Item::new("room", "This room");
                let all = offered(&v["presets"]);
                if !all.is_empty() {
                    i.fields.push(one("preset", "Ready-made tuning", K::Pick(all), &v["currentPresetIndex"], go(Rest::EqPreset, json!({ "output": v["output"] }), "currentPresetIndex")).warn("The bands below are replaced by it."));
                }
                for (k, l, what) in [("defaultDolbyMode", "Dolby from the inputs", Rest::EqInputs), ("defaultRyffDolbyMode", "Dolby from music services", Rest::EqStreams)] {
                    let all = offered(&v[k]["options"]);
                    if !all.is_empty() {
                        i.fields.push(one(k, l, K::Pick(all), &v[k]["currentValue"], go(what, Value::Null, "")).warn(NOW));
                    }
                }
                items.push(i);
                items.extend(bands(&v["bands"], &v["output"], [Rest::EqOn, Rest::EqFreq, Rest::EqGain, Rest::EqQ], &go));
            }
            "remote" => {
                let Some(v) = self.amp(o, Rest::AmpRemote).await? else { return Ok(None) };
                let armed = is(&v, "armed") == Some(true);
                for (k, w) in [("VOLUME_UP", "Louder"), ("VOLUME_DOWN", "Quieter"), ("MUTE", "Mute"), ("POWER", "Power")] {
                    let mut i = Item::new(k, w);
                    i.info = vec![("Learned".into(), if is(&v["learned"], k) == Some(true) { "yes" } else { "no" }.into())];
                    let mut g = go(Rest::RemoteLearn, json!({}), "function");
                    g.body["setting"]["value"]["function"] = json!(k);
                    i.acts.push(Act { key: "learn", label: "Teach it".into(), says: format!("Let the amplifier learn the button \"{w}\"? Somebody has to stand there with the remote and press it."), warn: "What it learned for this button before is gone.", go: g, gone: false, end: None, done: "It listens now. Press the button on the remote, close to the amplifier." });
                    items.push(i);
                }
                if armed {
                    let mut i = Item::new("stop", "It is listening for a button now");
                    i.acts.push(Act { key: "stop", label: "Stop listening".into(), says: "Stop listening for a button of the remote?".into(), warn: "", go: Go { what: Rest::RemoteStop, on: on.clone(), body: json!({}), at: Vec::new() }, gone: false, end: None, done: "It does not listen any more." });
                    items.push(i);
                }
            }
            _ => {
                let (t, q, s) = (self.amp(o, Rest::AmpTriggers).await?, self.amp(o, Rest::AmpQuality).await?, self.see_av(o, Rest::AmpStatus, &[]).await?);
                if t.is_none() && q.is_none() && s.is_none() {
                    return Ok(None);
                }
                if let Some(q) = q.filter(|q| q["supported"].is_array()) {
                    let mut i = Item::new("quality", "Streaming");
                    i.fields.push(one("quality", "Quality", K::Pick(offered(&q["supported"])), &q["current"], go(Rest::SetQuality, Value::Null, "")).warn("Music stops for a moment."));
                    items.push(i);
                }
                if let Some(t) = t {
                    let all = offered(&t["options"]);
                    for r in list(&t, "triggers") {
                        let n = plain(&r["index"]).unwrap_or_default();
                        let mut i = Item::new(format!("trigger{n}"), format!("Trigger {n}"));
                        i.info = vec![("Is".into(), if is(r, "active") == Some(true) { "on" } else { "off" }.into())];
                        i.fields.push(one("assignment", "Goes on with", K::Pick(all.clone()), &r["assignment"], go(Rest::SetTrigger, json!({ "trigger": r["index"] }), "assignment")).warn("What hangs on this trigger can go on or off."));
                        items.push(i);
                    }
                }
                if let Some(s) = s {
                    let mut i = Item::new("status", "What it plays now");
                    i.info = info(layer(&s));
                    items.push(i);
                }
            }
        }
        Ok(Some(items))
    }

    // --------------------------------------------------------------- the music mixer

    /// The rows of one list of the mixer.
    async fn mix_rows(&self, o: &Of<'_>, what: Rest, k: &str) -> AreaResult<Option<Vec<Value>>> {
        Ok(self.see_av(o, what, &[]).await?.map(|v| list(&v, k).into_iter().cloned().collect()))
    }
    async fn mix_page(&self, o: &Of<'_>, p: &str) -> AreaResult<Option<Vec<Item>>> {
        let dev = o.to.as_str();
        let send = |what: Rest, body: Value, at: &[&str]| Go { what, on: Vec::new(), body, at: at.iter().map(|s| s.to_string()).collect() };
        let id_of = |r: &Value, k: &str| r.get(k).and_then(plain).unwrap_or_default();
        let named = |l: &Option<Vec<Value>>, none: Option<(Value, &str)>| -> Vec<(Value, String)> {
            none.map(|(v, w)| (v, w.to_string())).into_iter().chain(l.iter().flatten().filter(|r| is(r, "isActive") != Some(false)).filter_map(|r| Some((r.get("id")?.clone(), text(r, "name")?)))).collect()
        };
        let delete = |label: &str, says: String, go: Go| Act { key: "delete", label: label.into(), says, warn: "It does not come back.", go, gone: true, end: None, done: "It is gone." };
        let mut items = Vec::new();
        match p {
            "zones" => {
                let Some(all) = self.mix_rows(o, Rest::MixZones, "zones").await? else { return Ok(None) };
                let sources = named(&self.mix_rows(o, Rest::MixSources, "sources").await?, Some((json!(-1), "Nothing")));
                let small = self.see_av(o, Rest::MixAbout, &[]).await?.and_then(|v| is(layer(&v), "isMixAmp")) == Some(true);
                for r in &all {
                    let mut i = Item::new(id_of(r, "id"), text(r, "name").unwrap_or_else(|| "A zone without a name".into()));
                    // Here only what changes goes along.
                    let go = send(Rest::SetZone, json!({ "deviceId": dev, "id": r["id"] }), &[]);
                    let gain = K::Num(-50.0, 0.0);
                    let mut all = of_record(r, &go, &[("gain", "Volume (dB)", gain.clone()), ("isMuted", "Muted", K::Flag), ("source", "Plays", K::Pick(sources.clone())), ("maxVolume", "Never louder than (dB)", gain.clone()), ("turnOnVolumeEnabled", "Starts at a volume of its own", K::Flag), ("turnOnVolume", "That volume (dB)", gain)]);
                    all = all.into_iter().map(|f| f.warn(LOUD)).collect();
                    all.extend(of_record(r, &go, &[("name", "Name", K::Text(32)), ("isMono", "Both sides the same (mono)", K::Flag), ("trim", "Louder or quieter than the others (dB)", K::Num(-60.0, 24.0)), ("delay", "Delay in milliseconds", K::Num(0.0, if small { 50.0 } else { 250.0 }))]));
                    i.fields = all;
                    items.push(i);
                }
            }
            "sources" => {
                let Some(all) = self.mix_rows(o, Rest::MixSources, "sources").await? else { return Ok(None) };
                let about = self.see_av(o, Rest::MixAbout, &[]).await?;
                let small = about.as_ref().and_then(|v| is(layer(v), "isMixAmp")) == Some(true);
                for r in &all {
                    let id = id_of(r, "id");
                    let mut i = Item::new(id.clone(), text(r, "name").unwrap_or_else(|| "A source without a name".into()));
                    if o.item != id {
                        i.closed = true;
                        items.push(i);
                        continue;
                    }
                    if let Some(v) = self.see_av(o, Rest::MixSource, &[("sourceId", id.clone())]).await? {
                        let v = layer(&v);
                        let mut b = whole(v, dev);
                        b["id"] = r["id"].clone();
                        let go = send(Rest::SetSource, b, &[]);
                        let kind = number(v, "sourceType");
                        let (gain, pre) = match (small, kind) {
                            (true, Some(0)) => (K::Num(-60.0, 48.0), Some(picks(&[(0, "0 dB"), (12, "12 dB"), (24, "24 dB"), (36, "36 dB")]))),
                            (true, Some(1)) => (K::Num(-60.0, 24.0), Some(picks(&[(0, "0 dB"), (12, "12 dB")]))),
                            (false, Some(0)) => (K::Num(-60.0, 24.0), Some(K::Num(0.0, 70.0))),
                            (false, Some(1)) => (K::Num(-60.0, 24.0), Some(K::Num(0.0, 24.0))),
                            (_, Some(3)) => (K::Num(-60.0, 0.0), None),
                            _ => (K::Num(-60.0, 24.0), None),
                        };
                        i.fields = of_record(v, &go, &[("gain", "Louder or quieter (dB)", gain), ("isMuted", "Muted", K::Flag)]).into_iter().map(|f| f.warn(LOUD)).collect();
                        i.fields.extend(pre.map(|p| of_record(v, &go, &[("preAmpGain", "Louder at the plug", p)])).into_iter().flatten().map(|f| f.warn(LOUD)));
                        i.fields.extend(of_record(v, &go, &[("name", "Name", K::Text(32)), ("isMono", "Both sides the same (mono)", K::Flag), ("sourceType", "What is plugged in", picks(&[(0, "Microphone"), (1, "Line"), (2, "MoIP"), (3, "Test signal")]))]));
                        if !small {
                            i.fields.extend(of_record(v, &go, &[("delay", "Delay in milliseconds", K::Num(0.0, 250.0))]));
                        }
                        // OvrC's own warning: it can harm what is plugged in.
                        i.fields.extend(of_record(v, &go, &[("phantomPower", "48 V for a microphone", K::Flag)]).into_iter().map(|f| f.warn("48 V harms a microphone or a source that is not made for it. Look at what is plugged in first.").person()));
                        if let (Some(2), Some(n)) = (kind, number(v, "physicalInput").filter(|n| *n != 255 && n % 2 == 0)) {
                            let from = self.mix_rows(o, Rest::MixMoipFrom, "moipSources").await?;
                            let now = self.see_av(o, Rest::MixMoip, &[("id", (n / 2).to_string())]).await?.and_then(|v| text(layer(&v), "mac"));
                            let all: Vec<(Value, String)> = from.iter().flatten().filter_map(|r| Some((json!(text(r, "mac")?), text(r, "name")?))).collect();
                            if let (Some(now), false) = (now, all.is_empty()) {
                                i.fields.push(Field { key: "stream".into(), label: "Which MoIP sound".into(), kind: K::Pick(all), value: json!(now), go: send(Rest::SetMixMoip, json!({ "deviceId": dev, "id": n / 2 }), &["mac"]), warn: LOUD, person: false });
                            }
                        }
                    }
                    items.push(i);
                }
            }
            "inputs" => {
                let Some(all) = self.mix_rows(o, Rest::MixInputs, "inputs").await? else { return Ok(None) };
                for r in &all {
                    let ch = id_of(r, "ch");
                    let mut i = Item::new(ch.clone(), text(r, "inputname").unwrap_or_else(|| format!("Input {ch}")));
                    let mut b = whole(r, dev);
                    b.as_object_mut().unwrap().remove("ch_count");
                    let go = send(Rest::MixInput, b, &[]);
                    i.fields = of_record(r, &go, &[("inputname", "Name", K::Text(32))]);
                    i.fields.extend(of_record(r, &go, &[("pre_gain", "Louder or quieter (dB)", K::Num(-60.0, 24.0)), ("pre_mute", "Muted", K::Flag)]).into_iter().map(|f| f.warn(LOUD)));
                    if o.item == ch {
                        if let Some(v) = self.see_av(o, Rest::MixSensitivity, &[("ch", ch.clone())]).await? {
                            let v = layer(&v);
                            let k = if v.get("inputSensitivity").is_some() { "inputSensitivity" } else { "input_sens" };
                            if v[k].is_number() {
                                i.fields.push(Field { key: "inputSensitivity".into(), label: "How strong the signal is".into(), kind: picks(&[(0, "8 dBu"), (1, "20 dBu")]), value: v[k].clone(), go: send(Rest::SetSensitivity, json!({ "deviceId": dev, "ch": r["ch"] }), &["inputSensitivity"]), warn: LOUD, person: false });
                            }
                        }
                    } else {
                        i.closed = true;
                    }
                    items.push(i);
                }
            }
            "outputs" => {
                let Some(all) = self.mix_rows(o, Rest::MixOutputs, "outputs").await? else { return Ok(None) };
                let inputs = self.mix_rows(o, Rest::MixInputs, "inputs").await?.unwrap_or_default();
                for r in &all {
                    let ch = id_of(r, "ch");
                    let mut i = Item::new(ch.clone(), text(r, "outputName").unwrap_or_else(|| format!("Output {ch}")));
                    if o.item != ch {
                        i.closed = true;
                        items.push(i);
                        continue;
                    }
                    if let Some(v) = self.see_av(o, Rest::MixOutput, &[("ch", ch.clone())]).await? {
                        let v = layer(&v);
                        let mut b = whole(v, dev);
                        b["ch"] = r["ch"].clone();
                        let go = send(Rest::SetOutput, b, &[]);
                        i.fields = of_record(v, &go, &[("volume", "Volume (dB)", K::Num(-60.0, 24.0)), ("mute", "Muted", K::Flag), ("signalGenerator.enabled", "Test signal", K::Flag)]).into_iter().map(|f| f.warn(LOUD)).collect();
                        i.fields.extend(of_record(v, &go, &[("outputName", "Name", K::Text(32)), ("hpf", "Without the lowest tones", K::Flag), ("signalGenerator.frequency", "Tone of the test signal (Hz)", K::Num(20.0, 20000.0))]));
                        i.fields.extend(of_record(v, &go, &[("compressor.enabled", "Holds loud moments back", K::Flag), ("compressor.threshold", "From here on (dB)", K::Num(-90.0, 0.0)), ("compressor.ratio", "How much", K::Num(1.0, 20.0)), ("compressor.attackMs", "How fast it starts (ms)", K::Num(1.0, 500.0)), ("compressor.releaseMs", "How fast it lets go (ms)", K::Num(1.0, 500.0)), ("compressor.makeUp", "Made louder again (dB)", K::Num(-12.0, 12.0))]));
                    }
                    for n in &inputs {
                        let from = id_of(n, "ch");
                        if let Some(v) = self.see_av(o, Rest::MixRoute, &[("inputCh", from.clone()), ("outputCh", ch.clone())]).await? {
                            if let Some(g) = layer(&v).get("gain").filter(|g| g.is_number()) {
                                let w = text(n, "inputname").unwrap_or_else(|| format!("Input {from}"));
                                i.fields.push(Field { key: format!("from.{from}"), label: format!("Plays \"{w}\""), kind: K::Switch(json!(0), json!(-100)), value: if g.as_f64() > Some(-100.0) { json!(0) } else { json!(-100) }, go: send(Rest::SetRoute, json!({ "deviceId": dev, "inputCh": n["ch"], "outputCh": r["ch"] }), &["gain"]), warn: LOUD, person: false });
                            }
                        }
                    }
                    items.push(i);
                }
            }
            "scenes" => {
                let Some(all) = self.mix_rows(o, Rest::MixScenes, "scenes").await? else { return Ok(None) };
                let presets = named(&self.mix_rows(o, Rest::MixPresets, "presets").await?, None);
                let sources = named(&self.mix_rows(o, Rest::MixSources, "sources").await?, Some((json!(-1), "Nothing")));
                let zones = named(&self.mix_rows(o, Rest::MixZones, "zones").await?, None);
                for r in all.iter().filter(|r| is(r, "isActive") != Some(false)) {
                    let mut i = Item::new(id_of(r, "id"), text(r, "name").unwrap_or_else(|| "A scene without a name".into()));
                    let go = send(Rest::SetScene, whole(r, dev), &[]);
                    i.fields = of_record(r, &go, &[("name", "Name", K::Text(17))]);
                    for (n, z) in list(r, "zoneConfigs").into_iter().enumerate() {
                        let w = text(z, "name").or_else(|| zones.iter().find(|x| x.0 == z["id"]).map(|x| x.1.clone())).unwrap_or_else(|| format!("Zone {}", n + 1));
                        let k = |x: &str| format!("zoneConfigs.{n}.{x}");
                        let (on, src, pre, vol, use_) = (k("enabled"), k("sourceId"), k("preset"), k("volume"), k("isVolumeApplied"));
                        let l = |x: &str| format!("{w}: {x}");
                        let (l1, l2, l3, l4, l5) = (l("is in it"), l("plays"), l("sound"), l("volume (dB)"), l("sets the volume"));
                        let mut f = of_record(r, &go, &[(&on, &l1, K::Flag), (&src, &l2, K::Pick(sources.clone())), (&use_, &l5, K::Flag), (&vol, &l4, K::Num(-50.0, 0.0))]);
                        if !presets.is_empty() {
                            f.extend(of_record(r, &go, &[(&pre, &l3, K::Pick(presets.clone()))]));
                        }
                        i.fields.extend(f);
                    }
                    i.acts.push(Act { key: "run", label: "Start it".into(), says: format!("Start the scene \"{}\" now?", i.title), warn: LOUD, go: send(Rest::RunScene, json!({ "deviceId": dev, "id": r["id"] }), &[]), gone: false, end: None, done: "It was started." });
                    let mut off = go;
                    off.body["isActive"] = json!(false);
                    i.acts.push(delete("Delete this scene", format!("Delete the scene \"{}\"?", i.title), off));
                    items.push(i);
                }
            }
            "messages" => {
                let Some(all) = self.mix_rows(o, Rest::MixMessages, "messages").await? else { return Ok(None) };
                let files = self.mix_rows(o, Rest::MixFiles, "audioFiles").await?.unwrap_or_default();
                for r in all.iter().filter(|r| is(r, "isActive") != Some(false)) {
                    let mut i = Item::new(id_of(r, "id"), text(r, "name").unwrap_or_else(|| "A message without a name".into()));
                    let go = send(Rest::SetMessage, whole(r, dev), &[]);
                    i.fields = of_record(r, &go, &[("name", "Name", K::Text(32)), ("preDelay", "Waits before it (seconds)", K::Num(0.0, 10.0)), ("postDelay", "Waits after it (seconds)", K::Num(0.0, 10.0)), ("ducking", "The music goes down to (dB)", K::Num(-100.0, 0.0)), ("repeats", "How often once more", K::Num(0.0, 9.0))]);
                    i.info = r["audioEntities"].as_array().into_iter().flatten().filter_map(|e| files.iter().find(|f| f["id"] == e["audioFileId"])).filter_map(|f| Some(("Plays the file".to_string(), text(f, "name")?))).collect();
                    i.acts.push(Act { key: "play", label: "Play it now".into(), says: format!("Play \"{}\" now in the rooms it is made for?", i.title), warn: LOUD, go: send(Rest::MessageStart, json!({ "deviceId": dev, "messageId": r["id"] }), &[]), gone: false, end: None, done: "It was started." });
                    let mut off = go;
                    for (k, v) in [("isActive", json!(false)), ("name", json!("")), ("preDelay", json!(0)), ("postDelay", json!(0)), ("ducking", json!(-60)), ("repeats", json!(0)), ("playbackZones", json!([])), ("audioEntities", json!([]))] {
                        off.body[k] = v;
                    }
                    i.acts.push(delete("Delete this message", format!("Delete the message \"{}\"?", i.title), off));
                    items.push(i);
                }
                let mut i = Item::new("stop", "What plays now");
                i.acts.push(Act { key: "stop", label: "Stop the message".into(), says: "Stop the message that plays now?".into(), warn: "", go: send(Rest::MessageStop, json!({ "deviceId": dev }), &[]), gone: false, end: None, done: "It was stopped." });
                items.push(i);
                for f in &files {
                    let mut i = Item::new(format!("file:{}", id_of(f, "id")), format!("Sound file: {}", text(f, "name").unwrap_or_else(|| "without a name".into())));
                    let used = all.iter().any(|m| is(m, "isActive") != Some(false) && m["audioEntities"].as_array().into_iter().flatten().any(|e| e["audioFileId"] == f["id"]));
                    i.info = vec![("Used by a message".into(), if used { "yes" } else { "no" }.into())];
                    if !used {
                        i.acts.push(delete("Delete this file", format!("Delete the {}?", i.title.replacen('S', "s", 1)), send(Rest::FileGone, json!({ "deviceId": dev, "id": f["id"] }), &[])));
                    }
                    items.push(i);
                }
            }
            "first" => {
                let Some(zones) = self.mix_rows(o, Rest::MixZones, "zones").await? else { return Ok(None) };
                for z in &zones {
                    let zone = id_of(z, "id");
                    let w = text(z, "name").unwrap_or_else(|| format!("Zone {zone}"));
                    if o.item != zone && o.item.split_once(':').map(|x| x.0) != Some(zone.as_str()) {
                        items.push(Item { closed: true, ..Item::new(zone, w) });
                        continue;
                    }
                    let Some(v) = self.see_av(o, Rest::MixPriorities, &[("zoneId", zone.clone())]).await? else { continue };
                    let all: Vec<Value> = list(&v, "priorities").into_iter().cloned().collect();
                    if all.is_empty() {
                        items.push(Item { info: vec![("Goes first".into(), "nothing".into())], ..Item::new(zone.clone(), w.clone()) });
                    }
                    for (n, r) in all.iter().enumerate().filter(|(_, r)| is(r, "isActive") != Some(false)) {
                        let mut i = Item::new(format!("{zone}:{}", id_of(r, "id")), format!("{w}: number {}", n + 1));
                        let go = send(Rest::SetPriorities, json!({ "deviceId": dev, "zoneId": z["id"], "priorities": all }), &["priorities", &n.to_string()]);
                        i.fields = of_record(r, &go, &[("enabled", "On", K::Flag), ("holdTime", "Holds on for (ms)", K::Num(1.0, 4000.0)), ("threshold", "From how loud on (dB)", K::Num(-90.0, 0.0)), ("duckAmount", "The music goes down by (dB)", K::Num(-90.0, 0.0))]);
                        i.fields = i.fields.into_iter().map(Field::person).collect();
                        i.acts.push(delete("Delete it", format!("Take number {} of \"{w}\" away?", n + 1), send(Rest::PriorityGone, json!({ "deviceId": dev, "priorityId": r["id"], "zoneId": z["id"] }), &[])));
                        items.push(i);
                    }
                }
            }
            "mixes" => {
                let Some(all) = self.mix_rows(o, Rest::MixMixes, "mixes").await? else { return Ok(None) };
                for r in &all {
                    let mut i = Item::new(id_of(r, "id"), text(r, "name").unwrap_or_else(|| "A mix without a name".into()));
                    i.fields = of_record(r, &send(Rest::SetMix, json!({ "deviceId": dev, "mix": r }), &["mix"]), &[("name", "Name", K::Text(32)), ("isMono", "Both sides the same (mono)", K::Flag)]);
                    items.push(i);
                }
            }
            "tuning" => {
                let l = |v: Option<Vec<Value>>| v.unwrap_or_default();
                let (outs, srcs, zones, pre) = (l(self.mix_rows(o, Rest::MixOutputs, "outputs").await?), l(self.mix_rows(o, Rest::MixSources, "sources").await?), l(self.mix_rows(o, Rest::MixZones, "zones").await?), l(self.mix_rows(o, Rest::MixPresets, "presets").await?));
                if outs.is_empty() && srcs.is_empty() && zones.is_empty() && pre.is_empty() {
                    return Ok(None);
                }
                let bands: &[(&str, &str, K)] = &[("enabled", "On", K::Flag), ("filter", "What it does", picks(&[(0, "Only what is lower"), (1, "Only what is higher"), (4, "Around one tone"), (5, "All that is lower"), (6, "All that is higher")])), ("frequency", "At (Hz)", K::Num(20.0, 20000.0)), ("gain", "How much (dB)", K::Num(-12.0, 12.0)), ("q", "How narrow", K::Num(0.5, 3.0))];
                for (kind, word, all, idk, nk, get, set, count) in [
                    ("output", "Output", &outs, "ch", "outputName", Rest::MixOutputEq, Rest::SetOutputEq, 10),
                    ("source", "Source", &srcs, "id", "name", Rest::MixSourceEq, Rest::SetSourceEq, 4),
                    ("zone", "Zone", &zones, "id", "name", Rest::MixZoneEq, Rest::SetZoneEq, 10),
                ] {
                    let whose = match kind { "output" => "outputId", "source" => "sourceId", _ => "zoneId" };
                    for r in all {
                        let id = id_of(r, idk);
                        let mut i = Item::new(format!("{kind}:{id}"), format!("{word}: {}", text(r, nk).unwrap_or_else(|| id.clone())));
                        i.closed = o.item != i.key;
                        for n in (0..count).filter(|_| !i.closed) {
                            let Some(v) = self.see_av(o, get, &[(whose, id.clone()), ("biquadId", n.to_string())]).await? else { break };
                            let v = layer(&v);
                            // Exactly the fields OvrC's page sends, and nothing else of what came.
                            let mut b = json!({ "deviceId": dev, whose: r[idk], "biquadId": n });
                            for k in ["enabled", "frequency", "filter", "gain", "q"] {
                                b[k] = v[k].clone();
                            }
                            i.fields.extend(of_record(v, &send(set, b, &[]), bands).into_iter().map(|f| Field { key: format!("{n}.{}", f.key), label: format!("Band {}: {}", n + 1, f.label), warn: NOW, ..f }));
                        }
                        items.push(i);
                    }
                }
                for r in &pre {
                    let id = id_of(r, "id");
                    let mut i = Item::new(format!("preset:{id}"), format!("Speaker preset: {}", text(r, "name").unwrap_or_else(|| id.clone())));
                    i.closed = o.item != i.key;
                    if let Some(v) = if i.closed { None } else { self.see_av(o, Rest::MixPreset, &[("presetId", id)]).await? } {
                        let v = layer(&v);
                        let mut b = json!({ "deviceId": dev, "presetId": r["id"], "eqEnabled": v["eqEnabled"], "biquads": v["biquads"] });
                        if v["crossover"].is_object() {
                            b["crossover"] = v["crossover"].clone();
                        }
                        let go = send(Rest::SetPreset, b, &[]);
                        i.fields = of_record(v, &go, &[("eqEnabled", "Tuning is used", K::Flag)]);
                        for n in 0..v["biquads"].as_array().map_or(0, Vec::len) {
                            let keys: Vec<(String, String, K)> = bands.iter().map(|(k, l, kind)| (format!("biquads.{n}.{k}"), format!("Band {}: {l}", n + 1), kind.clone())).collect();
                            i.fields.extend(of_record(v, &go, &keys.iter().map(|(k, l, kind)| (k.as_str(), l.as_str(), kind.clone())).collect::<Vec<_>>()));
                        }
                    }
                    items.push(i);
                }
            }
            "wall" => {
                let Some(v) = self.see_av(o, Rest::MixRemote, &[]).await? else { return Ok(None) };
                let v = layer(&v);
                let about = self.see_av(o, Rest::MixAbout, &[]).await?;
                let zoned = about.as_ref().is_some_and(|a| is(layer(a), "isMixAmp") == Some(true) || is(layer(a), "isMatrix") == Some(true));
                let all: &[(i64, &str)] = if zoned { &[(0, "Play a message"), (1, "Play a source in the zones"), (2, "Wake up"), (3, "Start a scene"), (4, "Mute all zones")] } else { &[(2, "Wake up"), (5, "Play an input everywhere"), (6, "Mute all outputs")] };
                let mut i = Item::new("remote", "Remote on the wall");
                let go = send(Rest::SetRemote, whole(v, dev), &[]);
                i.fields = of_record(v, &go, &[("enabled", "On", K::Flag), ("inverted", "Turned around", K::Flag), ("action", "Pressed, it does", picks(all))]);
                if let Some((k, l, what, rows)) = match number(v, "action") { Some(0) => Some(("messageToPlay", "Which message", Rest::MixMessages, "messages")), Some(1) => Some(("sourceToPlay", "Which source", Rest::MixSources, "sources")), Some(3) => Some(("sceneToRun", "Which scene", Rest::MixScenes, "scenes")), _ => None } {
                    let all = named(&self.mix_rows(o, what, rows).await?, None);
                    i.fields.extend(of_record(v, &go, &[(k, l, K::Pick(all))]));
                }
                items.push(i);
            }
            "back" => {
                let (b, r, x) = (self.see_av(o, Rest::MixBluetooth, &[]).await?, self.see_av(o, Rest::MixRca, &[]).await?, self.see_av(o, Rest::MixXlr, &[]).await?);
                if b.is_none() && r.is_none() && x.is_none() {
                    return Ok(None);
                }
                // The numbers of these plugs are only shown: how far they may go is not known.
                if let Some(v) = &b {
                    let v = layer(v);
                    let mut i = Item::new("bluetooth", "Bluetooth");
                    let body = json!({ "deviceId": dev, "isNfcPairingEnabled": v["isNfcPairingEnabled"], "pairButtonHoldTime": v["pairButtonHoldTime"], "ledBrightness": v["ledBrightness"] });
                    i.fields = of_record(v, &send(Rest::SetBluetooth, body, &[]), &[("isNfcPairingEnabled", "Pair by holding a phone to it", K::Flag)]);
                    i.info = info(v).into_iter().filter(|x| !x.0.contains("nfc") && !x.0.contains("Nfc")).collect();
                    items.push(i);
                }
                if let Some(v) = &x {
                    let v = layer(v);
                    let mut i = Item::new("xlr", "Microphone plug (XLR)");
                    let body = json!({ "deviceId": dev, "gain": v["gain"], "preampGain": v["preampGain"], "ledBrightness": v["ledBrightness"], "isPhantomPowerEnabled": v["isPhantomPowerEnabled"] });
                    i.fields = of_record(v, &send(Rest::SetXlr, body, &[]), &[("isPhantomPowerEnabled", "48 V for a microphone", K::Flag)]).into_iter().map(|f| f.warn("48 V harms a microphone or a source that is not made for it. Look at what is plugged in first.").person()).collect();
                    i.info = info(v);
                    items.push(i);
                }
                if let Some(v) = &r {
                    items.push(Item { info: info(layer(v)), ..Item::new("rca", "Line plug (RCA)") });
                }
            }
            _ => {
                let rates = self.see_av(o, Rest::MixNoise, &[]).await?;
                for (n, r) in rates.iter().flat_map(|v| list(v, "linkedDspZones")).enumerate() {
                    let mut i = Item::new(format!("meter{n}"), text(r, "dspZoneName").unwrap_or_else(|| format!("Meter {}", n + 1)));
                    i.fields = of_record(r, &send(Rest::SetNoise, whole(r, dev), &[]), &[("dataReadRate", "Measures every", picks(&[(0, "5 minutes"), (1, "30 minutes"), (2, "60 minutes"), (3, "180 minutes"), (4, "360 minutes")])), ("thresholdLevelAlert", "Tells you from (dB) on", picks(&[(60, "60"), (70, "70"), (80, "80"), (90, "90"), (100, "100"), (110, "110"), (120, "120")]))]);
                    items.push(i);
                }
                for (key, title, what) in [("meters", "The meters", Rest::MixNoiseMeters), ("map", "Which meter belongs to which zone", Rest::MixNoiseMap), ("data", "What was measured", Rest::MixNoiseData), ("to", "Where its sound goes over MoIP", Rest::MixMoipTo)] {
                    if let Some(v) = self.see_av(o, what, &[]).await? {
                        items.push(Item { info: info(layer(&v)), ..Item::new(key, title) });
                    }
                }
                if items.is_empty() {
                    return Ok(None);
                }
            }
        }
        Ok(Some(items))
    }

    // --------------------------------------------------------------- pictures over the network

    async fn moip_page(&self, o: &Of<'_>, p: &str) -> AreaResult<Option<Vec<Item>>> {
        let dev = o.to.as_str();
        let send = |what: Rest, body: Value, at: &[&str]| Go { what, on: Vec::new(), body, at: at.iter().map(|s| s.to_string()).collect() };
        let title = |r: &Value, n: &str| text(r, "name").or_else(|| text(&r["settings"], "name")).unwrap_or_else(|| n.into());
        // The number a source has in the list of a TV: OvrC's page takes `id`.
        let sources = |l: &Option<Vec<Value>>| -> Vec<(Value, String)> {
            std::iter::once((json!(0), "Nothing".to_string())).chain(l.iter().flatten().filter_map(|r| Some((r.get("groupId").or_else(|| r.get("id")).filter(|v| v.is_number())?.clone(), title(r, "A source without a name"))))).collect()
        };
        let mut items = Vec::new();
        match p {
            "tvs" => {
                let Some(all) = self.mix_rows(o, Rest::MoipTvs, "receivers").await? else { return Ok(None) };
                let every = self.mix_rows(o, Rest::MoipSources, "transmitters").await?;
                for r in &all {
                    // What this one can show stands beside it.
                    let from = sources(&r["supportedTx"].as_array().cloned().or_else(|| every.clone()));
                    let mut i = Item::new(r.get("endpointId").and_then(plain).unwrap_or_default(), title(r, "A TV without a name"));
                    let along = json!({ "deviceId": dev, "endpointId": r["endpointId"] });
                    let tx = r.get("pairedTx").filter(|v| v.is_number()).cloned().unwrap_or(json!(0));
                    i.fields.push(Field { key: "shows".into(), label: "Shows".into(), kind: K::Pick(from.clone()), value: tx, go: send(Rest::SetMoipTv, { let mut b = along.clone(); b["associations"] = json!({}); b }, &["associations", "paired_tx"]), warn: "The picture on this TV changes at once.", person: false });
                    let mut b = along;
                    b["settings"] = json!({ "name": r["name"], "index": r["index"] });
                    if r["name"].is_string() {
                        i.fields.push(Field { key: "name".into(), label: "Name".into(), kind: K::Text(32), value: r["name"].clone(), go: send(Rest::SetMoipTv, b, &["settings", "name"]), warn: "", person: false });
                    }
                    if o.item == i.key {
                        i.info = self.see_av(o, Rest::MoipTv, &[("endpointId", i.key.clone())]).await?.map(|v| info(layer(&v))).unwrap_or_default();
                    }
                    items.push(i);
                }
            }
            "sources" => {
                let Some(all) = self.mix_rows(o, Rest::MoipSources, "transmitters").await? else { return Ok(None) };
                for r in &all {
                    let id = r.get("groupId").or_else(|| r.get("id")).cloned().unwrap_or_default();
                    let mut i = Item::new(plain(&id).unwrap_or_default(), title(r, "A source without a name"));
                    if r["name"].is_string() {
                        i.fields.push(Field { key: "name".into(), label: "Name".into(), kind: K::Text(32), value: r["name"].clone(), go: send(Rest::SetMoipSource, json!({ "deviceId": dev, "endpointId": id, "type": "group_tx", "settings": { "name": r["name"], "index": r["index"] } }), &["settings", "name"]), warn: "", person: false });
                    }
                    // The number of the plug, for a look at the picture.
                    i.info = r.get("videoEndpointId").and_then(plain).map(|n| ("Picture number".to_string(), n)).into_iter().chain(text(r, "model").map(|m| ("Model".into(), m))).collect();
                    items.push(i);
                }
            }
            "walls" => {
                let Some(all) = self.mix_rows(o, Rest::MoipWalls, "vidwall").await? else { return Ok(None) };
                let every = self.mix_rows(o, Rest::MoipSources, "transmitters").await?;
                for r in &all {
                    let from = sources(&r["supportedTx"].as_array().cloned().or_else(|| every.clone()));
                    let mut i = Item::new(r.get("id").and_then(plain).unwrap_or_default(), title(r, "A wall without a name"));
                    let along = json!({ "deviceId": dev, "vidwallId": r["id"] });
                    let tx = r["associations"].get("paired_tx").filter(|v| v.is_number()).cloned().unwrap_or(json!(0));
                    let mut b = along.clone();
                    b["associations"] = json!({});
                    i.fields.push(Field { key: "shows".into(), label: "Shows".into(), kind: K::Pick(from.clone()), value: tx, go: send(Rest::SetWall, b, &["associations", "paired_tx"]), warn: "The picture on all TVs of the wall changes at once.", person: false });
                    let mut b = along;
                    b["settings"] = json!({ "name": r["settings"]["name"], "index": r["settings"]["index"] });
                    i.fields.push(Field { key: "name".into(), label: "Name".into(), kind: K::Text(32), value: json!(i.title), go: send(Rest::SetWall, b, &["settings", "name"]), warn: "", person: false });
                    i.acts.push(Act { key: "delete", label: "Delete this wall".into(), says: format!("Delete the video wall \"{}\"?", i.title), warn: "Its TVs show a picture of their own again. The wall does not come back.", go: send(Rest::WallGone, json!({ "deviceId": dev, "vidwallId": r["id"] }), &[]), gone: true, end: None, done: "The wall is gone." });
                    if o.item == i.key {
                        i.info = self.see_av(o, Rest::MoipWall, &[("vidwallId", i.key.clone())]).await?.map(|v| info(layer(&v))).unwrap_or_default();
                    }
                    items.push(i);
                }
            }
            "sound" => {
                let unit = self.look_soft(&format!("av:{}", o.id), Rest::MoipUnit, &[], &[("deviceId", o.id.to_string()), ("unitId", "0".into())], o.again).await?;
                let ends: Vec<Value> = unit.as_ref().map(|u| layer(u)["associations"]["audio"]["rx"].as_array().cloned().unwrap_or_default()).unwrap_or_default();
                if ends.is_empty() {
                    return Ok(None);
                }
                let speakers = self.look_soft("sound", Rest::SpeakerList, &[], &[], false).await?;
                for e in &ends {
                    let Some(n) = plain(e) else { continue };
                    let Some(v) = self.see_av(o, Rest::MoipSound, &[("endpointId", n.clone())]).await? else { continue };
                    let s = layer(&v)["settings"].clone();
                    let mut i = Item::new(n.clone(), text(&s, "name").unwrap_or_else(|| format!("Zone {n}")));
                    let go = send(Rest::SetMoipSound, json!({ "deviceId": dev, "endpointId": e, "settings": {} }), &["settings"]);
                    let range = |v: &Value| Some((v[0].as_f64()?, v[1].as_f64()?));
                    if let Some((a, b)) = range(&s["supported_volume"]["range"]) {
                        i.fields.extend(of_record(&s, &go, &[("volume", "Volume", K::Num(a, b)), ("maxvolume", "Never louder than", K::Num(a, b))]).into_iter().map(|f| f.warn(LOUD)));
                    }
                    if s["mute"].is_array() && s["supported_output"].is_array() {
                        let mut g = go.clone();
                        g.at.push("mute".into());
                        i.fields.push(Field { key: "mute".into(), label: "Muted".into(), kind: K::Switch(s["supported_output"].clone(), json!([])), value: if s["mute"] == json!([]) { json!([]) } else { s["supported_output"].clone() }, go: g, warn: LOUD, person: false });
                    }
                    i.fields.extend(of_record(&s, &go, &[("delay", "Delay in milliseconds", K::Num(0.0, 250.0))]));
                    if s["sub"]["crossover_freq"].is_number() && text(&s["sub"], "crossover_type").is_some_and(|t| t != "none") {
                        let mut g = go.clone();
                        g.body["settings"] = json!({ "sub": {} });
                        i.fields.extend(of_record(&s, &g, &[("sub.crossover_freq", "The subwoofer takes over below (Hz)", K::Num(40.0, 250.0)), ("sub.crossover_slope", "How steep", picks(&[(12, "12"), (24, "24"), (48, "48")]))]));
                    }
                    if o.item == n {
                        for (b, l, kind) in [(6, "Bass", "lowshelf"), (7, "Treble", "highshelf")] {
                            if let Some(v) = self.see_av(o, Rest::MoipEq, &[("endpointId", n.clone()), ("biquadId", b.to_string())]).await? {
                                let v = layer(&v);
                                if v["gain"].is_number() && v["freq"].is_number() {
                                    let body = json!({ "deviceId": dev, "endpointId": e, "biquadId": b, "freq": v["freq"], "q": v["q"], "gain": v["gain"], "type": kind });
                                    i.fields.push(Field { key: kind.into(), label: l.into(), kind: K::Num(-12.0, 12.0), value: v["gain"].clone(), go: send(Rest::SetMoipEq, body, &["gain"]), warn: NOW, person: false });
                                }
                            }
                        }
                        let (a, z) = range(&s["supported_channel_volume_offset"]["range"]).unwrap_or((0.0, 0.0));
                        for c in s["supported_output"].as_array().into_iter().flatten().filter_map(plain).filter(|_| a < z) {
                            if let Some(v) = self.see_av(o, Rest::MoipChannel, &[("endpointId", n.clone()), ("channelId", c.clone())]).await? {
                                let v = layer(&v);
                                let r = if v["volume_offset"].is_number() { v } else { &v["settings"] };
                                i.fields.extend(of_record(r, &send(Rest::SetMoipChannel, json!({ "deviceId": dev, "endpointId": e, "channelId": c }), &[]), &[("volume_offset", "", K::Num(a, z))]).into_iter().map(|f| Field { key: format!("channel.{c}"), label: format!("Louder or quieter: {}", words(&c)), warn: NOW, ..f }));
                            }
                            if let Some(v) = self.see_av(o, Rest::MoipSpeaker, &[("endpointId", n.clone()), ("channelId", c.clone())]).await? {
                                let one = |v: &Value| Some(json!({ "family": text(v, "brand")?, "brand": text(v, "brand")?, "speakerName": text(v, "speakerName")? }));
                                let all: Vec<(Value, String)> = speakers.iter().flat_map(|l| list(l, "speakers")).filter_map(|r| Some((one(r)?, format!("{} {}", text(r, "brand")?, text(r, "speakerName")?)))).collect();
                                if let (Some(now), false) = (one(layer(&v)), all.is_empty()) {
                                    i.fields.push(Field { key: format!("speaker.{c}"), label: format!("Speaker: {}", words(&c)), kind: K::Pick(all), value: now, go: send(Rest::SetMoipSpeaker, json!({ "deviceId": dev, "endpointId": e, "channelIds": [c] }), &[]), warn: "The wrong model can sound bad, and too loud it can harm the speakers.", person: false });
                                }
                            }
                        }
                    }
                    let mut g = go;
                    g.body["settings"] = json!({ "test": { "enabled": true } });
                    g.at.extend(["test".into(), "enabled".into()]);
                    i.acts.push(Act { key: "tone", label: "Test tone for 4 seconds".into(), says: format!("Play the test tone in \"{}\" for 4 seconds? The volume there is {} now.", i.title, plain(&s["volume"]).unwrap_or_else(|| "not known".into())), warn: "It is loud. Tell the people in the room first. It ends by itself.", go: g, gone: false, end: Some(json!(false)), done: "The tone was played and ended." });
                    items.push(i);
                }
            }
            "layout" => {
                let v = self.look_soft(&format!("av:{}", o.id), Rest::MoipUnit, &[], &[("deviceId", o.id.to_string()), ("unitId", "0".into())], o.again).await?;
                let Some(u) = v.as_ref().map(layer) else { return Ok(None) };
                let Some(now) = u["settings"]["zoneconfig"].as_array() else { return Ok(None) };
                let (model, plugs) = (text(&u["status"], "model").unwrap_or_default(), AMPS.iter().find(|m| text(&u["status"], "model").as_deref() == Some(m.0)));
                let kinds: Option<Vec<&ZoneKind>> = now.iter().map(|k| ZONES.iter().find(|z| k == z.0)).collect();
                let mut i = Item::new("zones", if model.is_empty() { "This amplifier".into() } else { model });
                let mut from = 0;
                for (n, k) in now.iter().enumerate() {
                    let z = kinds.as_ref().map(|k| k[n]);
                    let used = z.map_or(0, |z| z.2);
                    i.info.push((format!("Zone {}", n + 1), z.map_or_else(|| plain(k).unwrap_or_default(), |z| if used == 1 { format!("{}, speaker output {}", z.1, from + 1) } else { format!("{}, speaker outputs {} to {}", z.1, from + 1, from + used) })));
                    from += used;
                }
                if let (Some(kinds), Some(&(_, all, subs, most)), Some(unit)) = (&kinds, plugs, u.get("id").filter(|v| v.is_number() || v.is_string())) {
                    let subs_left = subs - kinds.iter().filter(|z| z.3).count();
                    i.info.push(("Free".into(), format!("{} of {all} speaker outputs, {subs_left} of {subs} subwoofer outputs", all.saturating_sub(from))));
                    let mut picks = vec![(json!(now), "as it is now".to_string())];
                    if let Some(last) = kinds.last() {
                        picks.push((json!(now[..now.len() - 1]), format!("without the last one ({})", last.1)));
                    }
                    // What OvrC's page offers: only what fits, two outputs as one only on the big one and from an odd output on.
                    for z in ZONES.iter().filter(|z| now.len() < most && z.2 <= all.saturating_sub(from) && (!z.3 || subs_left > 0) && (!z.4 || (all == 12 && from % 2 == 0))) {
                        let mut l = now.clone();
                        l.push(json!(z.0));
                        picks.push((json!(l), format!("one more: {}", z.1)));
                    }
                    let go = send(Rest::SetMoipUnit, json!({ "deviceId": dev, "unitId": unit, "settings": {} }), &["settings", "zoneconfig"]);
                    i.fields.push(Field { key: "zones".into(), label: "Zones".into(), kind: K::Pick(picks), value: json!(now), go, warn: "The amplifier restarts, and every room on it is silent for a while. A zone that goes loses its name and its sound, and Composer has to be told, too.", person: true });
                }
                items.push(i);
            }
            "profiles" => {
                let Some(all) = self.mix_rows(o, Rest::MoipProfiles, "profiles").await? else { return Ok(None) };
                let kinds = [("lowshelf", "Bass"), ("highshelf", "Treble")];
                for r in &all {
                    let mut i = Item::new(r.get("id").and_then(plain).unwrap_or_default(), title(r, "A profile without a name"));
                    let go = send(Rest::SetProfile, json!({ "deviceId": dev, "profileId": i.key, "name": r["name"], "channels": r["channels"] }), &[]);
                    for (n, b) in r["channels"][0]["biquads"].as_array().into_iter().flatten().enumerate() {
                        let w = kinds.iter().find(|k| b["type"] == k.0).map_or_else(|| format!("Band {}", n + 1), |k| k.1.to_string());
                        let keys = [("gain", "how much (dB)", K::Num(-12.0, 12.0)), ("freq", "at (Hz)", K::Num(20.0, 20000.0)), ("q", "how narrow", K::Num(0.5, 3.0))].map(|(k, l, kind)| (format!("channels.0.biquads.{n}.{k}"), format!("{w}: {l}"), kind));
                        i.fields.extend(of_record(r, &go, &keys.iter().map(|(k, l, kind)| (k.as_str(), l.as_str(), kind.clone())).collect::<Vec<_>>()));
                    }
                    items.push(i);
                }
                // These do not belong to a device.
                if let Some(v) = self.look_soft("sound", Rest::SoundWords, &[], &[("class", "genreEQs".into())], false).await? {
                    items.push(Item { info: info(layer(&v)), ..Item::new("ready", "Ready-made ones of OvrC") });
                }
            }
            _ => {
                for (key, title, what, own) in [("system", "The system", Rest::MoipSystem, false), ("units", "Its units", Rest::MoipUnits, false), ("switch", "The rule in the switch", Rest::MoipRule, true)] {
                    let v = if own { self.look_soft(&format!("av:{}", o.id), what, &[], &[("deviceId", o.id.to_string())], o.again).await? } else { self.see_av(o, what, &[]).await? };
                    items.extend(v.map(|v| Item { info: info(layer(&v)), ..Item::new(key, title) }));
                }
                if items.is_empty() {
                    return Ok(None);
                }
            }
        }
        Ok(Some(items))
    }

    // --------------------------------------------------------------- a TV

    async fn tv_page(&self, o: &Of<'_>) -> AreaResult<Option<Vec<Item>>> {
        let dev = o.to.as_str();
        let Some(v) = self.see_av(o, Rest::Tv, &[]).await? else { return Ok(None) };
        let s = if layer(&v)["response"].is_object() { layer(&v)["response"].clone() } else { layer(&v).clone() };
        let mut i = Item::new("tv", "Now");
        let send = |what: Rest, k: &str| Go { what, on: Vec::new(), body: json!({ "deviceId": dev }), at: vec![k.into()] };
        if s["mute"].is_boolean() {
            i.fields.push(Field { key: "mute".into(), label: "Muted".into(), kind: K::Flag, value: s["mute"].clone(), go: send(Rest::TvMute, "mute"), warn: LOUD, person: false });
        }
        // Which pictures it can do stands only in its own record.
        let modes = o.device["settings"].as_array().into_iter().flatten().find(|x| x["settingName"] == "pictureMode").map(|x| offered(&x["valueMetaData"])).unwrap_or_default();
        if !modes.is_empty() && !s["pictureMode"].is_null() {
            i.fields.push(Field { key: "pictureMode".into(), label: "Picture".into(), kind: K::Pick(modes), value: s["pictureMode"].clone(), go: send(Rest::TvMode, "pictureMode"), warn: "Whoever watches sees it at once.", person: false });
        }
        i.info = info(&s);
        let mut items = vec![i];
        for (key, title, what) in [("inputs", "What is plugged in", Rest::TvInputs), ("output", "What it puts out", Rest::TvOutput), ("picture", "The picture", Rest::TvPicture)] {
            items.extend(self.see_av(o, what, &[]).await?.map(|v| Item { info: info(layer(&v)), ..Item::new(key, title) }));
        }
        Ok(Some(items))
    }

    // --------------------------------------------------------------- what the screen asks

    async fn av_items(&self, f: Fam, o: &Of<'_>, p: &Page) -> AreaResult<Option<Vec<Item>>> {
        match f {
            Fam::Amp => Box::pin(self.amp_page(o, p.key)).await,
            Fam::Mixer => Box::pin(self.mix_page(o, p.key)).await,
            Fam::Moip => Box::pin(self.moip_page(o, p.key)).await,
            Fam::Tv => Box::pin(self.tv_page(o)).await,
        }
    }
    /// The page of this kind of device: two kinds may have one of the same name.
    fn page_for(f: Fam, k: &str) -> AreaResult<&'static Page> {
        PAGES.iter().find(|p| p.fam == f && p.key == k).ok_or_else(|| bad("This device has no such page."))
    }

    /// Every amplifier, mixer, MoIP unit and TV of a house.
    pub(super) async fn av(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        let place = self.place(&l).await?;
        let all = self.device_rows(&l, a.bool_or("again", false)?).await?;
        let out: Vec<Value> = crate::house::rows(&all.v, &["items"])?.iter().filter_map(|d| {
            let f = family(d)?;
            let line = crate::house::Line::of(d);
            Some(json!({ "device": text(d, "deviceId")?, "name": name(d), "is": word_of(f), "line": line.key(), "line_says": line.says(), "address": crate::house::at_address(d) }))
        }).collect();
        let says = match out.len() { 0 => "This house has no amplifier, mixer, MoIP system or SunBrite TV in OvrC.".to_string(), 1 => "1 device for sound and pictures.".into(), n => format!("{n} devices for sound and pictures.") };
        Ok(json!({ "at": now(), "location": { "id": place.id, "name": place.name }, "devices": out, "says": says }))
    }
    pub(super) async fn av_device(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let (v, place, f) = self.his_av(&id, false).await?;
        let kept = self.kept_record("av", &id).map(|k| json!({ "at": k.0, "says": k.1["says"] }));
        Ok(json!({
            "at": now(), "device": id.as_str(), "name": name(&v), "is": word_of(f), "location": { "id": place.id, "name": place.name },
            "pages": PAGES.iter().filter(|p| p.fam == f).map(|p| json!({ "page": p.key, "title": p.title, "says": p.says })).collect::<Vec<_>>(),
            "back": kept, "secrets": f == Fam::Mixer, "walls": f == Fam::Moip,
        }))
    }
    pub(super) async fn av_page(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let (v, place, f) = self.his_av(&id, false).await?;
        let p = Desk::page_for(f, a.str("page")?)?;
        let to = if f == Fam::Moip { self.moip_id(&id, &v).await? } else { id.clone() };
        let item = a.str_or("item", "")?;
        let o = Of { id: &id, to: to.to_string(), place: &place, device: &v, item, again: a.bool_or("again", false)? };
        let items = self.av_items(f, &o, p).await?;
        let says = match &items { None => "OvrC gets nothing about this out of it. Either it cannot do this, or it does not answer now.", Some(l) if l.is_empty() => "There is nothing here yet.", _ => p.says };
        Ok(json!({ "at": now(), "device": id.as_str(), "name": name(&v), "page": p.key, "title": p.title, "says": says, "known": items.is_some(), "back": self.has_kept("av", &id), "items": items.unwrap_or_default().iter().map(Item::told).collect::<Vec<_>>() }))
    }
    /// What a source shows at this moment. It is the customer's screen, so it is not kept.
    pub(super) async fn av_picture(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let n = a.i64("source")?;
        let (v, _, f) = self.his_av(&id, true).await?;
        if f != Fam::Moip || n < 0 {
            return Err(bad("Only a source of a MoIP system has a picture to look at."));
        }
        let to = self.moip_id(&id, &v).await?;
        let v = self.look_once(Rest::MoipPicture, &[], &[("deviceId", to.to_string()), ("endpointId", n.to_string())], None).await?;
        let l = layer(&v);
        let data = ["image", "preview", "data", "response"].iter().find_map(|k| text(l, k)).or_else(|| l.as_str().map(str::to_string)).ok_or_else(|| AreaError::not_found("It gave no picture. Look whether the source is on."))?;
        let (mime, data) = match data.split_once(";base64,") { Some((m, d)) => (m.trim_start_matches("data:").to_string(), d.to_string()), None => ("image/jpeg".into(), data) };
        Ok(json!({ "at": now(), "device": id.as_str(), "source": n, "mime": mime, "data": data }))
    }
    /// The mixer's own sign-in and its network key, once.
    pub(super) async fn av_secrets(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let (v, _, f) = self.his_av(&id, true).await?;
        if f != Fam::Mixer {
            return Err(bad("Only a music mixer has these."));
        }
        let ask = [("deviceId", id.to_string())];
        let s = crate::soft(self.look_once(Rest::MixSignIn, &[], &ask, None).await)?;
        let k = crate::soft(self.look_once(Rest::MixKey, &[], &ask, None).await)?;
        Ok(json!({ "at": now(), "device": id.as_str(), "name": name(&v), "user": s.as_ref().and_then(|s| text(layer(s), "username")), "password": s.as_ref().and_then(|s| text(layer(s), "password")), "key": k.as_ref().and_then(|s| text(layer(s), "networkKey")) }))
    }

    // --------------------------------------------------------------- what changes something

    pub(super) async fn av_do(&self, t: &Todo, said: Option<String>) -> AreaResult {
        let any = Any::Av(Box::new(t.clone()));
        let id = t.device();
        // The old value goes back the same way it was changed.
        if let Todo::Back { device } = t {
            let kept = self.kept_record("av", device).ok_or_else(|| AreaError::not_found("Nothing was changed here from this computer, so there is nothing to put back."))?.1;
            let old = Todo::Set { device: device.clone(), page: page_of(&text(&kept, "page").unwrap_or_default())?.key, item: text(&kept, "item").unwrap_or_default(), key: text(&kept, "key").unwrap_or_default(), value: kept["value"].clone(), person: false };
            return self.av_set(&any, &old, said).await;
        }
        if matches!(t, Todo::Set { .. }) {
            return self.av_set(&any, t, said).await;
        }
        let (v, place, f) = self.his_av(id, said.is_some()).await?;
        self.it_answers(&v)?;
        let needs = match t { Todo::SignIn { .. } | Todo::Key { .. } | Todo::Message { .. } | Todo::Sound { .. } => Some(Fam::Mixer), Todo::Wall { .. } | Todo::Profile { .. } => Some(Fam::Moip), _ => None };
        if needs.is_some_and(|n| n != f) {
            return Err(bad("This device does not have this."));
        }
        let n = name(&v);
        let to = if f == Fam::Moip { self.moip_id(id, &v).await? } else { id.clone() };
        let stale = vec![format!("av:{id}")];
        let base = Step { name: n.clone(), busy: id.to_string(), stale, ..Default::default() };
        let more = json!({ "device": id.as_str() });
        match t {
            Todo::Do { page, item, act, gone, .. } => {
                let p = Desk::page_for(f, page)?;
                let o = Of { id, to: to.to_string(), place: &place, device: &v, item, again: true };
                let items = self.av_items(f, &o, p).await?.unwrap_or_default();
                let i = items.into_iter().find(|i| i.key == *item).ok_or_else(gone_already)?;
                let title = i.title;
                let x = i.acts.into_iter().find(|a| a.key == act).ok_or_else(|| bad("This one cannot do that."))?;
                if x.gone && !gone {
                    return Err(for_a_person("What is deleted here does not come back.".into()));
                }
                if !x.gone && *gone {
                    return Err(bad("This deletes nothing. It is asked with av_do."));
                }
                let mut warnings: Vec<String> = [x.warn].into_iter().filter(|w| !w.is_empty()).map(str::to_string).collect();
                warnings.push(first_time("it is on OvrC's own page of this device, too."));
                let s = Step { on: x.go.on.clone(), body: x.go.body.clone(), says: format!("{} It is \"{n}\" at {}.", x.says, place.name), warnings, typed: x.gone.then(|| title.clone()), keep: x.gone.then(|| ("av deleted", id.clone(), x.go.body.clone())), ..base };
                let went = self.step(&any, x.go.what, s, &said).await?;
                if let Some(end) = x.end {
                    tokio::time::sleep(Duration::from_secs(4)).await;
                    let mut b = x.go.body;
                    put(&mut b, &x.go.at, end);
                    // A tone must not go on because one answer was lost.
                    let mut quiet = false;
                    for _ in 0..2 {
                        let r = self.prepared(super::change::What::Rest { what: x.go.what, on: x.go.on.clone(), body: b.clone() })?;
                        quiet = self.send(r).await.is_ok_and(|w| w.clear());
                        if quiet {
                            break;
                        }
                    }
                    return Ok(told(&went, Some(quiet).filter(|q| !q), if quiet { x.done } else { "The tone was started, but OvrC did not say that it ended. Mute this room now, or take the plug of the amplifier out." }, more));
                }
                let left = if x.gone { self.av_items(f, &o, p).await?.map(|l| !l.iter().any(|i| i.key == *item)) } else { None };
                Ok(told(&went, left, if left == Some(false) { "It was sent, but it is still there. Look again in a minute." } else { x.done }, more))
            }
            Todo::Wall { name: w, tvs, wide, high, .. } => {
                let o = Of { id, to: to.to_string(), place: &place, device: &v, item: "", again: true };
                let all = self.mix_rows(&o, Rest::MoipTvs, "receivers").await?.unwrap_or_default();
                let names: Vec<String> = tvs.iter().map(|n| all.iter().find(|r| number(r, "endpointId") == Some(*n)).map(|r| text(r, "name").unwrap_or_else(|| format!("TV {n}")))).collect::<Option<_>>().ok_or_else(gone_already)?;
                let s = Step { body: json!({ "deviceId": to.as_str(), "associations": { "group_rx": tvs }, "settings": { "name": w, "width": wide, "height": high } }), says: format!("Make the video wall \"{w}\" at {}, {wide} across and {high} down, from: {}?", place.name, names.join(", ")), warnings: vec!["These TVs show one picture together then.".into(), first_time("make it on OvrC's own page of the MoIP system.")], ..base };
                let went = self.step(&any, Rest::WallNew, s, &said).await?;
                let there = self.mix_rows(&o, Rest::MoipWalls, "vidwall").await?.map(|l| l.iter().any(|r| text(&r["settings"], "name").as_deref() == Some(w)));
                Ok(told(&went, there, if there == Some(true) { "The wall is there." } else { "It was sent. Look at the walls again in a minute." }, more))
            }
            Todo::Profile { name: w, from, .. } => {
                let o = Of { id, to: to.to_string(), place: &place, device: &v, item: "", again: true };
                let all = self.mix_rows(&o, Rest::MoipProfiles, "profiles").await?.unwrap_or_default();
                if all.iter().any(|r| text(r, "name").is_some_and(|n| n.eq_ignore_ascii_case(w))) {
                    return Err(bad("A profile has this name already."));
                }
                let r = all.iter().find(|r| r.get("id").and_then(plain).as_deref() == Some(from)).ok_or_else(gone_already)?;
                let s = Step { body: json!({ "deviceId": to.as_str(), "name": w, "channels": r["channels"] }), says: format!("Make the sound profile \"{w}\" at {}, as a copy of \"{}\"?", place.name, text(r, "name").unwrap_or_default()), warnings: vec![first_time("make it on OvrC's own page of the MoIP system.")], ..base };
                let went = self.step(&any, Rest::ProfileNew, s, &said).await?;
                let there = self.mix_rows(&o, Rest::MoipProfiles, "profiles").await?.map(|l| l.iter().any(|r| text(r, "name").as_deref() == Some(w)));
                Ok(told(&went, there, if there == Some(true) { "The profile is there." } else { "It was sent. Look again in a minute." }, more))
            }
            Todo::Message { name: w, file, zones, .. } => {
                let o = Of { id, to: to.to_string(), place: &place, device: &v, item: "", again: true };
                let all = self.mix_rows(&o, Rest::MixMessages, "messages").await?.ok_or_else(|| bad("This mixer plays no announcements, or it does not answer now."))?;
                if all.iter().any(|r| is(r, "isActive") != Some(false) && text(r, "name").is_some_and(|n| n.eq_ignore_ascii_case(w))) {
                    return Err(bad("An announcement has this name already."));
                }
                let files = self.mix_rows(&o, Rest::MixFiles, "audioFiles").await?.unwrap_or_default();
                let plays = files.iter().find(|f| number(f, "id") == Some(*file)).ok_or_else(gone_already)?;
                let rooms = self.mix_rows(&o, Rest::MixZones, "zones").await?.unwrap_or_default();
                let names: Vec<String> = zones.iter().map(|z| rooms.iter().find(|r| number(r, "id") == Some(*z)).map(|r| text(r, "name").unwrap_or_else(|| format!("Zone {z}")))).collect::<Option<_>>().ok_or_else(gone_already)?;
                let most = |k: &str| all.iter().filter_map(|r| number(r, k)).max().unwrap_or(0).max(0) + 1;
                // As OvrC's page makes a new one: every zone goes along, and the music is off while it plays.
                let body = json!({
                    "deviceId": id.as_str(), "isActive": true, "id": most("id"), "order": most("order"), "name": w, "preDelay": 0, "postDelay": 0, "ducking": -60, "repeats": 0,
                    "playbackZones": rooms.iter().map(|r| json!({ "zoneId": r["id"], "name": r["name"], "volume": 0, "enabled": number(r, "id").is_some_and(|n| zones.contains(&n)) })).collect::<Vec<_>>(),
                    "audioEntities": [{ "order": 0, "audioFileId": plays["id"], "volume": 0, "postGapDuration": 0 }],
                });
                let s = Step { body, says: format!("Make the announcement \"{w}\" on \"{n}\" at {}? It plays {} in: {}.", place.name, text(plays, "name").unwrap_or_else(|| "a sound file".into()), names.join(", ")), warnings: vec!["Nothing is heard now. When it is played, the music goes down to -60 dB; that can be changed on this page.".into(), first_time("make it on OvrC's own page of this mixer.")], ..base };
                let went = self.step(&any, Rest::SetMessage, s, &said).await?;
                let there = self.mix_rows(&o, Rest::MixMessages, "messages").await?.map(|l| l.iter().any(|r| is(r, "isActive") != Some(false) && text(r, "name").as_deref() == Some(w)));
                Ok(told(&went, there, if there == Some(true) { "The announcement is there. \"Play it now\" lets you hear it." } else { "It was sent. Look again in a minute." }, more))
            }
            Todo::Sound { file, .. } => {
                let path = std::path::Path::new(file);
                let size = std::fs::metadata(path).map_err(|_| AreaError::not_found("This file is not there."))?.len();
                if size > 1 << 20 {
                    return Err(bad("OvrC takes a WAV file of 1 MB at most. That is about 5 seconds in stereo or 10 in mono (48 kHz, 16 bit)."));
                }
                let b = std::fs::read(path).map_err(|_| AreaError::not_found("This file cannot be read."))?;
                wav(&b)?;
                let w = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let o = Of { id, to: to.to_string(), place: &place, device: &v, item: "", again: true };
                let files = self.mix_rows(&o, Rest::MixFiles, "audioFiles").await?.ok_or_else(|| bad("This mixer plays no sound files, or it does not answer now."))?;
                if files.iter().any(|f| text(f, "name").is_some_and(|n| n.eq_ignore_ascii_case(&w))) {
                    return Err(bad("A sound file with this name is on it already."));
                }
                let body = json!({ "audioFile": { "name": w, "type": "audio/wav", "bytes": b.iter().map(|b| *b as char).collect::<String>() }, "deviceId": id.as_str() });
                let s = Step { body, says: format!("Put the sound file \"{w}\" on \"{n}\" at {}?", place.name), warnings: vec!["Nothing is heard now. It is for announcements.".into(), first_time("put it there on OvrC's own page of this mixer.")], ..base };
                let went = self.step(&any, Rest::FileNew, s, &said).await?;
                let there = self.mix_rows(&o, Rest::MixFiles, "audioFiles").await?.map(|l| l.len() > files.len());
                Ok(told(&went, there, if there == Some(true) { "The sound file is on the mixer. Now make an announcement of it." } else { "It was sent. Look again in a minute." }, more))
            }
            Todo::SignIn { user, password, .. } => {
                let s = Step { body: json!({ "deviceId": id.as_str(), "username": user, "password": password.as_str() }), says: format!("Change the sign-in of \"{n}\" at {} itself? The new user is \"{user}\".", place.name), warnings: vec!["Whatever signs in to the mixer with the old one stops working, also Control4.".into(), first_time("change it on OvrC's own page of this device.")], typed: Some(n), ..base };
                self.step_told(&any, Rest::SetMixSignIn, s, &said, "It was sent. Show the sign-in again to see that it took.").await
            }
            Todo::Key { key, house, .. } => {
                let s = Step { body: json!({ "deviceId": id.as_str(), "networkKey": key.as_str(), "saveToLocation": house }), says: format!("Change the network key of \"{n}\" at {}{}?", place.name, if *house { ", and keep it for the whole house" } else { "" }), warnings: vec!["Other mixers of this house with the old key do not find it any more.".into(), first_time("change it on OvrC's own page of this device.")], typed: Some(n), ..base };
                self.step_told(&any, Rest::SetMixKey, s, &said, "It was sent. Show the key again to see that it took.").await
            }
            Todo::Set { .. } | Todo::Back { .. } => unreachable!("above"),
        }
    }

    async fn av_set(&self, any: &Any, t: &Todo, said: Option<String>) -> AreaResult {
        let Todo::Set { device: id, page, item, key, value, person } = t else { unreachable!("only a setting") };
        let (v, place, f) = self.his_av(id, said.is_some()).await?;
        self.it_answers(&v)?;
        let p = Desk::page_for(f, page)?;
        let to = if f == Fam::Moip { self.moip_id(id, &v).await? } else { id.clone() };
        let o = Of { id, to: to.to_string(), place: &place, device: &v, item, again: true };
        let i = self.av_items(f, &o, p).await?.unwrap_or_default().into_iter().find(|i| i.key == *item).ok_or_else(gone_already)?;
        let x = i.fields.into_iter().find(|x| x.key == *key).ok_or_else(|| AreaError::not_found("This one does not have this setting."))?;
        if x.person && !person {
            return Err(for_a_person(if x.warn.is_empty() { "This decides what the whole house hears.".into() } else { x.warn.to_string() }));
        }
        // A value that is put back comes as OvrC had it, a new one as the screen has it.
        let new = if let (Any::Av(b), K::Switch(on, off)) = (any, &x.kind) { if matches!(**b, Todo::Back { .. }) { if same(value, on) { on.clone() } else { off.clone() } } else { x.new(value)? } } else { x.new(value)? };
        if same(&new, &x.value) {
            return Err(bad(format!("{} of \"{}\" is {} already.", x.label, i.title, x.words(&new))));
        }
        let mut body = x.go.body.clone();
        put(&mut body, &x.go.at, new.clone());
        let n = name(&v);
        let says = format!("{} of \"{}\": {} instead of {}? It is \"{n}\" at {}.", x.label, i.title, x.words(&new), x.words(&x.value), place.name);
        let mut warnings: Vec<String> = [x.warn].into_iter().filter(|w| !w.is_empty()).map(str::to_string).collect();
        warnings.push(first_time(if x.person { "change it on OvrC's own page of this device." } else { "\"Put back\" sets the old value again, or change it on OvrC's own page of this device." }));
        let kept = json!({ "page": page, "item": item, "key": key, "value": x.value, "says": format!("{} of \"{}\" was {}", x.label, i.title, x.words(&x.value)) });
        let s = Step { on: x.go.on.clone(), body, name: n, says, warnings, typed: None, busy: id.to_string(), keep: (!x.person).then(|| ("av", id.clone(), kept)), stale: vec![format!("av:{id}")] };
        let went = self.step(any, x.go.what, s, &said).await?;
        // A name can be the name of the item, not its number, so the same item is found again.
        let after = self.av_items(f, &o, p).await?.unwrap_or_default().into_iter().find(|i| i.key == *item).and_then(|i| i.fields.into_iter().find(|x| x.key == *key));
        let done = after.as_ref().map(|a| same(&a.value, &new));
        let says = match (done, &after) { (Some(true), _) => format!("Done: {} is {} now.", x.label, x.words(&new)), (_, Some(a)) => format!("It was sent, but {} is still {}. Look again in a minute.", x.label, a.words(&a.value)), _ => "It was sent. Look again in a minute.".into() };
        Ok(told(&went, done, says, json!({ "device": id.as_str(), "page": page, "item": item })))
    }
}
/// How OvrC's page calls a zone, what it is, how many speaker outputs it takes, whether it takes a subwoofer output, and
/// whether two outputs work as one.
type ZoneKind = (&'static str, &'static str, usize, bool, bool);
const ZONES: &[ZoneKind] = &[
    ("1p0", "mono", 1, false, false),
    ("1p1", "mono with a powered subwoofer", 1, true, false),
    ("bridge1p0", "mono, two outputs as one", 2, false, true),
    ("bridge1p1", "mono, two outputs as one, with a powered subwoofer", 2, true, true),
    ("2p0", "stereo", 2, false, false),
    ("2p1", "stereo with a powered subwoofer", 2, true, false),
    ("2p1sub", "stereo with a subwoofer on a speaker output", 3, false, false),
    ("2p1bsub", "stereo with a subwoofer on two outputs as one", 4, false, true),
    ("bridge2p0", "stereo, two outputs as one for each side", 4, false, true),
    ("bridge2p1", "stereo, two outputs as one for each side, with a powered subwoofer", 4, true, true),
    ("3p0", "left, center, right", 3, false, false),
    ("3p1", "left, center, right with a powered subwoofer", 3, true, false),
    ("3p1sub", "left, center, right with a subwoofer on a speaker output", 4, false, false),
    ("3p1bsub", "left, center, right with a subwoofer on two outputs as one", 5, false, true),
    ("5p1", "surround with a powered subwoofer", 5, true, false),
    ("5p1sub", "surround with a subwoofer on a speaker output", 6, false, false),
    ("5p1bsub", "surround with a subwoofer on two outputs as one", 7, false, true),
];
/// The MoIP amplifiers OvrC's page knows: speaker outputs, subwoofer outputs, and how many zones at most.
const AMPS: &[(&str, usize, usize, usize)] = &[("EA-MOIP-AMP-12D-100", 12, 6, 6), ("EA-MOIP-AMP-6D-50", 6, 3, 3), ("EA-MOIP-AMP-3D-50", 3, 1, 1)];

/// What OvrC's page takes: WAV, 48 or 96 kHz, 16, 24 or 32 bit, mono or stereo.
fn wav(b: &[u8]) -> AreaResult<()> {
    let n = |at: usize, len: usize| b.get(at..at + len).map(|b| b.iter().rev().fold(0usize, |a, b| a << 8 | *b as usize));
    if b.get(..4) != Some(b"RIFF".as_slice()) || b.get(8..12) != Some(b"WAVE".as_slice()) {
        return Err(bad("This is no WAV file. OvrC takes nothing else here."));
    }
    let mut at = 12;
    while let (Some(name), Some(len)) = (b.get(at..at + 4), n(at + 4, 4)) {
        if name == b"fmt " {
            let (ch, rate, bits) = (n(at + 10, 2), n(at + 12, 4), n(at + 22, 2));
            return if matches!(ch, Some(1 | 2)) && matches!(rate, Some(48000 | 96000)) && matches!(bits, Some(16 | 24 | 32)) {
                Ok(())
            } else {
                Err(bad(format!("The mixer plays WAV with 48 or 96 kHz, 16, 24 or 32 bit, mono or stereo. This one has {} kHz, {} bit and {} channels. Save it again in one of these.", rate.unwrap_or(0) as f64 / 1000.0, bits.unwrap_or(0), ch.unwrap_or(0))))
            };
        }
        at = at.saturating_add(8).saturating_add(len).saturating_add(len % 2);
    }
    Err(bad("This WAV file does not say how it was made. Save it again."))
}
fn gone_already() -> AreaError {
    AreaError::not_found("This is not there any more. Press Refresh.")
}
/// The bands of the home amplifier.
fn bands(l: &Value, out: &Value, what: [Rest; 4], go: &dyn Fn(Rest, Value, &str) -> Go) -> Vec<Item> {
    l.as_array().into_iter().flatten().enumerate().map(|(n, b)| {
        let mut i = Item::new(format!("band{n}"), format!("Band {}", n + 1));
        for ((k, label, kind), w) in [("enabled", "On", K::Flag), ("freq", "At (Hz)", K::Num(20.0, 20000.0)), ("gain", "How much (dB)", K::Num(-12.0, 12.0)), ("q", "How narrow", K::Num(0.5, 3.0))].into_iter().zip(what) {
            if b[k].is_boolean() || b[k].is_number() {
                i.fields.push(Field { key: k.into(), label: label.into(), kind, value: b[k].clone(), go: go(w, json!({ "index": n, "output": out }), k), warn: NOW, person: false });
            }
        }
        i
    }).collect()
}
