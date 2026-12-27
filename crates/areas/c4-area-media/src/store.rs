//! The media lists the controller keeps: the channels and stations of a cable box, satellite
//! receiver or tuner, the albums and movies of a storage device or disc changer, and the
//! playlists. This is what Composer's Media view edits.
//!
//! Every call below was sent to a sealed controller (Director 4.3.0, 2026-12-23) and read back.
//! The parameter names are the ones the controller's own media module reads; a first try with
//! each of them showed in the read-back, nothing here is a guess.
//!
//! | Call | Parameters | What it does |
//! |---|---|---|
//! | `GetMediaByDevice` | `iddevice`, `type` | `<broadcasts>`, `<albums>` or `<movies>` with one element for every entry |
//! | `GetMediaByType` | `type` = `PLAYLIST` | `<playlists><playlist><id/><title/></playlist>..` |
//! | `GetMediaInfo` | `idmedia`, `type` | one entry; a playlist with its `<songs>`; an entry that is gone comes back empty |
//! | `AddMediaInfo` | `iddevice`, `type`, `location`, `info` | `info` is the entry as XML text; answers the new number, or 0 when the device already has this name at this location |
//! | `ModifyMediaInfo` | `iddevice`, `idmedia`, `type`, `location`, `info` | a field left out keeps its value, an empty one is emptied; a channel does not become a station |
//! | `ModifyMediaInfo` of an `ALBUM` with `<songs>` | | takes these songs in place of all it had; every track gets a new number and leaves its playlists |
//! | `RemoveMediaData` | `iddevice`, `idmedia`, `type` | one entry (`SONG`: one track of an album) |
//! | `RemoveMediaByDevice` | `iddevice`, `type` | everything of that kind; either broadcast type empties channels and stations together |
//! | `AddSongToPlaylist`, `RemoveSongFromPlaylist` | `idplaylist`, `idsong` | |
//!
//! The fields of an entry, as the controller answers them: a broadcast has `name`, `location`
//! (the channel), `genre`, `description`; whether it is a station is its type
//! (`BROADCAST_AUDIO`), a field `audio_only` in `info` is ignored. An album has `title`, `artist`,
//! `location`, `genre`, `record_label`, `release_date`, `description` and `<songs><song>` with
//! `name`, `artist`, `location`, `track_no`. A movie has `title`, `location`, `genre`, `rating`,
//! `length`, `release_date`, `release_company`, `directors`, `cast`, `description`,
//! `aspect_ratio`. A playlist has `title`.
//!
//! **Never sent from here:** one of these calls without its `type` (the controller goes down), and
//! the calls of FACTS-TESTED-AGENTS.md part 3. Not known, so not offered: the online lookup of a
//! lineup or an album, scanning.
//!
//! **Pictures** (the art of an album or movie, the logo of a channel). `info` takes `<cover_art>` with a JPEG as
//! base64. The controller writes it in four sizes and answers the name it gave it in `<img>`; an album and a movie
//! also give the picture back in `<cover_art>`. `<img></img>` takes it off and leaves the files there, and `<img>`
//! with that name brings it back; a picture that is replaced, or whose entry is removed, is deleted. So it is taken
//! off first wherever Undo has to bring it back. **Only a JPEG is ever sent**: a PNG gave no picture, and a GIF
//! took the sealed controller down.

use crate::model::{self, classify, Group};
use crate::played;
use c4_ctx::c4_core::{decode, Element, Param};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, Value};
use std::collections::HashMap;
use std::time::Duration;

/// The ops of this file.
pub const OPS: [&str; 14] = [
    "media_played", "media_counts", "media_art", "media_list", "media_add", "media_edit", "media_remove", "media_clear", "media_import", "playlists", "playlist_add", "playlist_rename", "playlist_remove", "playlist_songs",
];

/// The first two numbers of a version: `4.3.0.766019-res` is 4 and 3.
pub fn release(version: &str) -> Option<(u32, u32)> {
    let mut n = version.trim().split('.');
    Some((n.next()?.parse().ok()?, n.next()?.parse().ok()?))
}

/// Every call of this file was sent to sealed controllers with OS 4.3.0 and with 3.4.2 (channels, stations, albums,
/// movies, playlists: made, changed, removed, put back). A media call that goes wrong takes a controller down, so one
/// whose media part is older than 3.4 is told no, in words, until this was tried on one like it.
pub async fn tried_here(ctx: &Ctx) -> AreaResult<()> {
    let c = ctx.clone();
    let version = ctx
        .cached("media:store:version", Duration::from_secs(600), || async move {
            let d = c.director().await?;
            let all = decode::versions(&d.version_info().await?.check()?.root);
            Ok(all.into_iter().find(|v| v.name == "MediaManager").map(|v| v.version).unwrap_or_default())
        })
        .await?;
    match release(&version) {
        Some(v) if v >= (3, 4) => Ok(()),
        _ => Err(AreaError::unsupported(format!(
            "The media lists were tried on OS 3.4 and 4.3 only. The media part of this controller says \"{version}\", so nothing is sent to it: a media call that goes wrong takes a controller down. Try it on a test controller of that version first."
        ))),
    }
}

/// One kind of entry.
#[derive(Debug)]
pub struct Kind {
    /// Our word for it in the API.
    pub key: &'static str,
    /// Shown to a person.
    pub label: &'static str,
    /// The controller's type word.
    pub wire: &'static str,
    /// The element of one entry.
    root: &'static str,
    /// What its place is called: a channel number, a slot, a file.
    pub place: &'static str,
    /// Whether an entry needs a place.
    needs_place: bool,
    /// `(our name, the controller's element)`. The first one is the name of the entry.
    pub fields: &'static [(&'static str, &'static str)],
}

/// Every kind this area edits.
pub const KINDS: [Kind; 4] = [
    Kind { key: "channel", label: "Channel", wire: "BROADCAST_VIDEO", root: "broadcast", place: "channel", needs_place: true, fields: &[("name", "name"), ("description", "description"), ("genre", "genre")] },
    Kind { key: "station", label: "Station", wire: "BROADCAST_AUDIO", root: "broadcast", place: "channel", needs_place: true, fields: &[("name", "name"), ("description", "description"), ("genre", "genre")] },
    Kind {
        key: "album",
        label: "Album",
        wire: "ALBUM",
        root: "album",
        place: "location",
        needs_place: false,
        fields: &[("name", "title"), ("artist", "artist"), ("genre", "genre"), ("year", "release_date"), ("label", "record_label"), ("notes", "description")],
    },
    Kind {
        key: "movie",
        label: "Movie",
        wire: "MOVIE",
        root: "movie",
        place: "location",
        needs_place: true,
        fields: &[
            ("name", "title"),
            ("genre", "genre"),
            ("rating", "rating"),
            ("run_time", "length"),
            ("released", "release_date"),
            ("studio", "release_company"),
            ("director", "directors"),
            ("cast", "cast"),
            ("synopsis", "description"),
            ("aspect_ratio", "aspect_ratio"),
        ],
    },
];

const PLAYLIST: &str = "PLAYLIST";

fn kind(key: &str) -> AreaResult<&'static Kind> {
    KINDS.iter().find(|k| k.key == key).ok_or_else(|| AreaError::bad_request(format!("\"{key}\" is not a kind of media. The kinds are channel, station, album and movie.")))
}

