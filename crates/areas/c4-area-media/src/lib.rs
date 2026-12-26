//! Area `media`: what every room can watch and listen to, the media devices of the
//! project, the media agents, the scanning set-up and the stored media lists.
//!
//! Where each piece comes from:
//!
//! | Op | Read from the Director |
//! |---|---|
//! | `overview` | the cached project tree only |
//! | `room` | `GET_AUDIO_DEVICES`, `GET_VIDEO_DEVICES`, `GET_VIDEO_AUDIO_DEVICES`, `GET_VIDEOWALL_DEVICES`, `GET_DEFAULT_VOLUME_INFO` to the room, `GetBindingsByDevice`, `GetVariablesByDevice`, `GetItem` |
//! | `matrix` | `GET_AUDIO_DEVICES` and `GET_VIDEO_DEVICES` to every room |
//! | `device` | the project tree, `GetBindingsByDevice`, the room table |
//! | `recent` | `GetItem` of the Recently Played Manager agent |
//! | `sessions` | `GET_AGENT_INFO` and `GetItem` of the Media Sessions agent |
//! | `now` | `GetVariablesByDevice` of the room |
//! | `scan` | `GetScanSchedule`, `GetVersionInfo` |
//! | `library` | `GET_AUDIO_MEDIA`, `GET_VIDEO_MEDIA` to the room (see the op for what was seen) |
//! | `media_list`, `playlists` | `GetMediaByDevice`, `GetMediaByType`, `GetMediaInfo`, always with their `type` (see [`store`]) |
//!
//! Run live on the lab (Director 3.4.2): every read above, and `room_volumes` on a room
//! added for the test and removed afterwards (set, read back with
//! `GET_DEFAULT_VOLUME_INFO`, both yes and no). Not run live, because they change an agent
//! that is part of the project: `sessions_threshold`, `recent_setting`, `recent_clear`.
//!
//! The stored-media editor (channels and stations, albums and movies, playlists, Clear, Export
//! and Import of a media list) is in [`store`]: every call of it was proven on a sealed
//! controller with OS 4.3.0 and with 3.4.2, and is refused in words on an older one. Still not found: starting and stopping a scan, setting the scan schedule and the
//! storage space numbers (`SetScanSchedule`, `StartDigitalScan`, ...). A virtual controller does
//! not know them at all, so they cannot be tried on a sealed one, and none of them is sent.
//!
//! **Do not try `GetMediaByType` without its `type`.** With `type` (string, `BROADCAST_AUDIO`)
//! it answers `<broadcasts/>` on the lab. Sent once without it, on 2026-12-23, Director 3.4.2
//! gave no answer, dropped the connection and refused new ones for some seconds: it had
//! restarted. Bad parameters are not always just ignored. Try the other media calls only on
//! a sealed controller, never on one that anybody uses.

mod agents;
mod library;
mod model;
mod played;
mod room;
mod store;

/// Read and write a media list as the controller's own XML, the format Composer exports and imports. The UI
/// (`ui-media`) saves what `list_to_xml` gives and feeds `list_from_xml` to the `media_import` op.
pub use store::{list_from_xml, list_to_xml};

use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};

/// The area key: `POST /api/media/<op>`.
pub const KEY: &str = "media";

