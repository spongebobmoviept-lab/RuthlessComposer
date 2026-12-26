//! The picture of a camera, in a small window of its own. The camera is asked from this computer, with the sign-in
//! that Network > Cameras keeps, or else once with the one the project has for it. After a refusal it is not asked again:
//! some cameras lock after a few wrong tries.
//!
//! Its live video comes first: the engine plays it and wakes this page for every picture. Until that is there, and
//! whenever it does not work, one single picture after another is asked for.
//!
//! A camera without an address, or that does not answer at the one it has, is looked for in the last scan of the network;
//! one click gives the project the address.
use super::Want;
use super::reach::Places;
use area::{Cx, Job, Msg, Value, json};
use base64::Engine;
use c4_area_net::video::{State, Viewer};
use egui::{ColorImage, CornerRadius, Rect, Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use kit::controls::Tone;
use kit::{Icon, colors, controls, dialog, states};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// Between a picture and the next question.
const EVERY: Duration = Duration::from_millis(500);

/// So long the first single picture may take before the video is asked for as well. It tells whether the sign-in is
/// right: both at once would be two wrong tries.
const FIRST: Duration = Duration::from_millis(1500);

/// Said under the picture while there is no video.
pub const LIVE: &str = "Live: a new picture as fast as the camera sends them.";

/// What the project has set for the camera.
#[derive(Default)]
struct Has { address: String, sign_in: bool, user: String }
#[derive(Clone, Copy, PartialEq)]
enum Asked { Address, SignIn, Picture }
/// The live video. One question starts it; from then on it brings its pictures by itself.
enum Video { Later, Asked(Job), On(Viewer), None }
pub struct Look { video: Video, /** The picture on screen is of the video. */ live: bool, /** What the camera sends. */ size: (usize, usize), /** Why there is no video. */ why: String, /** Asked for by its address, not by way of its driver. */ by_address: bool, /** A person wants another try. */ once_more: bool, /** A single picture came. */ told: bool, since: Instant, /** Not by way of the camera's driver: that way gave no picture. */ direct: bool, id: i64, name: String, has: Option<Has>, asked: Option<(Asked, Job)>, making: Option<Receiver<Option<ColorImage>>>, picture: Option<TextureHandle>, next: Instant, error: String, /** The camera wants a sign-in. */ sign_in: bool, /** The sign-in of the project was tried. */ tried: bool, /** It did not answer: it may be somewhere else. */ lost: bool }
impl Look {
    pub fn new(id: i64, name: String) -> Look { Look { video: Video::Later, live: false, size: (0, 0), why: String::new(), by_address: false, once_more: false, told: false, since: Instant::now(), direct: false, id, name, has: None, asked: None, making: None, picture: None, next: Instant::now(), error: String::new(), sign_in: false, tried: false, lost: false } }
    pub fn id(&self) -> i64 { self.id }
    /// Its address was changed: everything from the start.
    pub fn again(&mut self) { *self = Look { picture: self.picture.take(), once_more: true, ..Look::new(self.id, std::mem::take(&mut self.name)) } }

    /// For a page that draws the picture itself: call it in every frame while the page is open.
    pub(super) fn frame(&mut self, ctx: &egui::Context, cx: &mut Cx) { self.poll(ctx, cx) }
    /// What the picture is, in one line.
    pub(super) fn says(&self) -> String { if self.live { format!("Live video, {} x {}", self.size.0, self.size.1) } else if self.picture.is_some() { LIVE.into() } else { "Asking the camera for a picture...".into() } }
    pub(super) fn picture(&self) -> Option<&TextureHandle> { self.picture.as_ref() }
    pub(super) fn error(&self) -> &str { if self.live || self.starting() { "" } else { &self.error } }
    /// The video may still come, so a single picture that did not is no trouble yet.
    fn starting(&self) -> bool { match &self.video { Video::Asked(_) => true, Video::On(v) => v.now().state == State::Starting, _ => false } }

    /// The video: start it, take its pictures, and say why there is none.
    fn film(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        match &mut self.video {
            Video::Later => {
                let Some(h) = self.has.as_ref().filter(|h| !h.address.is_empty()) else { return };
                let told = self.told || self.direct || !self.error.is_empty();
                // The address itself is only worth a question when single pictures come from there.
                if self.by_address && !(self.direct && self.picture.is_some()) { if !self.direct || !self.error.is_empty() { self.video = Video::None } return }
                if self.sign_in { return }
                if !told && self.since.elapsed() < FIRST { return ctx.request_repaint_after(FIRST) }
                let mut ask = if self.by_address { json!({ "address": h.address }) } else { json!({ "id": self.id }) };
                if std::mem::take(&mut self.once_more) { ask["again"] = json!(true) }
                self.video = Video::Asked(cx.run("net", "camera_live", ask));
            }
            Video::Asked(j) => {
                let Some(r) = j.take() else { return };
                let wake = ctx.clone();
                match r {
                    Ok(v) if v["state"] == "stopped" => self.no_film(v["code"].as_str().unwrap_or(""), v["why"].as_str().unwrap_or("")),
                    Ok(v) => match v["stream"].as_u64().and_then(|n| Viewer::new(n, move || wake.request_repaint())) { Some(v) => { self.video = Video::On(v); self.film(ctx, cx) } None => self.no_film("", "") },
                    Err(e) => self.no_film(&e.code, &e.message),
                }
            }
            Video::On(v) => {
                if let Some(f) = v.newest() { self.live = true; show(&mut self.picture, ctx, ColorImage::from_rgba_premultiplied([f.width, f.height], &f.rgba)) }
                let now = v.now();
                match now.state {
                    State::Starting => {}
                    State::Playing => (self.size, self.why) = ((now.width, now.height), String::new()),
                    // The engine tries it again by itself. Meanwhile there are single pictures.
                    State::Waiting => (self.live, self.why) = (false, now.why),
                    State::Stopped => self.no_film(&now.code, &now.why),
                    // Nobody looked for a while, and now somebody does.
                    State::Ended => { (self.live, self.video) = (false, Video::Later); ctx.request_repaint() }
                }
            }
            Video::None => {}
        }
    }
    fn no_film(&mut self, code: &str, why: &str) {
        self.live = false;
        if self.why.is_empty() { self.why = why.into() }
        // It was the sign-in of the project: that one is not tried a second time.
        self.tried |= code == "sign_in_refused";
        // The driver knows no video, but the camera itself may. A refused sign-in is not tried in another way.
        self.video = if self.by_address || code.starts_with("sign_in") { Video::None } else { self.by_address = true; Video::Later };
    }

    fn poll(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        if let Some((what, r)) = self.asked.as_mut().and_then(|(w, j)| Some((*w, j.take()?))) {
            self.asked = None;
            match (what, r) {
                (Asked::Address, Ok(v)) => {
                    let has = Has { address: v["address"].as_str().unwrap_or("").trim().to_string(), sign_in: v["has_sign_in"] == true, user: v["user"].as_str().unwrap_or("").to_string() };
                    if has.address.is_empty() { self.error = "This camera has no address in the project yet.".into(); self.lost = true }
                    self.has = Some(has)
                }
                (Asked::SignIn, Ok(_)) => { (self.sign_in, self.error) = (false, String::new()); self.next = Instant::now() }
                // The video was faster.
                (Asked::Picture, _) if self.live => {}
                (Asked::Picture, Ok(v)) => {
                    self.told = true;
                    let (data, (tell, wait), ctx) = (v["data"].as_str().unwrap_or("").to_string(), channel(), ctx.clone());
                    std::thread::spawn(move || { let _ = tell.send(decode(&data)); ctx.request_repaint() });
                    self.making = Some(wait)
                }
                // A camera behind a recorder (UniFi Protect) gives its picture only the way its driver goes. Without that way it is asked itself.
                (Asked::Picture, Err(e)) if !self.direct => {
                    self.direct = true;
                    // Its sign-in is the one of the project: it was refused, and is not tried a second time.
                    self.tried |= e.code.starts_with("sign_in");
                    self.by_address |= e.code == "sign_in_refused";
                    self.next = Instant::now()
                }
                (_, Err(e)) => {
                    let wants = e.code.starts_with("sign_in");
                    // The project knows a user name and password: tried once, as its touch screens do all day.
                    if what == Asked::Picture && wants && !self.tried && self.has.as_ref().is_some_and(|h| h.sign_in) {
                        self.tried = true;
                        self.asked = Some((Asked::SignIn, cx.run("navigator", "camera_sign_in", json!({ "id": self.id }))));
                        return
                    }
                    (self.sign_in, self.lost, self.error) = (wants, what == Asked::Picture && !wants, e.message)
                }
            }
        }
        if let Some(p) = self.making.as_ref().and_then(|w| w.try_recv().ok()) {
            self.making = None;
            self.next = Instant::now() + EVERY;
            match p {
                _ if self.live => {}
                Some(i) => show(&mut self.picture, ctx, i),
                None => self.error = "What the camera sent is not a picture.".into(),
            }
        }
        self.film(ctx, cx);
        if !self.live && self.error.is_empty() && self.asked.is_none() && self.making.is_none() {
            match &self.has {
                None => self.asked = Some((Asked::Address, cx.run("navigator", "camera", json!({ "id": self.id })))),
                // The driver has no single picture. Its video may still come: until that is known, nothing else is tried.
                Some(_) if self.direct && self.starting() => {}
                Some(_) if Instant::now() >= self.next && !self.direct => self.asked = Some((Asked::Picture, cx.run("net", "project_camera_picture", json!({ "id": self.id })))),
                Some(h) if Instant::now() >= self.next => self.asked = Some((Asked::Picture, cx.run("net", "camera_picture", json!({ "address": h.address })))),
                _ => ctx.request_repaint_after(self.next.saturating_duration_since(Instant::now())),
            }
        }
    }

    /// False: it was closed.
    pub fn show(&mut self, ctx: &egui::Context, cx: &mut Cx, busy: bool, wants: &mut Vec<Want>) -> bool {
        self.poll(ctx, cx);
        let (mut again, mut sign_in, mut close, mut set_up) = (false, false, false, false);
        let title = self.name.clone();
        let open = dialog::show(ctx, &title, 560.0, |ui| self.body(ui, cx, busy, wants), |ui| {
            close = controls::button(ui, Icon::None, "Close").clicked();
            if !self.error().is_empty() { again = controls::button(ui, Icon::Refresh, "Try again").clicked() }
            if self.has.as_ref().is_some_and(|h| !h.address.is_empty()) { sign_in = controls::button(ui, Icon::Hub, if self.sign_in { "Sign in..." } else { "Show in Network" }).clicked() }
            // Its own page has the address, the ports and the sign-in.
            if (self.lost || self.sign_in) && !self.error().is_empty() { set_up = controls::button_with(ui, Icon::AreaSystem, "Set it up", Tone::Quiet, true, "").on_hover_text("Opens the camera in System Design").clicked() }
        });
        // Its address may have been typed since then: that is read again too.
        if again { self.again(); ctx.request_repaint() }
        if sign_in {
            cx.publish(Msg::Show("net"));
            cx.publish(Msg::Other { to: "net", what: "camera", data: json!({ "address": self.has.as_ref().map(|h| &h.address) }) });
        }
        if set_up { wants.push(Want::System(self.id)) }
        open && !close && !sign_in && !set_up
    }

    /// In a window or on a page that somebody else draws.
    pub fn inside(&mut self, ui: &mut Ui, cx: &mut Cx, busy: bool, wants: &mut Vec<Want>) {
        self.poll(ui.ctx(), cx);
        self.body(ui, cx, busy, wants);
        if self.error().is_empty() { return }
        ui.horizontal(|ui| {
            if controls::button(ui, Icon::Refresh, "Try again").clicked() { self.again(); ui.ctx().request_repaint() }
            if let Some(h) = self.has.as_ref().filter(|h| !h.address.is_empty()) && controls::button(ui, Icon::Hub, if self.sign_in { "Sign in..." } else { "Show in Network" }).clicked() {
                cx.publish(Msg::Show("net"));
                cx.publish(Msg::Other { to: "net", what: "camera", data: json!({ "address": h.address }) });
            }
        });
    }
    fn body(&self, ui: &mut Ui, cx: &mut Cx, busy: bool, wants: &mut Vec<Want>) {
        let c = colors();
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_width() * 9.0 / 16.0), Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, format!("Picture of {}", self.name)));
        ui.painter().rect(r, CornerRadius::same(6), c.pane, Stroke::new(1.0, c.line), StrokeKind::Inside);
        match &self.picture {
            Some(t) => { let s = t.resolution_vec2(); ui.painter().image(t.id(), Rect::from_center_size(r.center(), s * (r.width() / s.x).min(r.height() / s.y)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE); }
            None => Icon::Camera.paint(ui.painter(), r.center(), 32.0, c.faint),
        }
        ui.add_space(6.0);
        let error = self.error();
        if !error.is_empty() { states::note(ui, Icon::Warning, &if self.picture.is_some() { format!("{error} This is the last picture it sent.") } else { error.into() }) }
        else if self.asked.as_ref().is_some_and(|a| a.0 == Asked::SignIn) { controls::hint(ui, "Signing in with what the project has for it..."); }
        else { controls::hint(ui, &self.says()); }
        // Always the same room for it: what stands below must not move away under the mouse.
        let top = ui.cursor().top();
        if !self.live && self.picture.is_some() && !self.why.is_empty() { controls::hint(ui, &format!("No live video now. {}", self.why)); }
        ui.add_space((top + 20.0 - ui.cursor().top()).max(0.0));
        let Some(h) = &self.has else { return };
        if self.lost && !error.is_empty() { return self.places(ui, cx, &h.address, busy, wants) }
        if self.picture.is_some() && error.is_empty() { self.who(ui, cx, h) }
    }

    /// The picture is here. Whether the project signs in the same way is what decides about the touch screens.
    fn who(&self, ui: &mut Ui, cx: &mut Cx, h: &Has) {
        // By way of its driver the address may be the one of a recorder, and what the last scan did not find is not asked about.
        if !self.direct || self.live && !self.by_address { return }
        let list = cx.ops.read::<Value>("net", "devices", json!({})).value;
        let here = |d: &Value| d["ip"] == *h.address || d["also"].as_array().is_some_and(|a| a.iter().any(|x| *x == *h.address));
        if !list.as_ref().and_then(|v| v["devices"].as_array()).is_some_and(|l| l.iter().any(here)) { return }
        let known = cx.ops.read::<Value>("net", "device", json!({ "address": h.address })).value;
        let own = known.as_ref().and_then(|v| v["camera_user"].as_str()).unwrap_or("");
        if own.is_empty() { return }
        if !h.sign_in { states::note(ui, Icon::Info, &format!("This program signs in as {own}. The project has no sign-in for this camera, so touch screens may get no picture. Type it on the camera's page in System Design.")) }
        else if own != h.user { states::note(ui, Icon::Info, &format!("This program signs in as {own}, the project as {}. If touch screens show no picture, the one in the project is wrong.", if h.user.is_empty() { "nobody" } else { &h.user })) }
    }

    /// Where it may be, with one click to take it over.
    fn places(&self, ui: &mut Ui, cx: &mut Cx, address: &str, busy: bool, wants: &mut Vec<Want>) {
        let p = Places::read(cx.ops, self.id, &self.name, address);
        if p.busy && p.list.is_empty() { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking for it in the last scan of the network..."); }); return }
        let locked = crate::look_only(cx.ops);
        let why = if locked { crate::LOOK_ONLY } else { "The last change is still on its way" };
        for l in p.list.iter().take(6) {
            ui.horizontal(|ui| {
                Icon::Camera.show(ui);
                ui.label(if l.same { format!("It answers at {} now.", l.ip) } else { l.words.clone() });
                if !l.same { controls::hint(ui, &l.ip); }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = controls::button_with(ui, Icon::Check, if l.same { "Use that" } else { "This is it" }, if l.same { Tone::Primary } else { Tone::Normal }, !busy && !locked, why);
                    if controls::named(b, &format!("Use {}", l.ip)).on_hover_text(format!("Gives {} the address {} in the project. Undo takes it back", self.name, l.ip)).clicked() { wants.push(Want::CameraAt { id: self.id, name: self.name.clone(), address: l.ip.clone() }) }
                });
            });
        }
        if !p.list.is_empty() { return }
        controls::hint(ui, &if !p.why.is_empty() { p.why } else if p.scanned { "No camera of the last scan fits. Scan again if it was just connected.".to_string() } else { "Scan the network once, then the cameras that were found stand here.".into() });
        if controls::button(ui, Icon::Network, "Open Network").on_hover_text("Scan there, then come back").clicked() { cx.publish(Msg::Show("net")) }
    }
}

fn show(at: &mut Option<TextureHandle>, ctx: &egui::Context, i: ColorImage) { match at { Some(t) => t.set(i, egui::TextureOptions::LINEAR), None => *at = Some(ctx.load_texture("camera", i, egui::TextureOptions::LINEAR)) } }
/// Small enough for the window it is shown in.
fn decode(data: &str) -> Option<ColorImage> {
    let i = image::load_from_memory(&base64::engine::general_purpose::STANDARD.decode(data).ok()?).ok()?;
    let i = if i.width() > 1280 { i.resize(1280, 1280, image::imageops::FilterType::Triangle) } else { i };
    Some(ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i.to_rgba8()))
}
#[cfg(test)]
#[test]
fn only_pictures_are_shown() { assert!(decode("not base64!").is_none() && decode("AAAA").is_none()) }