/// The kinds a device keeps: a cable box channels and stations, a storage device albums and movies.
pub fn kinds_of(group: Option<Group>) -> &'static [&'static str] {
    match group {
        Some(Group::Broadcast) => &["channel", "station"],
        Some(Group::Stored) => &["album", "movie"],
        _ => &[],
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

/// One entry as the API gives it, from the controller's element.
pub fn entry(k: &Kind, e: &Element) -> Option<Value> {
    let id = e.child_text("id")?.trim().parse::<i64>().ok()?;
    let mut out = json!({ "id": id, "kind": k.key, "location": e.child_text("location").unwrap_or("").trim() });
    for (ours, tag) in k.fields {
        out[*ours] = json!(e.child_text(tag).unwrap_or("").trim());
    }
    // A name is short: a text as long as a picture is not one.
    let art = e.child_text("img").unwrap_or("").trim();
    if !art.is_empty() && art.len() < 200 {
        out["art"] = json!(art);
    }
    if k.key == "album" {
        let tracks: Vec<Value> = e
            .child("songs")
            .map(|s| s.children_named("song").map(song).collect())
            .unwrap_or_default();
        out["tracks"] = json!(tracks);
    }
    Some(out)
}

fn song(s: &Element) -> Value {
    let t = |n: &str| s.child_text(n).unwrap_or("").trim().to_string();
    json!({
        "id": t("id").parse::<i64>().ok(),
        "name": t("name"),
        "artist": t("artist"),
        "location": t("location"),
        "track": t("track_no").parse::<i64>().ok(),
        "album": t("album_title"),
        "genre": t("genre"),
    })
}

/// The entries of a `GetMediaByDevice` reply.
pub fn entries(k: &Kind, root: &Element) -> Vec<Value> {
    root.iter(k.root).filter_map(|e| entry(k, e)).collect()
}

/// The `info` text for an add or a change: only the fields that are named, so a change leaves the
/// others alone. `tracks` of an album go in as its songs.
pub fn info_xml(k: &Kind, fields: &Value) -> String {
    let mut out = format!("<{}>", k.root);
    for (ours, tag) in k.fields {
        if let Some(v) = fields.get(*ours).filter(|v| !v.is_null()) {
            out.push_str(&format!("<{tag}>{}</{tag}>", xml_escape(&text(v))));
        }
    }
    // A new picture, or the name of one the controller has. An empty name takes it off.
    if let Some(p) = fields["picture"].as_str().filter(|p| !p.is_empty()) {
        out.push_str(&format!("<cover_art>{p}</cover_art>"));
    } else if let Some(a) = fields["art"].as_str() {
        out.push_str(&format!("<img>{}</img>", xml_escape(a)));
    }
    if let Some(tracks) = fields.get("tracks").and_then(Value::as_array).filter(|_| k.key == "album") {
        out.push_str("<songs>");
        for (i, t) in tracks.iter().enumerate() {
            let track = t.get("track").and_then(Value::as_i64).unwrap_or(i as i64 + 1);
            out.push_str(&format!(
                "<song><name>{}</name><artist>{}</artist><location>{}</location><track_no>{track}</track_no></song>",
                xml_escape(&text(&t["name"])),
                xml_escape(&text(&t["artist"])),
                xml_escape(&text(&t["location"])),
            ));
        }
        out.push_str("</songs>");
    }
    out.push_str(&format!("</{}>", k.root));
    out
}

/// One entry of an export file: the controller's own element (`<album>`, `<movie>` or `<broadcast>`) with the
/// same tags as [`info_xml`], but without the entry number or the cover-art file (another controller gives its
/// own). Songs of an album come with it.
fn entry_xml(k: &Kind, e: &Value) -> String {
    let mut out = format!("<{}>", k.root);
    let loc = text(&e["location"]);
    if !loc.is_empty() {
        out.push_str(&format!("<location>{}</location>", xml_escape(&loc)));
    }
    for (ours, tag) in k.fields {
        let v = text(&e[*ours]);
        if !v.is_empty() {
            out.push_str(&format!("<{tag}>{}</{tag}>", xml_escape(&v)));
        }
    }
    if k.key == "album" {
        if let Some(tracks) = e["tracks"].as_array().filter(|t| !t.is_empty()) {
            out.push_str("<songs>");
            for (i, t) in tracks.iter().enumerate() {
                let track = t.get("track").and_then(Value::as_i64).unwrap_or(i as i64 + 1);
                out.push_str(&format!(
                    "<song><name>{}</name><artist>{}</artist><location>{}</location><track_no>{track}</track_no></song>",
                    xml_escape(&text(&t["name"])),
                    xml_escape(&text(&t["artist"])),
                    xml_escape(&text(&t["location"])),
                ));
            }
            out.push_str("</songs>");
        }
    }
    out.push_str(&format!("</{}>", k.root));
    out
}

/// A device's media list as the controller's own XML: `<media>` with `<albums>`, `<movies>` or `<broadcasts>`
/// inside, one `<album>`, `<movie>` or `<broadcast>` for each entry. The same shape the Director returns (proven
/// read-only on the lab, see `library::media_rows`) and the one Composer reads and writes, so a list carries from
/// a Composer job to here and back. The entry number is left out: it is this controller's, not the next one's.
pub fn list_to_xml(entries: &[Value]) -> String {
    let kind_of = |e: &Value| KINDS.iter().find(|k| k.key == e["kind"].as_str().unwrap_or(""));
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<media>");
    for (container, root) in [("broadcasts", "broadcast"), ("albums", "album"), ("movies", "movie")] {
        let group: Vec<&Value> = entries.iter().filter(|e| kind_of(e).is_some_and(|k| k.root == root)).collect();
        if group.is_empty() {
            continue;
        }
        out.push_str(&format!("<{container}>"));
        for e in group {
            if let Some(k) = kind_of(e) {
                out.push_str(&entry_xml(k, e));
            }
        }
        out.push_str(&format!("</{container}>"));
    }
    out.push_str("</media>");
    out
}

/// One entry read from an export file, as `media_import` takes it: kind, name, location and the fields, with an
/// album's songs. No entry number: the controller gives one on import.
fn from_element(k: &Kind, e: &Element) -> Value {
    let mut out = json!({ "kind": k.key, "location": e.child_text("location").unwrap_or("").trim() });
    for (ours, tag) in k.fields {
        let v = e.child_text(tag).unwrap_or("").trim();
        if !v.is_empty() {
            out[*ours] = json!(v);
        }
    }
    if k.key == "album" {
        if let Some(songs) = e.child("songs") {
            let tracks: Vec<Value> = songs
                .children_named("song")
                .map(|sg| {
                    json!({
                        "name": sg.child_text("name").unwrap_or("").trim(),
                        "artist": sg.child_text("artist").unwrap_or("").trim(),
                        "location": sg.child_text("location").unwrap_or("").trim(),
                        "track": sg.child_text("track_no").and_then(|t| t.trim().parse::<i64>().ok()),
                    })
                })
                .collect();
            if !tracks.is_empty() {
                out["tracks"] = json!(tracks);
            }
        }
    }
    out
}

/// The entries of a media list XML, as `media_import` takes them. Lenient about the wrapper: every `<album>`,
/// `<movie>` and `<broadcast>` in the document is read, wherever it sits, so a file Composer wrote loads whatever
/// it wraps them in. A `<broadcast>` does not say whether it is a channel or a station, so the device it goes to
/// decides (`broadcast_kind`: "channel" for a cable or satellite box, "station" for a tuner).
pub fn list_from_xml(xml: &str, broadcast_kind: &str) -> Vec<Value> {
    let Ok(root) = Element::parse(xml) else { return Vec::new() };
    let bk = KINDS.iter().find(|k| k.key == broadcast_kind).unwrap_or(&KINDS[0]);
    let mut out = Vec::new();
    for e in root.iter("broadcast") {
        out.push(from_element(bk, e));
    }
    for e in root.iter("album") {
        out.push(from_element(&KINDS[2], e));
    }
    for e in root.iter("movie") {
        out.push(from_element(&KINDS[3], e));
    }
    out
}

/// The picture of a call, if it has one: a JPEG as base64, and nothing else. Any other kind takes a controller down.
fn picture(raw: &Value) -> AreaResult<bool> {
    let Some(p) = raw["picture"].as_str().filter(|p| !p.is_empty()) else { return Ok(false) };
    let jpeg = p.starts_with("/9j/") && p.len() % 4 == 0 && p.trim_end_matches('=').bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/');
    if !jpeg {
        return Err(AreaError::bad_request("The picture must be a JPEG, as base64. The controller takes no other kind."));
    }
    if p.len() > 1_500_000 {
        return Err(AreaError::bad_request("The picture is too big. The controller keeps it at 600 by 600 at most: make it that size first."));
    }
    Ok(true)
}

/// Take the pictures off these entries, so that the controller keeps the files when the entries go.
async fn keep_art(ctx: &Ctx, device: i64, gone: &[(&'static Kind, Value)]) -> AreaResult<()> {
    for (k, e) in gone.iter().filter(|(_, e)| e["art"].is_string()) {
        ctx.call(
            "ModifyMediaInfo",
            &[Param::number("iddevice", device), Param::number("idmedia", e["id"].as_i64().unwrap_or(0)), Param::string("type", k.wire), Param::string("location", text(&e["location"])), Param::string("info", format!("<{0}><img></img></{0}>", k.root))],
        )
        .await?;
    }
    Ok(())
}

/// Op `media_art`: the picture of an album or a movie as the controller keeps it.
pub async fn media_art(ctx: &Ctx, args: &Args) -> AreaResult {
    let (id, k) = (args.i64("id")?, kind(args.str("kind")?)?);
    let r = ctx.call("GetMediaInfo", &[Param::number("idmedia", id), Param::string("type", k.wire)]).await?;
    let e = r.root.iter(k.root).next().ok_or_else(|| AreaError::not_found(format!("There is no {} {id}.", k.key)))?;
    let name = e.child_text("img").unwrap_or("").trim();
    let data: String = e.child_text("cover_art").unwrap_or("").split_whitespace().collect();
    Ok(json!({ "id": id, "kind": k.key, "art": if name.is_empty() { Value::Null } else { json!(name) }, "picture": if data.is_empty() { Value::Null } else { json!(data) } }))
}

/// What a room says is on, by its type word and number, with the name the media list has for it. `null`: a kind that has no
/// list here, or an entry that is gone.
pub async fn titled(ctx: &Ctx, wire: &str, id: i64) -> AreaResult<Value> {
    if wire == PLAYLIST {
        tried_here(ctx).await?;
        return Ok(playlist_list(ctx).await?.into_iter().find(|p| p["id"].as_i64() == Some(id)).map(|p| json!({ "kind": "playlist", "id": id, "name": p["name"] })).unwrap_or(Value::Null));
    }
    let Some(k) = KINDS.iter().find(|k| k.wire == wire) else { return Ok(Value::Null) };
    tried_here(ctx).await?;
    Ok(one(ctx, id, k).await?.map(|e| json!({ "kind": k.key, "id": id, "name": e["name"], "location": e["location"] })).unwrap_or(Value::Null))
}

/// The order a list is read in: channels and stations by their number, albums and movies by title. The controller gives
/// them in the order they were made, so one that Undo brought back would stand at the end.
fn in_order(mut list: Vec<Value>) -> Vec<Value> {
    let key = |e: &Value| {
        let broadcast = matches!(e["kind"].as_str(), Some("channel" | "station"));
        let at = text(&e["location"]);
        let number = if broadcast { at.split('-').map(|p| p.parse::<f64>().unwrap_or(f64::MAX)).collect::<Vec<_>>() } else { Vec::new() };
        (number, text(&e["name"]).to_lowercase(), at)
    };
    list.sort_by(|a, b| key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal));
    list
}

/// The device and the kinds it keeps, or a plain reason why it keeps none.
fn device_of(items: &Items, id: i64) -> AreaResult<(String, &'static [&'static str])> {
    let node = items.by_id(id).ok_or_else(|| AreaError::not_found(format!("There is no device {id} in this project.")))?;
    let kinds = kinds_of(node.driver_file.as_deref().and_then(classify).map(|c| c.0));
    if kinds.is_empty() {
        return Err(AreaError::bad_request(format!(
            "\"{}\" keeps no media list. Channels and stations belong to a cable box, satellite receiver or tuner, albums and movies to a storage device or disc changer.",
            node.name
        )));
    }
    Ok((node.name.clone(), kinds))
}

async fn list(ctx: &Ctx, device: i64, k: &Kind) -> AreaResult<Vec<Value>> {
    let r = ctx.call("GetMediaByDevice", &[Param::number("iddevice", device), Param::string("type", k.wire)]).await?;
    Ok(entries(k, &r.root))
}

async fn one(ctx: &Ctx, id: i64, k: &Kind) -> AreaResult<Option<Value>> {
    let r = ctx.call("GetMediaInfo", &[Param::number("idmedia", id), Param::string("type", k.wire)]).await?;
    let got = r.root.iter(k.root).next().and_then(|e| entry(k, e));
    Ok(got)
}

async fn all(ctx: &Ctx, device: i64, kinds: &[&str]) -> AreaResult<Vec<Value>> {
    let mut out = Vec::new();
    for key in kinds {
        out.extend(list(ctx, device, kind(key)?).await?);
    }
    Ok(out)
}

/// Op `media_list`: everything a device keeps.
pub async fn media_list(ctx: &Ctx, device: i64) -> AreaResult {
    let items = ctx.items().await?;
    let (name, kinds) = device_of(&items, device)?;
    let entries = in_order(all(ctx, device, kinds).await?);
    let about: Vec<Value> = kinds
        .iter()
        .filter_map(|key| KINDS.iter().find(|k| k.key == *key))
        .map(|k| json!({ "key": k.key, "label": k.label, "place": k.place, "fields": k.fields.iter().map(|f| f.0).collect::<Vec<_>>() }))
        .collect();
    Ok(json!({ "device": device, "name": name, "kinds": about, "entries": entries }))
}

/// Op `media_counts`: how many entries every device keeps, by kind.
pub async fn media_counts(ctx: &Ctx) -> AreaResult {
    let items = ctx.items_named().await?;
    let mut out = serde_json::Map::new();
    for d in model::media_devices(&items) {
        let mut row = serde_json::Map::new();
        for key in kinds_of(d.driver_file.as_deref().and_then(classify).map(|c| c.0)) {
            row.insert((*key).into(), json!(list(ctx, d.id, kind(key)?).await?.len()));
        }
        if !row.is_empty() {
            out.insert(d.id.to_string(), Value::Object(row));
        }
    }
    Ok(json!({ "devices": out }))
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Composer's rule, and the controller's: a name with its place can be there only once.
fn twin<'a>(have: &'a [Value], name: &str, location: &str, but: Option<i64>) -> Option<&'a Value> {
    have.iter().find(|e| e["id"].as_i64() != but && same(e["name"].as_str().unwrap_or(""), name) && same(e["location"].as_str().unwrap_or(""), location))
}

fn taken(device: &str, k: &Kind, name: &str, location: &str, there: &Value) -> AreaError {
    let as_a = there["kind"].as_str().filter(|o| *o != k.key).map(|o| format!(", as a {o}")).unwrap_or_default();
    AreaError::conflict(format!("\"{device}\" already has \"{name}\" at {} {location}{as_a}. A name with its {} can be there only once.", k.place, k.place))
}

/// The entry that is meant: by its number, or by the name and place it had (`was`, or the fields of the entry itself).
fn find<'a>(have: &'a [Value], which: &Value, device: &str, k: &Kind) -> AreaResult<&'a Value> {
    if let Some(id) = which["id"].as_i64() {
        return have.iter().find(|e| e["id"].as_i64() == Some(id)).ok_or_else(|| AreaError::not_found(format!("\"{device}\" has no {} {id}. Read the list again.", k.key)));
    }
    let was = if which["was"].is_object() { &which["was"] } else { which };
    if text(&was["name"]).is_empty() {
        return Err(AreaError::bad_request("Say which entry: id, or was with its name and location."));
    }
    let (name, location) = (text(&was["name"]), text(&was["location"]));
    twin(have, &name, &location, None).ok_or_else(|| AreaError::not_found(format!("\"{device}\" has no {} \"{name}\" at {} {location}.", k.key, k.place)))
}