/// Every op of this area.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("ping", "Answers without touching the Director"),
    OpInfo::read(
        "overview",
        "Rooms, media devices by group (stored, broadcast, services, players, displays, audio), the media agents and whether playlists are possible",
    ),
    OpInfo::read(
        "room",
        "What one room can listen to and watch, its end-points, what is on now, its default volumes and its Watch and Listen menus",
    )
    .args("{ id: number, fresh?: boolean }"),
    OpInfo::read("matrix", "Every source against every room: which rooms can listen to or watch it")
        .args("{ fresh?: boolean }"),
    OpInfo::read(
        "device",
        "One media device: driver, capabilities, connections, how it is wired and which rooms can use it",
    )
    .args("{ id: number }"),
    OpInfo::read("recent", "Recently Played Manager: its settings and what was played, by room and by service"),
    OpInfo::read("sessions", "Media Sessions agent: the volume limit of the session slider and the room groups"),
    OpInfo::read("scan", "Media scanning: the stored schedule, the storage devices, the scanner versions"),
    OpInfo::read(
        "library",
        "Stored albums and movies and broadcast stations and channels a room can reach (proven on a sealed 4.3.0)",
    )
    .args("{ room: number }"),
    OpInfo::read("now", "What is on in one room now: the device, the volume, and the devices the sound and the picture go through, in order")
        .args("{ id: number }"),
    OpInfo::read("media_counts", "How many channels, stations, albums and movies each device under Stored and Broadcast keeps"),
    OpInfo::read("media_played", "Which channels, stations, albums, movies and playlists a script plays (the line Select Media), how many lines, and in which scripts. Ask it before one of them is deleted"),
    OpInfo::read(
        "media_list",
        "The channels and stations of a cable box, satellite receiver or tuner, or the albums and movies of a storage device or disc changer, as the controller keeps them. Its entries are also the file for media_import",
    )
    .args("{ device: number }"),
    OpInfo::read("media_art", "The picture of an album or a movie as the controller keeps it: a JPEG as base64. A channel or station only tells the name of its picture, not the picture").args("{ id: number, kind: string }"),
    OpInfo::write(
        "media_add",
        "Add a channel, station, album or movie to a device and read it back. A name with its channel (or location) can be there only once",
    )
    .args("{ device: number, kind: 'channel' | 'station' | 'album' | 'movie', name: string, location: string, description?: string, genre?: string, artist?: string, year?: string, label?: string, notes?: string, tracks?: [{ name: string, artist?: string, location?: string }], rating?: string, run_time?: string, released?: string, studio?: string, director?: string, cast?: string, synopsis?: string, picture?: string (a JPEG as base64, 600 by 600 at most) }")
    .example(r#"{ "device": 223, "kind": "channel", "location": "5", "name": "News Five", "genre": "News" }"#),
    OpInfo::write(
        "media_edit",
        "Change the named fields of one entry (by id, or by was: the name and location it had) and read it back. Fields that are not named stay as they are; an empty text empties a field. picture gives it another picture; art: \"\" takes the picture off. to_kind makes a channel a station or a station a channel: the entry is taken out and put back with everything it had, under a new number, and the script lines that play it play it as what it is now (script_lines; scripts_left says which could not be changed). tracks of an album is its whole new track list in order (a track that was there keeps its artist, file and playlists; one that is left out goes)",
    )
    .args("{ device: number, kind: string, id?: number, was?: { name: string, location: string }, to_kind?: 'channel' | 'station', instead_of?: number (with to_kind, from undo: script lines that played that number play this one), name?: string, location?: string, ...the fields of media_add, tracks?: [{ id?: number, name: string, artist?: string, location?: string }] }"),
    OpInfo::write(
        "media_remove",
        "Remove one channel, station, album or movie from a device (by id, or by was), or several at once (entries), and read the list back. The songs of an album also leave the playlists (from_playlists names them). Answers what it was, and undo: the call that puts it back, the playlists included",
    )
    .args("{ device: number, kind?: string, id?: number, was?: { name: string, location: string }, entries?: [{ kind: string, name: string, location: string }] }")
    .destroys("These entries of the media list, and their songs in the playlists"),
    OpInfo::write(
        "media_clear",
        "Clear Media List: remove every entry a device keeps, read back, and answer what was there. Its songs also leave the playlists (from_playlists names them). undo in the answer is the call that puts everything back, the playlists included",
    )
    .args("{ device: number }")
    .destroys("Every channel, station, album and movie this device keeps, and its songs in the playlists"),
    OpInfo::write(
        "media_import",
        "Import Media List: put entries (the entries of media_list, of this or another job) on a device. What is there already stays; replace: true clears the device first. playlists (from undo of media_remove or media_clear) puts the songs back into their places in the playlists, and programming: true lets the script lines that played these entries by their old number (id) play them again. undo in the answer takes out only what was added",
    )
    .args("{ device: number, entries: [entry], replace?: boolean, playlists?: [{ name: string, songs: [song] }], programming?: boolean }"),
    OpInfo::read("playlists", "The playlists with their songs, every song a playlist can take, and whether the project has the My Music driver they need"),
    OpInfo::write("playlist_add", "New Playlist: make a playlist, optionally with songs (from playlists: the number, or an object with id, name, album and artist), and read it back. With a song this controller does not have, nothing is made")
        .args("{ name: string, songs?: [number | song], instead_of?: number (from undo of playlist_remove: script lines that played that number play this one) }"),
    OpInfo::write("playlist_rename", "Rename Playlist (by id, or by was: the name it had) and read it back").args("{ id?: number, was?: string, name: string }"),
    OpInfo::write("playlist_remove", "Delete Playlist (by id, or by was) and read back. Answers what it was. The songs stay in their albums")
        .args("{ id?: number, was?: string }")
        .destroys("The playlist; its songs stay in their albums"),
    OpInfo::write("playlist_songs", "Put songs at the end of a playlist, take songs out of it, or give it exactly these songs in this order (set), and read it back. A song that is in it already is not added a second time")
        .args("{ id?: number, was?: string, add?: [number | song], remove?: [number | song], set?: [number | song] }"),
    OpInfo::write(
        "room_volumes",
        "Set a room's default volumes (use them or not, listening, watching, mute when paused) and read them back",
    )
    .args("{ room: number, use_defaults?: boolean, audio?: 0-100, video?: 0-100, mute_when_paused?: boolean }"),
    OpInfo::write(
        "sessions_threshold",
        "Set the highest volume the media session slider may reach and read it back",
    )
    .args("{ value: number }"),
    OpInfo::write(
        "recent_setting",
        "Change Agent Enabled or Debug Mode of the Recently Played Manager and read it back (untested live)",
    )
    .args("{ name: 'Agent Enabled' | 'Debug Mode', value: 'On' | 'Off' }"),
    OpInfo::write(
        "recent_clear",
        "Empty the Recently Played history for every room and read it back (untested live; cannot be undone)",
    ),
];

