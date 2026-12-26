//! The photos of the Screen Saver agent. Composer keeps every photo as a JPEG once per screen size, in folders that
//! are named after the size, below `/media/<the agent's folder>` of the controller. Its list is what is in the
//! smallest one. The files go over the controller's web service; the agent is told when one came or went.

use crate::extra::{changed, find, photos, send, store, STORES, STORE_FIRST};
use crate::state::driver_base;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx};
use image::{codecs::jpeg::JpegEncoder, imageops, DynamicImage, Rgb, RgbImage};

/// The list and the small pictures of it; not in proportion.
const SMALL: (u32, u32) = (16, 16);
/// Filled up beside the photo, so each is exactly as big as its screen.
const SCREENS: &[(u32, u32)] = &[(800, 600), (320, 240), (800, 480), (640, 480), (720, 480), (1024, 768), (1280, 720)];
/// In proportion, nothing added: what the other sizes are made of again when a new screen needs one.
const WHOLE: (u32, u32) = (1920, 1080);
/// What Composer's file window offers.
pub const ENDINGS: &[&str] = &["bmp", "gif", "jpg", "jpeg", "tif", "tiff", "png"];

fn folder((w, h): (u32, u32)) -> String { if (w, h) == WHOLE { format!("{w}x{h}_orig") } else { format!("{w}x{h}") } }
/// The name without what Composer adds to make it the only one.
fn title(file: &str) -> &str { let stem = file.rsplit_once('.').map_or(file, |f| f.0); stem.rfind("_C4").filter(|n| *n > 0 && stem.len() - n == 39).map_or(stem, |n| &stem[..n]) }

/// The picture inside a box, in proportion; `filled` adds the border.
fn scaled(photo: &DynamicImage, size: (u32, u32), filled: bool, gray: bool) -> RgbImage {
    let small = photo.resize(size.0, size.1, imageops::FilterType::Triangle).to_rgb8();
    if !filled { return small }
    let mut out = RgbImage::from_pixel(size.0, size.1, if gray { Rgb([128; 3]) } else { Rgb([0; 3]) });
    imageops::overlay(&mut out, &small, ((size.0 - small.width()) / 2).into(), ((size.1 - small.height()) / 2).into());
    out
}
fn jpeg(p: &RgbImage) -> AreaResult<Vec<u8>> {
    let mut out = vec![];
    JpegEncoder::new_with_quality(&mut out, 85).encode_image(p).map_err(|e| AreaError::new(500, "picture", format!("The photo could not be made smaller: {e}.")))?;
    Ok(out)
}
/// Every file that a photo becomes: its folder and what is in it.
fn sizes(photo: &DynamicImage, gray: bool) -> AreaResult<Vec<(String, Vec<u8>)>> {
    let mut out = vec![];
    // The list goes by the smallest one, so that comes last: a photo that is only half there is not in the list.
    out.push((folder(WHOLE), jpeg(&scaled(photo, WHOLE, false, gray))?));
    for s in SCREENS { out.push((folder(*s), jpeg(&scaled(photo, *s, true, gray))?)) }
    out.push((folder(SMALL), jpeg(&photo.resize_exact(SMALL.0, SMALL.1, imageops::FilterType::Triangle).to_rgb8())?));
    Ok(out)
}