/// The kinds that share one list in the controller: a station cannot have the name and place of a channel.
fn beside(k: &Kind) -> &'static [&'static str] {
    match k.key {
        "channel" | "station" => &["channel", "station"],
        "album" => &["album"],
        _ => &["movie"],
    }
}

/// What was read back differs from what was sent, in these fields.
fn differs(k: &Kind, sent: &Value, got: &Value) -> Vec<&'static str> {
    k.fields.iter().filter(|(ours, _)| sent.get(*ours).is_some_and(|v| !v.is_null() && text(v) != text(&got[*ours]))).map(|f| f.0).collect()
}

/// Op `media_add`.
pub async fn media_add(ctx: &Ctx, args: &Args) -> AreaResult {
    let device = args.i64("device")?;
    let k = kind(args.str("kind")?)?;
    let items = ctx.items().await?;
    let (device_name, kinds) = device_of(&items, device)?;
    if !kinds.contains(&k.key) {
        return Err(AreaError::bad_request(format!("\"{device_name}\" keeps no {}s.", k.key)));
    }
    let name = text(&args.raw()["name"]);
    let location = text(&args.raw()["location"]);
    if name.is_empty() {
        return Err(AreaError::bad_request("Give it a name."));
    }
    if location.is_empty() && k.needs_place {
        return Err(AreaError::bad_request(format!("Give its {}.", k.place)));
    }
    let pictured = picture(args.raw())?;
    let have = all(ctx, device, beside(k)).await?;
    if let Some(t) = twin(&have, &name, &location, None) {
        return Err(taken(&device_name, k, &name, &location, t));
    }
    let info = info_xml(k, args.raw());
    let r = ctx
        .call("AddMediaInfo", &[Param::number("iddevice", device), Param::string("type", k.wire), Param::string("location", location.as_str()), Param::string("info", info)])
        .await?;
    let id = r.root.text.trim().parse::<i64>().unwrap_or(0);
    if id <= 0 {
        return Err(AreaError::not_confirmed(format!("The controller did not take \"{name}\". It gave no number for it.")));
    }
    let got = one(ctx, id, k).await?.ok_or_else(|| AreaError::not_confirmed(format!("The controller took \"{name}\", but does not have it when asked.")))?;
    let wrong = differs(k, args.raw(), &got);
    if !wrong.is_empty() || !same(got["location"].as_str().unwrap_or(""), &location) {
        return Err(AreaError::not_confirmed(format!("\"{name}\" was added, but the controller has other values for: {}.", if wrong.is_empty() { k.place.to_string() } else { wrong.join(", ") }))
            .with_detail(json!({ "entry": got })));
    }
    let undo = json!([{ "op": "media_remove", "args": { "device": device, "kind": k.key, "was": { "name": name, "location": location } } }]);
    let bare = pictured && !got["art"].is_string();
    Ok(json!({ "device": device, "id": id, "confirmed": !bare, "entry": got, "no_picture": bare, "undo": undo }))
}

/// Op `media_edit`: change the fields that are named, leave the rest.
pub async fn media_edit(ctx: &Ctx, args: &Args) -> AreaResult {
    let device = args.i64("device")?;
    let k = kind(args.str("kind")?)?;
    let items = ctx.items().await?;
    let (device_name, _) = device_of(&items, device)?;
    let raw = args.raw();
    if raw["id"].is_null() && !raw["was"].is_object() {
        return Err(AreaError::bad_request("Say which entry: id, or was with its name and location."));
    }
    if let Some(to) = args.opt_str("to_kind")? {
        if to != k.key {
            return other_kind(ctx, args, device, &device_name, k, kind(to)?).await;
        }
    }
    let have = all(ctx, device, beside(k)).await?;
    let mine: Vec<Value> = have.iter().filter(|e| e["kind"] == k.key).cloned().collect();
    let now = find(&mine, raw, &device_name, k)?;
    let id = now["id"].as_i64().unwrap_or(0);
    let name = if raw["name"].is_null() { text(&now["name"]) } else { text(&raw["name"]) };
    let location = if raw["location"].is_null() { text(&now["location"]) } else { text(&raw["location"]) };
    if name.is_empty() {
        return Err(AreaError::bad_request("Give it a name."));
    }
    if location.is_empty() && k.needs_place {
        return Err(AreaError::bad_request(format!("Give its {}.", k.place)));
    }
    if let Some(t) = twin(&have, &name, &location, Some(id)) {
        return Err(taken(&device_name, k, &name, &location, t));
    }
    // The controller takes the tracks of an album only as a whole and gives every one a new number, and a playlist
    // holds numbers: so the whole list is sent, and the playlists get the new numbers in the old places.
    let mut sent = raw.clone();
    let retrack = if k.key == "album" && args.has("tracks") {
        let r = retrack(&now["tracks"], &args.parse_key::<Vec<Value>>("tracks")?)?;
        sent["tracks"] = json!(r.tracks);
        Some(r)
    } else {
        None
    };
    let lists = match &retrack {
        Some(_) => holding(&playlist_list(ctx).await?, &tracks_of([now])),
        None => Vec::new(),
    };
    let had = text(&now["art"]);
    let pictured = picture(raw)?;
    if pictured && !had.is_empty() {
        // Undo needs the old one, and a picture that is replaced is deleted.
        keep_art(ctx, device, &[(k, now.clone())]).await?;
    }
    let change = |info: String| {
        let params = [Param::number("iddevice", device), Param::number("idmedia", id), Param::string("type", k.wire), Param::string("location", location.as_str()), Param::string("info", info)];
        async move { ctx.call("ModifyMediaInfo", &params).await }
    };
    let old_art = format!("<{0}><img>{1}</img></{0}>", k.root, xml_escape(&had));
    if let Err(e) = change(info_xml(k, &sent)).await {
        if pictured && !had.is_empty() {
            let _ = change(old_art).await;
        }
        return Err(e);
    }
    let got = one(ctx, id, k).await?.ok_or_else(|| AreaError::not_confirmed(format!("\"{name}\" is gone from the controller after the change.")))?;
    let wrong = differs(k, raw, &got);
    if !wrong.is_empty() || !same(got["location"].as_str().unwrap_or(""), &location) {
        return Err(AreaError::not_confirmed(format!("The controller still has its old value for: {}.", if wrong.is_empty() { k.place.to_string() } else { wrong.join(", ") })).with_detail(json!({ "entry": got })));
    }
    let has_art = text(&got["art"]);
    if pictured && (has_art.is_empty() || has_art == had) {
        // The entry gets back the picture it had.
        change(old_art).await?;
        return Err(AreaError::not_confirmed(format!("The controller did not take the picture. \"{name}\" keeps the one it had. Try another picture.")));
    }
    if !pictured && raw["art"].as_str().is_some_and(|a| a != has_art) {
        return Err(AreaError::not_confirmed("The controller still has the old picture.").with_detail(json!({ "entry": got })));
    }
    let mut back = json!({ "device": device, "kind": k.key, "was": { "name": name, "location": location } });
    if pictured || raw["art"].is_string() {
        back["art"] = json!(had);
    }
    for key in k.fields.iter().map(|f| f.0).chain(["location"]).filter(|f| !raw[*f].is_null()) {
        back[key] = now[key].clone();
    }
    let mut lost = Vec::new();
    if let Some(r) = &retrack {
        let has = got["tracks"].as_array().cloned().unwrap_or_default();
        if has.len() != r.tracks.len() || has.iter().zip(&r.tracks).any(|(a, b)| text(&a["name"]) != text(&b["name"])) {
            return Err(AreaError::not_confirmed("The controller took the change, but its tracks are not the ones that were sent.").with_detail(json!({ "entry": got })));
        }
        let new: Vec<Option<i64>> = has.iter().map(|t| t["id"].as_i64()).collect();
        let numbers = |of: &[Option<i64>]| of.iter().zip(&new).filter_map(|(a, b)| Some(((*a)?, (*b)?))).collect::<HashMap<i64, i64>>();
        // The way back says which playlists it had to bring back; every other one keeps what it holds now.
        let given: Vec<Value> = if args.has("playlists") { args.parse_key("playlists")? } else { Vec::new() };
        let others: Vec<Value> = lists.iter().filter(|l| !given.iter().any(|g| same(&text(&g["name"]), &text(&l["name"])))).cloned().collect();
        lost.extend(put_back(ctx, &items, &others, &numbers(&r.were), &tracks_of([now])).await?);
        lost.extend(put_back(ctx, &items, &given, &numbers(&r.named), &[]).await?);
        back["tracks"] = now["tracks"].clone();
        back["playlists"] = json!(lists);
    }
    Ok(json!({
        "device": device, "id": id, "confirmed": lost.is_empty(), "changed": got != *now, "before": now, "entry": got, "from_playlists": names(&lists), "playlists_not_whole": lost,
        "undo": [{ "op": "media_edit", "args": back }],
    }))
}

