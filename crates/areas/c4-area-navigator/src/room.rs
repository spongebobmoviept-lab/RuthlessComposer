//! What a room has on, and how it gets back there.
//!
//! A room can have a picture and a sound of its own at the same time: a television is on, and then music is started. It
//! reports both (`CURRENT_VIDEO_DEVICE`, `CURRENT_AUDIO_DEVICE`), and which channel, station or album it is
//! (`CURRENT MEDIA INFO`). Seen on a sealed 4.3.0:
//!
//! * starting a picture ends the sound of its own;
//! * starting a sound leaves the picture on;
//! * no command ends only the picture (`SELECT_VIDEO_DEVICE` with 0 is taken and does nothing). So a room that had
//!   sound and no picture gets back there through `ROOM_OFF`.
use crate::{av_state, need_room, not_confirmed, send, var_int, wait_for, VarIndex};
use c4_ctx::c4_core::{cmd_param, decode, Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

/// `(our word, the controller's type, the room command that lists them, the one that plays one)`.
const KINDS: [(&str, &str, &str, &str); 5] = [
    ("channel", "BROADCAST_VIDEO", "GET_VIDEO_MEDIA", "SELECT_VIDEO_MEDIA"),
    ("station", "BROADCAST_AUDIO", "GET_AUDIO_MEDIA", "SELECT_AUDIO_MEDIA"),
    ("album", "ALBUM", "GET_AUDIO_MEDIA", "SELECT_AUDIO_MEDIA"),
    ("movie", "MOVIE", "GET_VIDEO_MEDIA", "SELECT_VIDEO_MEDIA"),
    ("playlist", "PLAYLIST", "GET_AUDIO_MEDIA", "SELECT_AUDIO_MEDIA"),
];
type Kind = &'static (&'static str, &'static str, &'static str, &'static str);

fn kind(word: &str) -> AreaResult<Kind> {
    KINDS.iter().find(|k| k.0 == word).ok_or_else(|| AreaError::bad_request(format!("\"{word}\" cannot be played. Use channel, station, album, movie or playlist.")))
}

/// What a room has on.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct On {
    pub watch: i64,
    pub listen: i64,
    /// The channel, station or album: its kind and number.
    pub media: Option<(&'static str, i64)>,
}

impl On {
    pub async fn read(ctx: &Ctx, room: i64) -> AreaResult<On> {
        let reply = ctx.director().await?.get_variables_by_device(room).await?.check()?;
        let vars = VarIndex::new(&decode::variables(&reply.root));
        let on = |n: &str| var_int(&vars, room, n).filter(|d| *d > 0).unwrap_or(0);
        Ok(On { watch: on("CURRENT_VIDEO_DEVICE"), listen: on("CURRENT_AUDIO_DEVICE"), media: media(&reply.root) })
    }
    /// The call that brings the room back to this.
    pub fn undo(&self, room: i64) -> Value {
        let mut args = json!({ "room": room, "watch": self.watch, "listen": self.listen });
        if let Some((kind, id)) = self.media {
            args["media"] = json!({ "kind": kind, "id": id });
        }
        json!([{ "op": "restore", "args": args }])
    }
}

/// `CURRENT MEDIA INFO` of a room: its value is not a text but elements.
fn media(root: &Element) -> Option<(&'static str, i64)> {
    let v = root.iter("variable").find(|v| v.attr("name") == Some("CURRENT MEDIA INFO"))?;
    let i = v.iter("mediainfo").next()?;
    let id = i.child_text("mediaid")?.trim().parse::<i64>().ok().filter(|n| *n > 0)?;
    let wire = i.child_text("mediatype")?.trim();
    KINDS.iter().find(|k| k.1 == wire).map(|k| (k.0, id))
}

async fn wait_media(ctx: &Ctx, room: i64, want: (&'static str, i64)) -> AreaResult<bool> {
    for ms in [150u64, 300, 500, 800, 1200] {
        tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        if On::read(ctx, room).await?.media == Some(want) {
            ctx.invalidate("navigator:vars");
            return Ok(true);
        }
    }
    Ok(false)
}

fn params(k: Kind, id: i64) -> String {
    format!("{}{}{}", cmd_param("deselect", 1, "BOOL"), cmd_param("mediaid", id, "INT"), cmd_param("type", k.1, "STRING"))
}

/// Op `play`.
pub async fn play(ctx: &Ctx, args: &Args) -> AreaResult {
    let (room, id, k) = (args.i64("room")?, args.i64("id")?, kind(args.str("kind")?)?);
    let items = ctx.items().await?;
    let name = need_room(&crate::Project::new(&items.tree), room)?.name.clone();
    // The room itself says what it can play: a command for anything else is taken and does nothing.
    let has = ctx.director().await?.device_request(room, k.2, &[("type", k.1)]).await?.check()?;
    let Some(what) = has.root.iter("media").flat_map(|m| m.children.iter()).flat_map(|l| l.children.iter()).find(|e| e.child_text("id").and_then(|t| t.trim().parse().ok()) == Some(id)) else {
        return Err(AreaError::not_found(format!("\"{name}\" cannot play this {}. Its device may not be connected to the room, or the {} is gone from the list.", k.0, k.0)));
    };
    let title = what.child_text("name").or_else(|| what.child_text("title")).unwrap_or("").trim().to_string();
    let was = On::read(ctx, room).await?;
    send(ctx, room, k.3, &params(k, id)).await?;
    let ok = wait_media(ctx, room, (k.0, id)).await?;
    let state = av_state(&crate::device_vars(ctx, room).await?, room);
    if !ok {
        return Err(not_confirmed(&format!("\"{name}\" did not report \"{title}\""), json!({ "sent": k.3, "state": state })));
    }
    Ok(json!({ "sent": k.3, "confirmed": true, "name": title, "state": state, "undo": was.undo(room) }))
}

/// What has to be sent to get from `now` to `to`: the room off first, then the picture, then the sound.
fn steps(now: On, to: On) -> (bool, bool, bool) {
    let off = (now.watch != 0 || now.listen != 0) && to.watch == 0 && (now.watch != 0 || to.listen == 0);
    let left = if off { On::default() } else { now };
    // Starting the picture again also ends a sound of its own.
    let watch = to.watch != 0 && (left.watch != to.watch || (left.listen != to.listen && to.listen == 0));
    let listen = to.listen != 0 && (watch || left.listen != to.listen);
    (off, watch, listen)
}

/// Op `restore`.
pub async fn restore(ctx: &Ctx, args: &Args) -> AreaResult {
    let (room, watch, listen) = (args.i64("room")?, args.i64("watch")?.max(0), args.i64("listen")?.max(0));
    let media = match args.raw().get("media").filter(|m| m.is_object()) {
        Some(m) => Some((kind(m["kind"].as_str().unwrap_or(""))?, m["id"].as_i64().ok_or_else(|| AreaError::bad_request("Say the number of the media."))?)),
        None => None,
    };
    let items = ctx.items().await?;
    let project = crate::Project::new(&items.tree);
    let name = need_room(&project, room)?.name.clone();
    if let Some(gone) = [watch, listen].into_iter().find(|d| *d != 0 && project.item(*d).is_none()) {
        return Err(AreaError::not_found(format!("What \"{name}\" played before (device {gone}) is no longer in the project.")));
    }
    let was = On::read(ctx, room).await?;
    let to = On { watch, listen, media: None };
    let (off, picture, sound) = steps(was, to);
    let is = |v: &VarIndex, n: &str, d: i64| var_int(v, room, n).unwrap_or(0).max(0) == d;
    if off {
        send(ctx, room, "ROOM_OFF", "").await?;
        wait_for(ctx, room, |v| is(v, "CURRENT_VIDEO_DEVICE", 0) && is(v, "CURRENT_AUDIO_DEVICE", 0)).await?;
    }
    if picture {
        send(ctx, room, "SELECT_VIDEO_DEVICE", &cmd_param("deviceid", watch, "STRING")).await?;
        wait_for(ctx, room, |v| is(v, "CURRENT_VIDEO_DEVICE", watch)).await?;
    }
    if sound {
        send(ctx, room, "SELECT_AUDIO_DEVICE", &cmd_param("deviceid", listen, "STRING")).await?;
    }
    let mut again = true;
    if let Some((k, id)) = media.filter(|_| watch != 0 || listen != 0) {
        send(ctx, room, k.3, &params(k, id)).await?;
        again = wait_media(ctx, room, (k.0, id)).await?;
    }
    let (vars, ok) = wait_for(ctx, room, |v| is(v, "CURRENT_VIDEO_DEVICE", watch) && is(v, "CURRENT_AUDIO_DEVICE", listen)).await?;
    let state = av_state(&vars, room);
    if !ok {
        return Err(not_confirmed(&format!("\"{name}\" does not report what it played before"), json!({ "state": state })));
    }
    let note = (!again).then(|| format!("{name} is back on its device, but did not report the channel or station it had."));
    Ok(json!({ "confirmed": again, "state": state, "note": note, "undo": was.undo(room) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_room_gets_back_to_its_sound_and_its_picture() {
        let on = |watch, listen| On { watch, listen, media: None };
        // Music, then a film was started: the picture has to go, and only the room off ends it.
        assert_eq!(steps(on(76, 0), on(0, 84)), (true, false, true));
        assert_eq!(steps(on(76, 84), on(0, 84)), (true, false, true));
        // A picture with music over it, then another picture.
        assert_eq!(steps(on(223, 0), on(76, 84)), (false, true, true));
        // A picture, then music over it: the picture again, which ends the music.
        assert_eq!(steps(on(76, 84), on(76, 0)), (false, true, false));
        assert_eq!(steps(on(0, 0), on(76, 0)), (false, true, false));
        assert_eq!(steps(on(0, 231), on(0, 84)), (false, false, true), "one sound for another needs no room off");
        assert_eq!(steps(on(0, 84), on(0, 0)), (true, false, false));
        assert_eq!(steps(on(76, 84), on(76, 84)), (false, false, false), "it is there already");
        assert_eq!(steps(on(0, 0), on(0, 0)), (false, false, false));
    }

    #[test]
    fn a_room_tells_which_station_is_on() {
        // As a sealed 4.3.0 answers it.
        let of = |x: &str| media(&Element::parse(&format!("<c4soap><variables><variable deviceid=\"18\" variableid=\"1031\" name=\"CURRENT MEDIA INFO\" type=\"13\">{x}</variable></variables></c4soap>")).unwrap());
        assert_eq!(of("<mediainfo><deviceid>231</deviceid><queueid>0</queueid><mediaid>72</mediaid><mediatype>BROADCAST_AUDIO</mediatype></mediainfo>"), Some(("station", 72)));
        assert_eq!(of("<mediainfo><mediaid>0</mediaid><mediatype/></mediainfo>"), None);
        assert_eq!(of(""), None);
        let was = On { watch: 0, listen: 231, media: Some(("station", 72)) };
        assert_eq!(was.undo(18), json!([{ "op": "restore", "args": { "room": 18, "watch": 0, "listen": 231, "media": { "kind": "station", "id": 72 } } }]));
    }
}
