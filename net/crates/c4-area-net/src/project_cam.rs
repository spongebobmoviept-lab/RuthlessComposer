//! The cameras that the open Control4 project has: where their drivers find them, the video address, and a picture.
//! The drivers have the sign-ins already, so nobody types them again. A password never leaves the engine: an answer only
//! says that there is one. A camera behind a recorder (UniFi Protect) is reached the way its driver reaches it.
use crate::camera::{self, as_picture, private};
use crate::engine::Engine;
use crate::http::{Login, Request, Url};
use crate::target;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use c4_ctx::c4_core::{Element, item_type};
use c4_ctx::{AreaError, AreaResult, Ctx, json};
use std::time::Duration;

/// What the camera part of a driver says about itself.
#[derive(Clone, Debug, Default, PartialEq)]
struct Told {
    address: String,
    http: u16,
    https: u16,
    rtsp: u16,
    secure: bool,
    login: Option<Login>,
    /// The H.264 video goes over the web port.
    video_over_web: bool,
}
impl Told {
    /// Out of the answer to `GET_PROPERTIES`.
    fn read(root: &Element) -> Told {
        let text = |k: &str| root.iter(k).next().map(|e| e.text.trim().to_string()).unwrap_or_default();
        let yes = |k: &str| matches!(text(k).to_lowercase().as_str(), "true" | "1" | "yes");
        let port = |k: &str, usual: u16| text(k).parse().ok().filter(|p| *p > 0).unwrap_or(usual);
        let (user, password) = (text("username"), text("password"));
        Told {
            address: text("address"),
            http: port("http_port", 80),
            https: port("https_port", 443),
            rtsp: port("rtsp_port", 554),
            secure: yes("use_https"),
            login: (yes("authentication_required") && !user.is_empty()).then_some(Login { user, password }),
            video_over_web: yes("use_http_for_h264"),
        }
    }
    /// Where the picture is: `query` is what the driver answered, mostly only the last part.
    fn picture(&self, query: &str) -> Option<String> {
        let q = query.trim();
        if q.is_empty() || self.address.is_empty() { return None }
        if q.starts_with("http://") || q.starts_with("https://") { return Some(open(q)) }
        let (way, port) = if self.secure { ("https", self.https) } else { ("http", self.http) };
        Some(format!("{way}://{}:{port}/{}", self.address, q.trim_start_matches('/')))
    }
    /// The video address, without a sign-in in it.
    fn video(&self, query: &str) -> Option<String> {
        let q = query.trim();
        if q.is_empty() || self.address.is_empty() { return None }
        if q.contains("://") { return Some(open(q)) }
        Some(if self.video_over_web { format!("http://{}:{}/{}", self.address, self.http, q.trim_start_matches('/')) } else { format!("rtsp://{}:{}/{}", self.address, self.rtsp, q.trim_start_matches('/')) })
    }
    /// The sign-in, but only for the address that the driver has it for.
    fn login_for(&self, host: &str) -> Option<&Login> { self.login.as_ref().filter(|_| host.eq_ignore_ascii_case(&self.address)) }
}
/// Without a name and a password in it.
fn open(url: &str) -> String {
    let Some((way, rest)) = url.split_once("://") else { return url.into() };
    let cut = rest.find(['/', '?']).unwrap_or(rest.len());
    let (place, path) = rest.split_at(cut);
    format!("{way}://{}{path}", place.rsplit('@').next().unwrap_or(place))
}

/// Name and room of a camera of the project. An error when it is none.
async fn named(ctx: &Ctx, id: i64) -> AreaResult<(String, String)> {
    let items = ctx.items().await?;
    let n = items.by_id(id).ok_or_else(|| AreaError::not_found(format!("There is no device {id} in the project.")))?;
    if n.driver_file.as_deref() != Some("camera.c4i") { return Err(AreaError::bad_request(format!("\"{}\" is not a camera.", n.name))) }
    Ok((n.name.clone(), items.path(id).iter().rev().find(|p| p.item_type == item_type::ROOM).map(|r| r.name.clone()).unwrap_or_default()))
}
async fn told(ctx: &Ctx, id: i64) -> AreaResult<Told> { Ok(Told::read(&ctx.director().await?.agent_request(id, "GET_PROPERTIES", &[]).await?.check()?.root)) }
async fn asked(ctx: &Ctx, id: i64, command: &str, tag: &str, size: (&str, &str)) -> AreaResult<String> {
    let mut more = vec![("SIZE_X", size.0), ("SIZE_Y", size.1)];
    if tag != "snapshot_query_string" { more.push(("DELAY", "66")) }
    let r = ctx.director().await?.agent_request(id, command, &more).await?.check()?;
    Ok(r.root.iter(tag).next().map(|e| e.text.trim().to_string()).unwrap_or_default())
}
async fn video(ctx: &Ctx, id: i64, t: &Told, size: (&str, &str)) -> String { asked(ctx, id, "GET_RTSP_H264_QUERY_STRING", "rtsp_h264_query_string", size).await.ok().and_then(|q| t.video(&q)).unwrap_or_default() }

const SMALL: (&str, &str) = ("640", "480");
/// The video address that its driver uses, and the sign-in when it belongs there. `large`: the driver is asked for a
/// larger video; many give the same one.
pub async fn stream(ctx: &Ctx, id: i64, large: bool) -> AreaResult<(String, Option<Login>)> {
    let (name, _) = named(ctx, id).await?;
    let t = told(ctx, id).await?;
    let v = video(ctx, id, &t, if large { ("1920", "1080") } else { SMALL }).await;
    if !v.starts_with("rtsp://") { return Err(AreaError::unsupported(if v.is_empty() { format!("The driver of {name} gives no video address.") } else { format!("The video of {name} goes another way than RTSP. Only RTSP can be played here.") })) }
    // The driver said it, not a person: an address that cannot be is no wrong question.
    let (host, port) = crate::rtsp::parse(&v).map_err(|_| AreaError::unsupported(format!("The driver of {name} gives a video address that cannot be used.")))?;
    at_home(&host, port).await?;
    let login = t.login_for(&host).cloned();
    Ok((v, login))
}