/// An entry as another kind: what it was, with what the call names, and its picture.
fn turned(now: &Value, raw: &Value, to: &Kind) -> Value {
    let mut e = now.clone();
    for f in to.fields.iter().map(|f| f.0).chain(["location"]).filter(|f| !raw[*f].is_null()) {
        e[f] = raw[f].clone();
    }
    for f in ["art", "picture"].iter().filter(|f| raw[**f].is_string()) {
        e[*f] = raw[*f].clone();
    }
    e["kind"] = json!(to.key);
    if let Some(o) = e.as_object_mut() {
        o.remove("id");
    }
    e
}

/// Composer's "Audio Only" on an entry that is there: a channel becomes a station, or a station a channel. The
/// controller keeps the kind of an entry for good, so the entry goes and comes back with everything it had. It gets a
/// new number, which the answer says (`new_number`). The programming lines that play it get that number and its new kind
/// (`script_lines` counts them); `scripts_left` says in words when a script could not be changed.
async fn other_kind(ctx: &Ctx, args: &Args, device: i64, device_name: &str, k: &'static Kind, to: &'static Kind) -> AreaResult {
    if !beside(k).contains(&to.key) {
        return Err(AreaError::bad_request(format!("A {} cannot become a {}.", k.key, to.key)));
    }
    let raw = args.raw();
    let have = all(ctx, device, beside(k)).await?;
    let mine: Vec<Value> = have.iter().filter(|e| e["kind"] == k.key).cloned().collect();
    let now = find(&mine, raw, device_name, k)?.clone();
    let e = turned(&now, raw, to);
    let (name, location) = (text(&e["name"]), text(&e["location"]));
    if name.is_empty() || location.is_empty() {
        return Err(AreaError::bad_request(format!("Give it a name and its {}.", k.place)));
    }
    if let Some(t) = twin(&have, &name, &location, now["id"].as_i64()) {
        return Err(taken(device_name, to, &name, &location, t));
    }
    let pictured = picture(&e)?;
    let place = |v: &Value| json!({ "name": v["name"], "location": v["location"] });
    media_remove(ctx, &Args::new(json!({ "device": device, "kind": k.key, "was": place(&now) }))).await?;
    let put = |e: Value| async move { media_import(ctx, &Args::new(json!({ "device": device, "entries": [e] }))).await };
    let made = put(e.clone()).await;
    let got = match &made {
        Ok(_) => {
            let after = all(ctx, device, beside(k)).await?;
            twin(&after, &name, &location, None).filter(|g| g["kind"] == to.key).cloned()
        }
        Err(_) => None,
    };
    let Some(got) = got else {
        let back = put(now.clone()).await.is_ok_and(|r| r["confirmed"] == true);
        return Err(AreaError::not_confirmed(format!("The controller did not take \"{name}\" as a {}. {}", to.key, if back { "It is as it was." } else { "It is out of the list now: add it again." })));
    };
    let bare = pictured && !got["art"].is_string();
    // The scripts that played it play it as what it is now. Undone, also the lines that stayed behind the first time.
    let (mut followed, mut left) = (0, Value::Null);
    if let Some(new) = got["id"].as_i64() {
        let here = (to.wire.to_string(), new);
        let mut lines = HashMap::new();
        lines.extend(now["id"].as_i64().map(|old| ((k.wire.to_string(), old), here.clone())));
        lines.extend(args.opt_i64("instead_of")?.map(|old| ((to.wire.to_string(), old), here)));
        match played::follow_as(ctx, &lines).await {
            Ok(n) => followed = n,
            Err(e) => left = json!(e.message),
        }
    }
    let mut undo = json!({ "device": device, "kind": to.key, "to_kind": k.key, "was": place(&got), "art": text(&now["art"]), "instead_of": now["id"] });
    for f in k.fields.iter().map(|f| f.0).chain(["location"]) {
        undo[f] = json!(text(&now[f]));
    }
    Ok(json!({ "device": device, "id": got["id"], "confirmed": !bare, "changed": true, "new_number": true, "no_picture": bare, "script_lines": followed, "scripts_left": left, "before": now, "entry": got, "undo": [{ "op": "media_edit", "args": undo }] }))
}

/// The tracks of an album as they are sent, and which number each of them had: in the album (`were`), and in the call (`named`).
#[derive(Debug, PartialEq)]
struct Retrack {
    tracks: Vec<Value>,
    were: Vec<Option<i64>>,
    named: Vec<Option<i64>>,
}

/// The new track list. A track that is there already is known by its number and name, by its name, or by its number (then it
/// gets another name), and keeps what the call does not say. The order of the list is the order of the album.
fn retrack(now: &Value, wanted: &[Value]) -> AreaResult<Retrack> {
    let have = now.as_array().cloned().unwrap_or_default();
    let mut free: Vec<bool> = vec![true; have.len()];
    let mut from: Vec<Option<usize>> = vec![None; wanted.len()];
    let id = |a: &Value, b: &Value| a["id"].as_i64().is_some() && a["id"].as_i64() == b["id"].as_i64();
    let name = |a: &Value, b: &Value| text(&a["name"]) == text(&b["name"]);
    let ways: [&dyn Fn(&Value, &Value) -> bool; 3] = [&|a, b| id(a, b) && name(a, b), &name, &id];
    for way in ways {
        for (i, w) in wanted.iter().enumerate().filter(|(_, w)| !w["name"].is_null()) {
            if from[i].is_none() {
                if let Some(at) = (0..have.len()).find(|&h| free[h] && way(&have[h], w)) {
                    free[at] = false;
                    from[i] = Some(at);
                }
            }
        }
    }
    let mut tracks = Vec::new();
    for (i, w) in wanted.iter().enumerate() {
        if text(&w["name"]).is_empty() {
            return Err(AreaError::bad_request("A track has no name. Nothing was changed."));
        }
        let old = from[i].map(|h| &have[h]);
        let keep = |key: &str| if w[key].is_null() { old.map(|o| o[key].clone()).unwrap_or(json!("")) } else { w[key].clone() };
        tracks.push(json!({ "name": w["name"], "artist": keep("artist"), "location": keep("location"), "track": i + 1 }));
    }
    Ok(Retrack { tracks, were: from.iter().map(|f| f.and_then(|h| have[h]["id"].as_i64())).collect(), named: wanted.iter().map(|w| w["id"].as_i64()).collect() })
}

/// Give playlists their songs back in order. `now`: the number a song has now, by the one it had. `mine`: songs that are gone
/// when they have no new number. Answers the playlists that did not get every song.
async fn put_back(ctx: &Ctx, items: &Items, wanted: &[Value], now: &HashMap<i64, i64>, mine: &[i64]) -> AreaResult<Vec<Value>> {
    let mut lost = Vec::new();
    if wanted.is_empty() {
        return Ok(lost);
    }
    let lists = playlist_list(ctx).await?;
    let known = known_songs(ctx, items, &lists).await?;
    for p in wanted {
        let Some(list) = lists.iter().find(|l| same(&text(&l["name"]), &text(&p["name"]))) else {
            lost.push(p["name"].clone());
            continue;
        };
        let songs: Vec<Value> = p["songs"].as_array().cloned().unwrap_or_default().into_iter().filter(|s| s["id"].as_i64().is_none_or(|i| now.contains_key(&i) || !mine.contains(&i))).collect();
        let want: Vec<i64> = songs.iter().filter_map(|s| s["id"].as_i64().and_then(|i| now.get(&i).copied()).or_else(|| resolve(&known, s))).collect();
        if want.len() < songs.len() {
            lost.push(p["name"].clone());
        }
        set_songs(ctx, list["id"].as_i64().unwrap_or(0), &ids(list), &want).await?;
    }
    Ok(lost)
}