/// Where the photos are, `/media/<folder>`, or why they cannot be reached from here.
async fn place(ctx: &Ctx) -> AreaResult<(i64, Result<String, String>, bool)> {
    let agent = find(ctx, "agent_screensaver", "Screen Saver").await?;
    let (device, at, gray, _) = photos(ctx, agent).await?;
    let items = ctx.items().await?;
    let file = items.by_id(device).map(|n| driver_base(n.driver_file.as_deref().unwrap_or(""))).unwrap_or_default();
    let at = at.replace('\\', "/");
    let at = at.trim_matches('/');
    // With a storage device in the project but none chosen, say so; with none at all, say to add one first.
    let place = if device <= 0 { Err(if items.all().into_iter().any(store) { "Choose the File Storage Location first.".to_string() } else { STORE_FIRST.to_string() }) }
        else if at.is_empty() { Err("Give the folder a name first. Composer's is control4_pictures.".into()) }
        else if STORES.contains(&file.as_str()) && file.contains("mediastorage") { Err("The photos are on a disk or a USB stick. Its place on the network is not known here, so they are managed on the disk itself.".into()) }
        else if at.split('/').any(|p| p == "..") { Err("The folder is not a plain path.".into()) }
        else { Ok(format!("/media/{at}")) };
    Ok((agent, place, gray))
}
async fn names(ctx: &Ctx, at: &str) -> AreaResult<Vec<String>> {
    let mut all: Vec<String> = ctx.rest().await?.list_folder(&format!("{at}/{}", folder(SMALL))).await?.into_iter().filter(|(n, k)| k == "file" && n.to_lowercase().ends_with(".jpg")).map(|(n, _)| n).collect();
    all.sort_by_key(|n| n.to_lowercase());
    Ok(all)
}
async fn reached(ctx: &Ctx) -> AreaResult<(i64, String, bool)> {
    let (agent, at, gray) = place(ctx).await?;
    Ok((agent, at.map_err(AreaError::bad_request)?, gray))
}