/// Run one op.
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let args = Args::new(args);
    // The stored-media calls are sent only to a controller version they were tried on.
    if store::OPS.contains(&op) {
        store::tried_here(ctx).await?;
    }
    match op {
        "ping" => Ok(json!({ "area": KEY, "pong": true })),
        "overview" => library::overview(ctx).await,
        "room" => room::room(ctx, args.i64("id")?, args.bool_or("fresh", false)?).await,
        "now" => room::now(ctx, args.i64("id")?).await,
        "media_counts" => store::media_counts(ctx).await,
        "matrix" => room::matrix(ctx, args.bool_or("fresh", false)?).await,
        "device" => library::device(ctx, args.i64("id")?).await,
        "recent" => agents::recent(ctx).await,
        "sessions" => agents::sessions(ctx).await,
        "scan" => library::scan(ctx).await,
        "library" => library::library(ctx, args.i64("room")?).await,
        "media_played" => played::played(ctx).await,
        "media_list" => store::media_list(ctx, args.i64("device")?).await,
        "media_art" => store::media_art(ctx, &args).await,
        "media_add" => store::media_add(ctx, &args).await,
        "media_edit" => store::media_edit(ctx, &args).await,
        "media_remove" => store::media_remove(ctx, &args).await,
        "media_clear" => store::media_clear(ctx, args.i64("device")?).await,
        "media_import" => store::media_import(ctx, &args).await,
        "playlists" => store::playlists(ctx).await,
        "playlist_add" => store::playlist_add(ctx, &args).await,
        "playlist_rename" => store::playlist_rename(ctx, &args).await,
        "playlist_remove" => store::playlist_remove(ctx, &args).await,
        "playlist_songs" => store::playlist_songs(ctx, &args).await,
        "room_volumes" => room::set_volumes(ctx, args.parse::<room::VolumeChange>()?).await,
        "sessions_threshold" => agents::sessions_threshold(ctx, args.i64("value")?).await,
        "recent_setting" => agents::recent_setting(ctx, args.str("name")?, args.str("value")?).await,
        "recent_clear" => agents::recent_clear(ctx).await,
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}