/// The numbers of the songs in these albums.
fn tracks_of<'a>(entries: impl IntoIterator<Item = &'a Value>) -> Vec<i64> {
    entries.into_iter().filter_map(|e| e["tracks"].as_array()).flatten().filter_map(|t| t["id"].as_i64()).collect()
}

/// The playlists that hold one of these songs, with all their songs in order: a song that goes from its
/// device goes from its playlists too, and only this brings it back there.
fn holding(lists: &[Value], songs: &[i64]) -> Vec<Value> {
    lists
        .iter()
        .filter(|l| l["songs"].as_array().is_some_and(|s| s.iter().any(|x| x["id"].as_i64().is_some_and(|i| songs.contains(&i)))))
        .map(|l| json!({ "name": l["name"], "songs": refs(l) }))
        .collect()
}

/// The songs of a playlist as a later call can name them: by number, and by name, for when the number is another one.
fn refs(list: &Value) -> Vec<Value> {
    list["songs"].as_array().into_iter().flatten().map(|s| json!({ "id": s["id"], "name": s["name"], "album": s["album"], "artist": s["artist"] })).collect()
}

fn names(lists: &[Value]) -> Vec<Value> {
    lists.iter().map(|l| l["name"].clone()).collect()
}

/// Op `media_remove`: one entry, or several (`entries`). The answer says how it is taken back, the
/// places of the songs in the playlists included.
pub async fn media_remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let device = args.i64("device")?;
    let many = args.has("entries");
    let wanted: Vec<Value> = if many { args.parse_key("entries")? } else { vec![args.raw().clone()] };
    if wanted.is_empty() {
        return Err(AreaError::bad_request("Name at least one entry."));
    }
    let items = ctx.items().await?;
    let (device_name, kinds) = device_of(&items, device)?;
    let have = all(ctx, device, kinds).await?;
    // Every one is found before the first one goes.
    let mut gone: Vec<(&'static Kind, Value)> = Vec::new();
    for w in &wanted {
        let k = kind(w["kind"].as_str().unwrap_or(""))?;
        let mine: Vec<Value> = have.iter().filter(|e| e["kind"] == k.key).cloned().collect();
        let e = find(&mine, w, &device_name, k)?.clone();
        if !gone.iter().any(|g| g.1["id"] == e["id"] && g.0.key == k.key) {
            gone.push((k, e));
        }
    }
    let songs = tracks_of(gone.iter().map(|g| &g.1));
    let lists = if songs.is_empty() { Vec::new() } else { holding(&playlist_list(ctx).await?, &songs) };
    keep_art(ctx, device, &gone).await?;
    for (k, e) in &gone {
        ctx.call("RemoveMediaData", &[Param::number("iddevice", device), Param::number("idmedia", e["id"].as_i64().unwrap_or(0)), Param::string("type", k.wire)]).await?;
    }
    let after = all(ctx, device, kinds).await?;
    let still: Vec<String> = gone.iter().filter(|(_, e)| after.iter().any(|a| a["id"] == e["id"] && a["kind"] == e["kind"])).map(|(_, e)| text(&e["name"])).collect();
    if !still.is_empty() {
        return Err(AreaError::not_confirmed(format!("The controller took the command, but still in the list: {}.", still.join(", "))));
    }
    let entries: Vec<Value> = gone.into_iter().map(|g| g.1).collect();
    let undo = json!([{ "op": "media_import", "args": { "device": device, "entries": entries, "playlists": lists, "programming": true } }]);
    Ok(json!({ "device": device, "removed": if many { json!(entries) } else { entries[0].clone() }, "count": entries.len(), "from_playlists": names(&lists), "confirmed": true, "undo": undo }))
}

/// Op `media_clear`: Composer's "Clear Media List". Answers what was there and how it is put back.
pub async fn media_clear(ctx: &Ctx, device: i64) -> AreaResult {
    let items = ctx.items().await?;
    let (name, kinds) = device_of(&items, device)?;
    let before = all(ctx, device, kinds).await?;
    let songs = tracks_of(&before);
    let lists = if songs.is_empty() { Vec::new() } else { holding(&playlist_list(ctx).await?, &songs) };
    let pictured: Vec<(&'static Kind, Value)> = before.iter().filter_map(|e| Some((kind(e["kind"].as_str()?).ok()?, e.clone()))).collect();
    keep_art(ctx, device, &pictured).await?;
    for key in kinds {
        ctx.call("RemoveMediaByDevice", &[Param::number("iddevice", device), Param::string("type", kind(key)?.wire)]).await?;
    }
    let left = all(ctx, device, kinds).await?;
    if !left.is_empty() {
        return Err(AreaError::not_confirmed(format!("The controller took the command, but \"{name}\" still has {} of {} entries.", left.len(), before.len())));
    }
    let undo = json!([{ "op": "media_import", "args": { "device": device, "entries": before, "playlists": lists, "programming": true } }]);
    Ok(json!({ "device": device, "name": name, "removed": before.len(), "entries": before, "from_playlists": names(&lists), "confirmed": true, "undo": undo }))
}

/// Which number each song has now: the numbers in the list that was put back, and the ones the controller gave.
fn renumber(was: &Value, got: &Value, map: &mut HashMap<i64, i64>) {
    let list = |v: &Value| v["tracks"].as_array().cloned().unwrap_or_default();
    let mut free = list(got);
    for old in list(was) {
        let Some(id) = old["id"].as_i64() else { continue };
        let fits = |t: &Value, all: bool| t["name"] == old["name"] && (!all || (t["track"] == old["track"] && t["location"] == old["location"]));
        let Some(at) = free.iter().position(|t| fits(t, true)).or_else(|| free.iter().position(|t| fits(t, false))) else { continue };
        if let Some(new) = free.remove(at)["id"].as_i64() {
            map.insert(id, new);
        }
    }
}

/// An entry came back: the number it has now, by the one it had.
fn moved(k: &Kind, was: &Value, got: &Value, map: &mut HashMap<played::Number, i64>) {
    if let (Some(old), Some(new)) = (was["id"].as_i64(), got["id"].as_i64()) {
        if old != new {
            map.insert((k.wire.to_string(), old), new);
        }
    }
}

/// Op `media_import`: put a list of entries on a device (from `media_list` of this or another
/// job). What is there already, by kind, name and place, is left alone. `playlists` (from the way back of
/// media_remove and media_clear) puts the songs of these albums back into their places in the playlists, and
/// `programming` lets the script lines that played these entries play them again: see [`played`].
pub async fn media_import(ctx: &Ctx, args: &Args) -> AreaResult {
    let device = args.i64("device")?;
    let replace = args.bool_or("replace", false)?;
    let wanted: Vec<Value> = args.parse_key("entries")?;
    let into: Vec<Value> = if args.has("playlists") { args.parse_key("playlists")? } else { Vec::new() };
    let items = ctx.items().await?;
    let (name, kinds) = device_of(&items, device)?;
    // Everything is looked at before anything is sent: a list for another kind of device changes nothing.
    for e in &wanted {
        let k = kind(e["kind"].as_str().unwrap_or(""))?;
        if !kinds.contains(&k.key) {
            return Err(AreaError::bad_request(format!("This list has a {}, and \"{name}\" keeps no {}s. Nothing was changed.", k.key, k.key)));
        }
        if text(&e["name"]).is_empty() {
            return Err(AreaError::bad_request("An entry of this list has no name. Nothing was changed."));
        }
        picture(e)?;
    }
    let cleared = if replace { Some(media_clear(ctx, device).await?) } else { None };
    let mut have = all(ctx, device, kinds).await?;
    let (mut added, mut there, mut failed) = (Vec::new(), 0, Vec::new());
    let mut now = HashMap::new();
    let mut lines = HashMap::new();
    for e in &wanted {
        let k = kind(e["kind"].as_str().unwrap_or(""))?;
        let (title, location) = (text(&e["name"]), text(&e["location"]));
        let same_list: Vec<Value> = have.iter().filter(|h| h["kind"].as_str().is_some_and(|o| beside(k).contains(&o))).cloned().collect();
        if let Some(t) = twin(&same_list, &title, &location, None) {
            renumber(e, t, &mut now);
            if t["kind"] == k.key {
                moved(k, e, t, &mut lines);
            }
            there += 1;
            continue;
        }
        let r = ctx
            .call("AddMediaInfo", &[Param::number("iddevice", device), Param::string("type", k.wire), Param::string("location", location.as_str()), Param::string("info", info_xml(k, e))])
            .await?;
        let id = r.root.text.trim().parse::<i64>().unwrap_or(0);
        match if id > 0 { one(ctx, id, k).await? } else { None } {
            Some(got) => {
                renumber(e, &got, &mut now);
                moved(k, e, &got, &mut lines);
                have.push(got);
                added.push(json!({ "kind": k.key, "name": title, "location": location }));
            }
            None => failed.push(title),
        }
    }
    let mut lost = Vec::new();
    if !into.is_empty() {
        let lists = playlist_list(ctx).await?;
        let known = known_songs(ctx, &items, &lists).await?;
        for p in &into {
            let Some(list) = lists.iter().find(|l| same(&text(&l["name"]), &text(&p["name"]))) else {
                lost.push(p["name"].clone());
                continue;
            };
            let songs = p["songs"].as_array().cloned().unwrap_or_default();
            let mut want: Vec<i64> = songs.iter().filter_map(|s| s["id"].as_i64().and_then(|i| now.get(&i).copied()).or_else(|| resolve(&known, s))).collect();
            if want.len() < songs.len() {
                lost.push(p["name"].clone());
            }
            // What was put into it since stays, at the end.
            want.extend(ids(list).into_iter().filter(|i| !want.contains(i)).collect::<Vec<_>>());
            set_songs(ctx, list["id"].as_i64().unwrap_or(0), &ids(list), &want).await?;
        }
    }
    let followed = if args.bool_or("programming", false)? {
        lines.extend(now.iter().filter(|(old, new)| old != new).map(|(old, new)| (("SONG".to_string(), *old), *new)));
        played::follow(ctx, &lines).await?
    } else {
        0
    };
    let left = all(ctx, device, kinds).await?;
    let undo = match &cleared {
        Some(c) => json!([{ "op": "media_import", "args": { "device": device, "replace": true, "entries": c["entries"], "playlists": c["undo"][0]["args"]["playlists"], "programming": true } }]),
        None if added.is_empty() => Value::Null,
        None => json!([{ "op": "media_remove", "args": { "device": device, "entries": added } }]),
    };
    Ok(json!({
        "device": device, "name": name, "added": added.len(), "already_there": there, "removed_first": cleared.map_or(json!(0), |c| c["removed"].clone()), "failed": failed,
        "playlists_not_whole": lost, "confirmed": failed.is_empty() && lost.is_empty(), "entries": left.len(), "script_lines": followed, "undo": undo,
    }))
}

// ------------------------------------------------------------------ playlists

/// The driver real Composer needs in the project before it offers playlists.
const PLAYLIST_DRIVER: &str = "MyMusic.c4z";

fn playlist_device(items: &Items) -> AreaResult<i64> {
    items
        .all()
        .into_iter()
        .find(|n| n.driver_file.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(PLAYLIST_DRIVER)))
        .map(|n| n.id)
        .ok_or_else(|| AreaError::conflict("Playlists need the My Music driver in the project."))
}