/// `project_cameras`: every camera of the open project. One that does not answer stands there with the reason.
pub async fn list(ctx: &Ctx) -> AreaResult {
    if !ctx.is_connected() { return Ok(json!({ "cameras": [] })) }
    let all: Vec<i64> = ctx.items().await?.of_type(item_type::PROXY).into_iter().filter(|n| n.driver_file.as_deref() == Some("camera.c4i")).map(|n| n.id).collect();
    let mut out = vec![];
    for id in all {
        let (name, room) = named(ctx, id).await?;
        let mut v = json!({ "id": id, "name": name, "room": room });
        match told(ctx, id).await {
            Ok(t) => {
                v["video"] = json!(video(ctx, id, &t, SMALL).await);
                v["address"] = json!(t.address);
                v["user"] = json!(t.login.as_ref().map(|l| l.user.clone()).unwrap_or_default());
                v["sign_in"] = json!(t.login.is_some());
            }
            Err(e) => v["error"] = json!(e.message),
        }
        out.push(v);
    }
    Ok(json!({ "cameras": out }))
}
async fn at_home(host: &str, port: u16) -> AreaResult<()> {
    match crate::http::resolve(host, port).await? {
        std::net::SocketAddr::V4(a) if target::is_private(*a.ip()) => Ok(()),
        _ => Err(AreaError::new(403, "public_address", "Only cameras on a private network can be opened.")),
    }
}
/// `project_camera_picture`: one picture, from where the driver takes it.
pub async fn picture(ctx: &Ctx, id: i64) -> AreaResult {
    let (name, _) = named(ctx, id).await?;
    let t = told(ctx, id).await?;
    let q = asked(ctx, id, "GET_SNAPSHOT_QUERY_STRING", "snapshot_query_string", SMALL).await?;
    let u = Url::parse(&t.picture(&q).ok_or_else(|| AreaError::unsupported(format!("The driver of {name} gives no address for single pictures.")))?)?;
    at_home(&u.host, u.port).await?;
    let host = u.host.clone();
    let login = t.login_for(&host).cloned();
    let r = Request::get(u).login(login.as_ref()).most(12 << 20).limit(Duration::from_secs(10)).send().await?;
    let (kind, body) = as_picture(r, &host, login.is_some())?;
    Ok(json!({ "type": kind, "data": B64.encode(body) }))
}
/// `project_camera_test`: does the video play that the driver uses?
pub async fn test(ctx: &Ctx, id: i64, seconds: u64) -> AreaResult {
    let (v, login) = stream(ctx, id, false).await?;
    Ok(json!(crate::rtsp::test(&v, login.as_ref(), Duration::from_secs(seconds.clamp(1, 30))).await?))
}
/// `camera_sign_in_project`: sign in to a found camera with what its driver has.
pub async fn sign_in(e: &Engine, ctx: &Ctx, address: &str, id: i64, remember: bool) -> AreaResult {
    let host = private(address)?.to_string();
    let (name, _) = named(ctx, id).await?;
    let t = told(ctx, id).await?;
    // The password goes nowhere but to a camera.
    if t.address != host && !e.device(None, Some(&host)).is_ok_and(|d| d.kind == "camera" || d.kind == "doorstation" || d.onvif) { return Err(AreaError::bad_request(format!("{host} is not known as a camera. Scan the network first."))) }
    let login = t.login.ok_or_else(|| AreaError::not_found(format!("The driver of {name} has no sign-in.")))?;
    camera::sign_in(e, &host, login, remember).await
}

#[cfg(test)]
mod tests {
    use super::*;
    fn told(more: &str) -> Told { Told::read(&Element::parse(&format!("<response><address>10.77.0.4</address><http_port>80</http_port><https_port>443</https_port><rtsp_port>7447</rtsp_port><authentication_required>True</authentication_required><username>viewer</username><password>made-up-word</password>{more}</response>")).unwrap()) }

    #[test]
    fn a_driver_says_where_its_picture_and_its_video_are() {
        let t = told("");
        assert_eq!(t.picture("/snap?w=640").as_deref(), Some("http://10.77.0.4:80/snap?w=640"));
        assert_eq!(told("<use_https>True</use_https>").picture("snap").as_deref(), Some("https://10.77.0.4:443/snap"));
        assert_eq!(t.video("abc123").as_deref(), Some("rtsp://10.77.0.4:7447/abc123"));
        assert_eq!(told("<use_http_for_h264>true</use_http_for_h264>").video("live").as_deref(), Some("http://10.77.0.4:80/live"));
        assert_eq!((t.picture(""), t.video(" ")), (None, None), "a driver that says nothing gets no made-up address");
        assert_eq!(t.video("rtsp://viewer:made-up-word@10.77.0.9:7447/x").as_deref(), Some("rtsp://10.77.0.9:7447/x"), "no password in an address");
    }
    #[test]
    fn a_sign_in_only_goes_to_the_address_it_belongs_to() {
        let t = told("");
        assert_eq!(t.login_for("10.77.0.4").map(|l| l.user.as_str()), Some("viewer"));
        assert!(t.login_for("10.77.0.9").is_none());
        assert!(Told::read(&Element::parse("<r><username>viewer</username><authentication_required>False</authentication_required></r>").unwrap()).login.is_none());
        assert!(!format!("{t:?}").contains("made-up-word"));
    }
}