pub async fn list(ctx: &Ctx) -> AreaResult {
    let (_, at, _) = place(ctx).await?;
    let (all, why) = match &at { Ok(p) => (names(ctx, p).await?, String::new()), Err(why) => (vec![], why.clone()) };
    Ok(json!({ "photos": all.iter().map(|n| json!({ "name": n, "title": title(n) })).collect::<Vec<_>>(), "folder": at.ok(), "why": why, "endings": ENDINGS }))
}
/// `screensaver_photo`: one photo to look at, as the points of a small picture.
pub async fn one(ctx: &Ctx, args: &Args) -> AreaResult {
    let name = args.str("name")?;
    let (_, at, _) = reached(ctx).await?;
    if !names(ctx, &at).await?.iter().any(|n| n == name) { return Err(AreaError::not_found(format!("There is no photo {name}."))) }
    let raw = ctx.rest().await?.get_file(&format!("{at}/{}/{name}", folder((320, 240)))).await?;
    let p = image::load_from_memory(&raw).map_err(|_| AreaError::new(502, "picture", "The file on the controller is not a photo."))?.to_rgb8();
    Ok(json!({ "name": name, "width": p.width(), "height": p.height(), "points": p.pixels().map(|c| (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32).collect::<Vec<_>>() }))
}
/// `screensaver_photo_add`: a photo of this computer, in all sizes.
pub async fn add(ctx: &Ctx, args: &Args) -> AreaResult {
    let path = std::path::PathBuf::from(args.str("path")?.trim());
    let stem = path.file_stem().and_then(|n| n.to_str()).unwrap_or("").to_string();
    let end = path.extension().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
    if !ENDINGS.contains(&end.as_str()) { return Err(AreaError::bad_request(format!("Only photos ({}).", ENDINGS.join(", ")))) }
    let (agent, at, gray) = reached(ctx).await?;
    let size = std::fs::metadata(&path).map_err(|_| AreaError::not_found(format!("There is no file {}.", path.display())))?.len();
    if size > 100 * 1024 * 1024 { return Err(AreaError::bad_request("The file is too big. 100 MB is the limit.")) }
    let own = path.clone();
    let files = tokio::task::spawn_blocking(move || {
        let photo = image::ImageReader::open(&own).and_then(|r| r.with_guessed_format()).map_err(|e| AreaError::bad_request(format!("The file cannot be read: {e}.")))?.decode().map_err(|_| AreaError::bad_request("This is not a photo that can be opened."))?;
        sizes(&photo, gray)
    }).await.map_err(|_| AreaError::new(500, "picture", "The photo could not be made smaller."))??;
    let stem: String = stem.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let name = format!("{stem}_C4{}.jpg", only());
    let rest = ctx.rest().await?;
    for (n, (folder, data)) in files.iter().enumerate() {
        if let Err(e) = rest.put_file(&format!("{at}/{folder}/{name}"), data).await {
            // Nothing half done stays behind.
            for (folder, _) in &files[..n] { let _ = rest.delete_file(&format!("{at}/{folder}/{name}")).await; }
            return Err(e.into());
        }
    }
    send(ctx, agent, "PICTURE_ADDED", &[]).await?;
    changed(ctx);
    if !names(ctx, &at).await?.contains(&name) { return Err(AreaError::conflict("The controller took the photo, but it is not in the list.")) }
    Ok(json!({ "name": name, "title": title(&name), "sizes": files.len(), "undo": [{ "op": "screensaver_photo_remove", "args": { "names": [name] } }] }))
}
pub async fn remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let gone: Vec<String> = args.get("names").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|n| n.as_str()).map(str::to_string).collect();
    if gone.is_empty() { return Err(AreaError::bad_request("Give the names of the photos, as in screensaver_photos.")) }
    let (agent, at, _) = reached(ctx).await?;
    let now = names(ctx, &at).await?;
    if let Some(n) = gone.iter().find(|n| !now.contains(n)) { return Err(AreaError::not_found(format!("There is no photo {n}."))) }
    let rest = ctx.rest().await?;
    // In every size there is, like Composer; the smallest one last, so that a break in the middle can be done again.
    let mut dirs: Vec<String> = rest.list_folder(&at).await?.into_iter().filter(|(_, k)| k == "directory").map(|(n, _)| n).collect();
    dirs.sort_by_key(|d| *d == folder(SMALL));
    for d in dirs { for (n, _) in rest.list_folder(&format!("{at}/{d}")).await? { if gone.contains(&n) { rest.delete_file(&format!("{at}/{d}/{n}")).await?; } } }
    send(ctx, agent, "PICTURE_REMOVED", &[]).await?;
    changed(ctx);
    if names(ctx, &at).await?.iter().any(|n| gone.contains(n)) { return Err(AreaError::conflict("A photo is still there.")) }
    Ok(json!({ "removed": gone }))
}
/// 32 hexadecimal digits in the groups Windows writes them in, another one every time.
fn only() -> String {
    use std::hash::{BuildHasher, Hasher};
    let n = || std::collections::hash_map::RandomState::new().build_hasher().finish();
    let t = format!("{:016x}{:016x}", n(), n());
    format!("{}-{}-{}-{}-{}", &t[..8], &t[8..12], &t[12..16], &t[16..20], &t[20..])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_photo_becomes_one_file_for_every_screen() {
        let photo = DynamicImage::ImageRgb8(RgbImage::from_pixel(400, 200, Rgb([250, 10, 10])));
        let all = sizes(&photo, false).unwrap();
        assert_eq!(all.len(), 9);
        assert_eq!((all[0].0.as_str(), all[8].0.as_str()), ("1920x1080_orig", "16x16"));
        for (at, data) in &all[1..] { let p = image::load_from_memory(data).unwrap(); assert_eq!(&format!("{}x{}", p.width(), p.height()), at) }
        let whole = image::load_from_memory(&all[0].1).unwrap();
        assert_eq!((whole.width(), whole.height()), (1920, 960), "in proportion, nothing beside it");
        // Black above it, or gray when the agent is set so.
        assert_eq!(scaled(&photo, (320, 240), true, false).get_pixel(5, 5).0, [0; 3]);
        assert_eq!(scaled(&photo, (320, 240), true, true).get_pixel(5, 5).0, [128; 3]);
    }
    #[test]
    fn the_name_is_shown_without_its_number() {
        let name = format!("Lake at dawn_C4{}.jpg", only());
        assert_eq!(title(&name), "Lake at dawn");
        assert_eq!((title("beach.jpg"), title("a_C4b.jpg")), ("beach", "a_C4b"));
        assert_ne!(only(), only());
    }
}