fn playlist(e: &Element) -> Option<Value> {
    let id = e.child_text("id")?.trim().parse::<i64>().ok()?;
    let songs: Vec<Value> = e.child("songs").map(|s| s.children_named("song").map(song).collect()).unwrap_or_default();
    Some(json!({ "id": id, "name": e.child_text("title").unwrap_or("").trim(), "songs": songs }))
}

async fn playlist_list(ctx: &Ctx) -> AreaResult<Vec<Value>> {
    let r = ctx.call("GetMediaByType", &[Param::string("type", PLAYLIST)]).await?;
    let mut out = Vec::new();
    for id in r.root.iter("playlist").filter_map(|p| p.child_text("id")?.trim().parse::<i64>().ok()) {
        // The list has the names only; one playlist comes with its songs.
        let one = ctx.call("GetMediaInfo", &[Param::number("idmedia", id), Param::string("type", PLAYLIST)]).await?;
        out.extend(one.root.iter("playlist").next().and_then(playlist));
    }
    out.sort_by_key(|p| p["name"].as_str().unwrap_or("").to_lowercase());
    Ok(out)
}

/// Every song of the albums on the storage devices and changers, with its album.
async fn album_songs(ctx: &Ctx, items: &Items) -> AreaResult<Vec<Value>> {
    let album = &KINDS[2];
    let mut songs = Vec::new();
    for d in model::media_devices(items) {
        if !kinds_of(d.driver_file.as_deref().and_then(classify).map(|c| c.0)).contains(&"album") {
            continue;
        }
        for a in list(ctx, d.id, album).await? {
            for mut t in a["tracks"].as_array().cloned().unwrap_or_default() {
                t["album"] = a["name"].clone();
                t["genre"] = a["genre"].clone();
                t["device"] = json!(d.name);
                songs.push(t);
            }
        }
    }
    Ok(songs)
}

/// The songs a playlist can take, and the ones that are in one already.
async fn known_songs(ctx: &Ctx, items: &Items, lists: &[Value]) -> AreaResult<Vec<Value>> {
    let mut all = album_songs(ctx, items).await?;
    for s in lists.iter().filter_map(|l| l["songs"].as_array()).flatten() {
        if !all.iter().any(|x| x["id"] == s["id"]) {
            all.push(s.clone());
        }
    }
    Ok(all)
}

/// The number a song has now. It is named by its number, or by number, name, album and artist: the number counts only
/// while the name fits it, because a song that was taken off and put back has another one.
fn resolve(known: &[Value], song: &Value) -> Option<i64> {
    let id = song.as_i64().or_else(|| song["id"].as_i64());
    let name = text(&song["name"]);
    let is = |x: &Value, key: &str| song[key].is_null() || same(&text(&x[key]), &text(&song[key]));
    let fits = |x: &&Value| name.is_empty() || (is(x, "name") && is(x, "album") && is(x, "artist"));
    let by_id = known.iter().find(|x| id.is_some() && x["id"].as_i64() == id).filter(fits);
    by_id.or_else(|| if name.is_empty() { None } else { known.iter().find(fits) })?["id"].as_i64()
}

/// All of them, or the reason in words. Nothing was sent yet.
fn resolve_all(known: &[Value], songs: &[Value]) -> AreaResult<Vec<i64>> {
    songs
        .iter()
        .map(|s| {
            resolve(known, s).ok_or_else(|| {
                let which = if s["name"].is_string() { format!("The song \"{}\"", text(&s["name"])) } else { format!("Song {}", text(s)) };
                AreaError::not_found(format!("{which} is not on this controller. Nothing was changed."))
            })
        })
        .collect()
}

fn ids(list: &Value) -> Vec<i64> {
    list["songs"].as_array().into_iter().flatten().filter_map(|s| s["id"].as_i64()).collect()
}

/// What to take out and what to put at the end so that `now` becomes `want`. Taking a song out takes every copy of it.
fn steps(now: &[i64], want: &[i64]) -> (Vec<i64>, Vec<i64>) {
    let mut out: Vec<i64> = Vec::new();
    for s in now {
        if !want.contains(s) && !out.contains(s) {
            out.push(*s);
        }
    }
    let kept: Vec<i64> = now.iter().copied().filter(|s| !out.contains(s)).collect();
    if want.starts_with(&kept) {
        return (out, want[kept.len()..].to_vec());
    }
    // Another order: from the first place that differs on, everything goes out and comes back in order.
    let mut first = kept.iter().zip(want).take_while(|(a, b)| a == b).count();
    // A song that stands before that place too would lose its first copy.
    while let Some(at) = kept[..first].iter().position(|s| kept[first..].contains(s)) {
        first = at;
    }
    for s in &kept[first..] {
        if !out.contains(s) {
            out.push(*s);
        }
    }
    (out, want[first..].to_vec())
}

/// Make a playlist hold exactly these songs in this order, and read it back.
async fn set_songs(ctx: &Ctx, id: i64, now: &[i64], want: &[i64]) -> AreaResult<Value> {
    let (out, add) = steps(now, want);
    for s in &out {
        ctx.call("RemoveSongFromPlaylist", &[Param::number("idplaylist", id), Param::number("idsong", *s)]).await?;
    }
    for s in &add {
        ctx.call("AddSongToPlaylist", &[Param::number("idplaylist", id), Param::number("idsong", *s)]).await?;
    }
    let after = playlist_list(ctx).await?;
    let got = after.iter().find(|p| p["id"].as_i64() == Some(id)).ok_or_else(|| AreaError::not_confirmed("The playlist is gone from the controller."))?;
    if ids(got) != want {
        return Err(AreaError::not_confirmed("The controller took the change, but the playlist does not show all of it.").with_detail(json!({ "sent": want, "playlist": got })));
    }
    Ok(got.clone())
}

fn songs_arg(args: &Args, key: &str) -> AreaResult<Vec<Value>> {
    if args.has(key) { args.parse_key(key) } else { Ok(Vec::new()) }
}

/// Op `playlists`: the playlists with their songs, and every song a playlist can take.
pub async fn playlists(ctx: &Ctx) -> AreaResult {
    let items = ctx.items_named().await?;
    let driver = playlist_device(&items);
    let lists = playlist_list(ctx).await?;
    let songs = album_songs(ctx, &items).await?;
    Ok(json!({
        "supported": driver.is_ok(),
        "reason": driver.as_ref().err().map(|e| e.message.clone()),
        "playlists": lists,
        "songs": songs,
    }))
}

fn named<'a>(lists: &'a [Value], args: &Args) -> AreaResult<&'a Value> {
    if let Some(id) = args.opt_i64("id")? {
        return lists.iter().find(|p| p["id"].as_i64() == Some(id)).ok_or_else(|| AreaError::not_found(format!("There is no playlist {id}. Read the playlists again.")));
    }
    let was = args.str("was")?;
    lists.iter().find(|p| same(p["name"].as_str().unwrap_or(""), was)).ok_or_else(|| AreaError::not_found(format!("There is no playlist \"{was}\".")))
}

/// Op `playlist_add`. `songs`: song numbers to put into it at once (used to bring a deleted one back). `instead_of`: the
/// number it had before it was deleted, so that the script lines that played it play it again.
pub async fn playlist_add(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = args.str("name")?.trim().to_string();
    if name.is_empty() {
        return Err(AreaError::bad_request("Give the playlist a name."));
    }
    let wanted = songs_arg(args, "songs")?;
    let before = args.opt_i64("instead_of")?;
    let items = ctx.items().await?;
    let device = playlist_device(&items)?;
    let lists = playlist_list(ctx).await?;
    let songs = if wanted.is_empty() { Vec::new() } else { resolve_all(&known_songs(ctx, &items, &lists).await?, &wanted)? };
    if let Some(p) = lists.iter().find(|p| same(p["name"].as_str().unwrap_or(""), &name)) {
        // It came back the last time, and only its script lines were left.
        if let (Some(old), Some(id)) = (before, p["id"].as_i64()) {
            let followed = follow_list(ctx, Some(old), id).await?;
            return Ok(json!({ "id": id, "confirmed": true, "playlist": p, "script_lines": followed, "undo": [{ "op": "playlist_remove", "args": { "was": name } }] }));
        }
        return Err(AreaError::conflict(format!("There is a playlist \"{name}\" already.")));
    }
    let info = format!("<playlist><title>{}</title></playlist>", xml_escape(&name));
    let undo = json!([{ "op": "playlist_remove", "args": { "was": name } }]);
    let r = ctx.call("AddMediaInfo", &[Param::number("iddevice", device), Param::string("type", PLAYLIST), Param::string("location", ""), Param::string("info", info)]).await?;
    let id = r.root.text.trim().parse::<i64>().unwrap_or(0);
    let lists = playlist_list(ctx).await?;
    if id <= 0 || !lists.iter().any(|p| p["id"].as_i64() == Some(id) && same(p["name"].as_str().unwrap_or(""), &name)) {
        return Err(AreaError::not_confirmed(format!("The controller took \"{name}\", but does not list it.")));
    }
    let made = set_songs(ctx, id, &[], &songs).await?;
    let followed = follow_list(ctx, before, id).await?;
    Ok(json!({ "id": id, "confirmed": true, "playlist": made, "script_lines": followed, "undo": undo }))
}

async fn follow_list(ctx: &Ctx, old: Option<i64>, new: i64) -> AreaResult<usize> {
    match old.filter(|o| *o != new) {
        Some(o) => played::follow(ctx, &HashMap::from([((PLAYLIST.to_string(), o), new)])).await,
        None => Ok(0),
    }
}

/// Op `playlist_rename`.
pub async fn playlist_rename(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = args.str("name")?.trim().to_string();
    if name.is_empty() {
        return Err(AreaError::bad_request("Give the playlist a name."));
    }
    let items = ctx.items().await?;
    let device = playlist_device(&items)?;
    let lists = playlist_list(ctx).await?;
    let now = named(&lists, args)?;
    let id = now["id"].as_i64().unwrap_or(0);
    if lists.iter().any(|p| p["id"].as_i64() != Some(id) && same(p["name"].as_str().unwrap_or(""), &name)) {
        return Err(AreaError::conflict(format!("There is a playlist \"{name}\" already.")));
    }
    let info = format!("<playlist><title>{}</title></playlist>", xml_escape(&name));
    ctx.call("ModifyMediaInfo", &[Param::number("iddevice", device), Param::number("idmedia", id), Param::string("type", PLAYLIST), Param::string("location", ""), Param::string("info", info)])
        .await?;
    let after = playlist_list(ctx).await?;
    if !after.iter().any(|p| p["id"].as_i64() == Some(id) && p["name"].as_str() == Some(name.as_str())) {
        return Err(AreaError::not_confirmed("The controller took the new name, but the playlist still has the old one."));
    }
    Ok(json!({ "id": id, "before": now["name"], "name": name, "confirmed": true, "undo": [{ "op": "playlist_rename", "args": { "was": name, "name": now["name"] } }] }))
}

/// Op `playlist_remove`. Answers what it was, so it can be made again.
pub async fn playlist_remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let items = ctx.items().await?;
    let device = playlist_device(&items)?;
    let lists = playlist_list(ctx).await?;
    let now = named(&lists, args)?.clone();
    let id = now["id"].as_i64().unwrap_or(0);
    ctx.call("RemoveMediaData", &[Param::number("iddevice", device), Param::number("idmedia", id), Param::string("type", PLAYLIST)]).await?;
    if playlist_list(ctx).await?.iter().any(|p| p["id"].as_i64() == Some(id)) {
        return Err(AreaError::not_confirmed(format!("The controller took the command, but \"{}\" is still there.", text(&now["name"]))));
    }
    let undo = json!([{ "op": "playlist_add", "args": { "name": now["name"], "songs": refs(&now), "instead_of": id } }]);
    Ok(json!({ "removed": now, "confirmed": true, "undo": undo }))
}

/// Op `playlist_songs`: put songs at the end of a playlist, take songs out, or give it exactly these songs in this
/// order (`set`). A song that is in it already is not put in a second time.
pub async fn playlist_songs(ctx: &Ctx, args: &Args) -> AreaResult {
    let (add, remove, set) = (songs_arg(args, "add")?, songs_arg(args, "remove")?, songs_arg(args, "set")?);
    if add.is_empty() && remove.is_empty() && !args.has("set") {
        return Err(AreaError::bad_request("Name the songs to add or to remove."));
    }
    let items = ctx.items().await?;
    playlist_device(&items)?;
    let lists = playlist_list(ctx).await?;
    let list = named(&lists, args)?;
    let (id, now) = (list["id"].as_i64().unwrap_or(0), ids(list));
    let known = known_songs(ctx, &items, &lists).await?;
    let (add, remove, set) = (resolve_all(&known, &add)?, resolve_all(&known, &remove)?, resolve_all(&known, &set)?);
    if let Some(s) = remove.iter().find(|s| !now.contains(s)) {
        return Err(AreaError::not_found(format!("Song {s} is not in \"{}\". Nothing was changed.", text(&list["name"]))));
    }
    let mut want: Vec<i64> = if args.has("set") { set } else { now.iter().copied().filter(|s| !remove.contains(s)).collect() };
    let mut there = 0;
    for s in add {
        if want.contains(&s) { there += 1 } else { want.push(s) }
    }
    let got = set_songs(ctx, id, &now, &want).await?;
    let undo = if now == want { Value::Null } else { json!([{ "op": "playlist_songs", "args": { "was": list["name"], "set": refs(list) } }]) };
    Ok(json!({ "id": id, "confirmed": true, "playlist": got, "already_there": there, "undo": undo }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(x: &str) -> Element {
        Element::parse(&format!("<c4soap name=\"GetMediaByDevice\" result=\"1\">{x}</c4soap>")).unwrap()
    }

    #[test]
    fn channels_are_read_as_the_controller_answers_them() {
        // The answer of a sealed 4.3.0 to GetMediaByDevice, with made-up channels.
        let r = reply("<broadcasts><broadcast><id>1</id><device_id>223</device_id><name>News Six</name><location>6</location><audio_only>False</audio_only><genre>News</genre><description>d &amp; e</description><img/></broadcast><broadcast><id>3</id><device_id>223</device_id><name>Seven</name><location>7</location><audio_only>False</audio_only><genre/><description/><img/></broadcast></broadcasts>");
        let list = entries(&KINDS[0], &r);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0], json!({ "id": 1, "kind": "channel", "location": "6", "name": "News Six", "description": "d & e", "genre": "News" }));
        assert_eq!(list[1]["genre"], "");
        assert!(entries(&KINDS[0], &reply("<broadcasts/>")).is_empty());
    }

    #[test]
    fn an_album_comes_with_its_tracks_and_a_movie_with_its_own_words() {
        let r = reply("<albums><album><id>1</id><device_id>227</device_id><title>Blue Train</title><artist>The Example Band</artist><location>blue</location><description>Notes</description><genre>Jazz</genre><record_label>Example Records</record_label><release_date>1999</release_date><img/><songs><song><id>2</id><artist>The Example Band</artist><name>Second Song</name><location>blue/02.mp3</location><track_no>2</track_no></song></songs></album></albums>");
        let a = &entries(&KINDS[2], &r)[0];
        assert_eq!((a["name"].as_str(), a["year"].as_str(), a["label"].as_str(), a["notes"].as_str()), (Some("Blue Train"), Some("1999"), Some("Example Records"), Some("Notes")));
        assert_eq!(a["tracks"][0]["name"], "Second Song");
        assert_eq!(a["tracks"][0]["track"], 2);
        let r = reply("<movies><movie><id>2</id><device_id>226</device_id><title>Second Example</title><location>13</location><description>Synopsis text</description><genre>Drama</genre><rating>R</rating><release_company>Example Studio</release_company><release_date>2002</release_date><length>95</length><aspect_ratio>16:9</aspect_ratio><img/><directors>Ann Example</directors><cast>Cy Example</cast></movie></movies>");
        let m = &entries(&KINDS[3], &r)[0];
        assert_eq!((m["studio"].as_str(), m["run_time"].as_str(), m["director"].as_str(), m["synopsis"].as_str()), (Some("Example Studio"), Some("95"), Some("Ann Example"), Some("Synopsis text")));
    }

    #[test]
    fn only_named_fields_are_sent_and_text_is_escaped() {
        let k = &KINDS[0];
        assert_eq!(info_xml(k, &json!({ "name": "A & B <1>", "genre": "" })), "<broadcast><name>A &amp; B &lt;1&gt;</name><genre></genre></broadcast>", "an empty field empties it, a missing one is left alone");
        assert_eq!(info_xml(k, &json!({ "device": 5, "kind": "channel", "location": "5" })), "<broadcast></broadcast>");
        let album = info_xml(&KINDS[2], &json!({ "name": "Blue", "tracks": [{ "name": "One", "artist": "X", "location": "b/1.mp3" }] }));
        assert_eq!(album, "<album><title>Blue</title><songs><song><name>One</name><artist>X</artist><location>b/1.mp3</location><track_no>1</track_no></song></songs></album>");
    }

    #[test]
    fn a_media_list_survives_the_trip_through_xml() {
        // An album with its songs, and a movie, go out as the controller's own XML and come back the same.
        let album = json!({ "id": 1, "kind": "album", "name": "Blue Train", "artist": "The Example Band", "genre": "Jazz", "year": "1999", "label": "Example Records", "notes": "Notes",
            "location": "blue", "tracks": [{ "name": "First", "artist": "The Example Band", "location": "blue/01.mp3", "track": 1 }, { "name": "Second", "artist": "The Example Band", "location": "blue/02.mp3", "track": 2 }] });
        let movie = json!({ "id": 2, "kind": "movie", "name": "Second Example", "location": "13", "genre": "Drama", "rating": "R", "run_time": "95", "studio": "Example Studio", "director": "Ann Example", "cast": "Cy Example", "synopsis": "Synopsis text" });
        let xml = list_to_xml(&[album, movie]);
        assert!(xml.contains("<media><albums><album>") && xml.contains("<movies><movie>") && xml.contains("<title>Blue Train</title>") && xml.contains("<release_date>1999</release_date>"), "{xml}");
        let back = list_from_xml(&xml, "channel");
        assert_eq!(back.len(), 2);
        let a = back.iter().find(|e| e["kind"] == "album").unwrap();
        assert_eq!((a["name"].as_str(), a["year"].as_str(), a["label"].as_str(), a["location"].as_str()), (Some("Blue Train"), Some("1999"), Some("Example Records"), Some("blue")));
        assert_eq!((a["tracks"][1]["name"].as_str(), a["tracks"][1]["track"].as_i64(), a["tracks"][1]["location"].as_str()), (Some("Second"), Some(2), Some("blue/02.mp3")));
        assert!(a["id"].is_null(), "the entry number is left out for the next controller");
        let m = back.iter().find(|e| e["kind"] == "movie").unwrap();
        assert_eq!((m["studio"].as_str(), m["run_time"].as_str(), m["synopsis"].as_str()), (Some("Example Studio"), Some("95"), Some("Synopsis text")));
    }

    #[test]
    fn an_xml_media_list_loads_whatever_wraps_it_and_takes_the_device_kind() {
        // A <broadcast> says channel or station only by the device it goes to; the file's wrapper can be anything.
        let xml = "<?xml version=\"1.0\"?>\n<MediaExport><device><broadcasts><broadcast><name>Jazz FM</name><location>101.1</location><genre>Jazz</genre></broadcast></broadcasts></device></MediaExport>";
        assert_eq!(list_from_xml(xml, "station"), vec![json!({ "kind": "station", "name": "Jazz FM", "location": "101.1", "genre": "Jazz" })]);
        assert_eq!(list_from_xml(xml, "channel")[0]["kind"], "channel");
        assert!(list_from_xml("not xml", "channel").is_empty(), "a file that is not XML brings nothing in");
    }

    #[test]
    fn a_channel_becomes_a_station_with_everything_it_had() {
        let now = json!({ "id": 7, "kind": "channel", "name": "Seven", "location": "7", "description": "Local", "genre": "News", "art": "seven.jpg" });
        let to = turned(&now, &json!({ "to_kind": "station", "genre": "Talk" }), kind("station").unwrap());
        assert_eq!(to, json!({ "kind": "station", "name": "Seven", "location": "7", "description": "Local", "genre": "Talk", "art": "seven.jpg" }));
        assert!(!beside(kind("channel").unwrap()).contains(&"album"));
    }

    #[test]
    fn only_a_jpeg_goes_out_as_a_picture() {
        let k = &KINDS[2];
        assert_eq!(info_xml(k, &json!({ "picture": "/9j/4AAQ" })), "<album><cover_art>/9j/4AAQ</cover_art></album>");
        assert_eq!(info_xml(k, &json!({ "art": "d8/d826" })), "<album><img>d8/d826</img></album>", "one the controller has");
        assert_eq!(info_xml(k, &json!({ "art": "" })), "<album><img></img></album>", "none");
        assert!(picture(&json!({ "picture": "/9j/4AAQ" })).unwrap() && !picture(&json!({ "name": "x" })).unwrap());
        for bad in ["iVBORw0KGgoAAAAN", "R0lGODlhAQABAIAA", "/9j/4AA", "/9j/<x/>"] {
            assert!(picture(&json!({ "picture": bad })).is_err(), "{bad}");
        }
        let r = reply("<albums><album><id>1</id><title>A</title><img>d8/d826</img></album><album><id>2</id><title>B</title><img/></album></albums>");
        let e = entries(k, &r);
        assert_eq!((e[0]["art"].as_str(), e[1].get("art")), (Some("d8/d826"), None));
    }

    #[test]
    fn a_list_has_one_order_whatever_was_made_last() {
        let of = |kind: &str, l: &[(&str, &str)]| in_order(l.iter().map(|(at, n)| json!({ "kind": kind, "location": at, "name": n })).collect()).iter().map(|e| text(&e["name"])).collect::<Vec<_>>();
        assert_eq!(of("channel", &[("505", "News"), ("7", "Seven"), ("7-2", "Seven B"), ("", "None"), ("101.1", "Jazz")]), ["Seven", "Seven B", "Jazz", "News", "None"]);
        assert_eq!(of("album", &[("", "Night"), ("", "blue"), ("", "Dusk")]), ["blue", "Dusk", "Night"]);
    }

    #[test]
    fn only_a_controller_it_was_tried_on_is_asked() {
        assert_eq!(release("4.3.0.766019-res"), Some((4, 3)));
        assert_eq!(release("3.4.2.659884-res"), Some((3, 4)));
        assert!(release("3.3.2.1-res") < Some((3, 4)));
        assert_eq!(release(""), None, "a controller that does not say is not asked either");
        assert_eq!(OPS.len(), 14);
    }

    #[test]
    fn a_name_with_its_place_is_there_only_once() {
        let have = vec![json!({ "id": 1, "name": "News Six", "location": "6" })];
        assert!(twin(&have, "news six ", "6", None).is_some());
        assert!(twin(&have, "News Six", "7", None).is_none());
        assert!(twin(&have, "News Six", "6", Some(1)).is_none(), "an entry is not its own twin");
        assert_eq!(kinds_of(Some(Group::Broadcast)), ["channel", "station"]);
        assert_eq!(kinds_of(Some(Group::Stored)), ["album", "movie"]);
        assert!(kinds_of(Some(Group::Display)).is_empty());
        assert!(kind("song").unwrap_err().message.contains("channel, station, album and movie"));
    }

    #[test]
    fn a_playlist_is_read_with_its_songs() {
        let r = Element::parse("<c4soap name=\"GetMediaInfo\" result=\"1\"><playlist><id>1</id><title>Party</title><songs><song><id>2</id><sequence>1</sequence><name>Second Song</name><artist>The Example Band</artist><album_title>Blue Train</album_title><genre>Jazz</genre><type>SONG</type></song></songs></playlist></c4soap>").unwrap();
        let p = playlist(r.iter("playlist").next().unwrap()).unwrap();
        assert_eq!(p["name"], "Party");
        assert_eq!(p["songs"][0]["album"], "Blue Train");
        assert_eq!(p["songs"][0]["id"], 2);
    }

    #[test]
    fn a_playlist_gets_its_old_order_back_with_as_little_as_possible() {
        let run = |now: &[i64], want: &[i64]| {
            let (out, add) = steps(now, want);
            let mut v: Vec<i64> = now.iter().copied().filter(|s| !out.contains(s)).collect();
            v.extend(&add);
            assert_eq!(v, want, "from {now:?}");
            (out, add)
        };
        assert_eq!(run(&[1, 2], &[1, 2]), (vec![], vec![]));
        assert_eq!(run(&[1, 2], &[1, 2, 3]), (vec![], vec![3]));
        assert_eq!(run(&[1, 2, 3], &[1, 3]), (vec![2], vec![]));
        assert_eq!(run(&[1, 3], &[1, 2, 3]), (vec![3], vec![2, 3]), "the song in the middle comes back in the middle");
        run(&[], &[4, 4, 5]);
        run(&[4, 5, 4], &[4, 4, 5]);
        run(&[1, 2, 1, 3], &[1, 2, 3, 1]);
        run(&[3, 2, 1], &[]);
    }

    #[test]
    fn a_song_that_came_back_is_found_by_its_name() {
        let known = [json!({ "id": 7, "name": "Dusk", "album": "Evening", "artist": "" }), json!({ "id": 8, "name": "Dusk", "album": "Other", "artist": "" }), json!({ "id": 2, "name": "New", "album": "New", "artist": "X" })];
        assert_eq!(resolve(&known, &json!(8)), Some(8));
        assert_eq!(resolve(&known, &json!(99)), None);
        // Number 2 is another song now.
        assert_eq!(resolve(&known, &json!({ "id": 2, "name": "Dusk", "album": "Evening", "artist": "" })), Some(7));
        assert!(resolve_all(&known, &[json!(7), json!(99)]).unwrap_err().message.contains("Song 99 is not on this controller"));
        let lists = [json!({ "id": 1, "name": "Party", "songs": [{ "id": 7, "name": "Dusk", "album": "Evening", "artist": "", "track": 1 }, { "id": 2, "name": "New", "album": "New", "artist": "X" }] }), json!({ "id": 2, "name": "Empty", "songs": [] })];
        let held = holding(&lists, &[2]);
        assert_eq!(held, [json!({ "name": "Party", "songs": [{ "id": 7, "name": "Dusk", "album": "Evening", "artist": "" }, { "id": 2, "name": "New", "album": "New", "artist": "X" }] })], "whole, so the order is known");
        assert!(holding(&lists, &[5]).is_empty());
    }

    #[test]
    fn a_new_track_list_keeps_what_it_does_not_name() {
        let now = json!([{ "id": 3, "name": "One", "artist": "X", "location": "b/1.mp3", "track": 1 }, { "id": 4, "name": "Two", "artist": "Y", "location": "b/2.mp3", "track": 2 }]);
        // Another order, one with another name, one new.
        let r = retrack(&now, &[json!({ "id": 4, "name": "Two" }), json!({ "name": "New" }), json!({ "id": 3, "name": "One (live)" })]).unwrap();
        assert_eq!(r.were, [Some(4), None, Some(3)]);
        assert_eq!(r.tracks[0], json!({ "name": "Two", "artist": "Y", "location": "b/2.mp3", "track": 1 }));
        assert_eq!(r.tracks[1], json!({ "name": "New", "artist": "", "location": "", "track": 2 }));
        assert_eq!(r.tracks[2]["location"], "b/1.mp3");
        // The way back: the numbers are old ones, number 4 is another track by now. The name counts first.
        let later = json!([{ "id": 4, "name": "One", "artist": "", "location": "", "track": 1 }, { "id": 5, "name": "Two", "artist": "", "location": "", "track": 2 }]);
        let r = retrack(&later, now.as_array().unwrap()).unwrap();
        assert_eq!((r.were, r.named), (vec![Some(4), Some(5)], vec![Some(3), Some(4)]));
        assert!(retrack(&now, &[json!({ "name": " " })]).is_err());
        assert!(retrack(&now, &[]).unwrap().tracks.is_empty());
    }

    #[test]
    fn songs_put_back_are_matched_with_their_new_numbers() {
        let was = json!({ "tracks": [{ "id": 1, "name": "Intro", "track": 1, "location": "" }, { "id": 2, "name": "Intro", "track": 2, "location": "" }, { "id": 3, "name": "End", "track": 3, "location": "" }] });
        let got = json!({ "tracks": [{ "id": 12, "name": "Intro", "track": 2, "location": "" }, { "id": 11, "name": "Intro", "track": 1, "location": "" }, { "id": 13, "name": "End", "track": 9, "location": "" }] });
        let mut m = HashMap::new();
        renumber(&was, &got, &mut m);
        assert_eq!(m, HashMap::from([(1, 11), (2, 12), (3, 13)]));
    }
}
