//! Settings: every place this program is signed in to, in one list, and which AI the pages work with. The sign-in itself
//! stays where it belongs: the dealer account under Remote System, OvrC in its tab, a device on the page Network.
use crate::settings::Tab;
use crate::{Parts, Todo, Tone, button, button_with, wrap};
use area::{Cx, Msg, Value, json};
use egui::{Align, Layout, RichText, Ui};
use kit::{Icon, colors, controls, states};

/// One line of the list: what it is, whether somebody is signed in, and what it is good for.
struct Line { icon: Icon, name: String, on: Option<bool>, says: String, about: String, button: &'static str }
fn line(ui: &mut Ui, l: &Line, more: impl FnOnce(&mut Ui)) -> bool {
    let c = colors();
    let mut hit = false;
    ui.push_id(&l.name, |ui| ui.horizontal(|ui| {
        l.icon.show_with(ui, 20.0, l.icon.hue());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !l.button.is_empty() && controls::named(button_with(ui, Icon::None, l.button, Tone::Normal, true, ""), &format!("{}: {}", l.name, l.button)).clicked() { hit = true }
            more(ui);
            ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&l.name).color(c.strong));
                    match l.on { Some(true) => controls::badge(ui, "Signed in", c.ok), Some(false) => controls::badge(ui, "Not signed in", c.muted), None => controls::hint(ui, "") };
                });
                if !l.says.is_empty() { controls::hint(ui, &l.says); }
                if !l.about.is_empty() { ui.add(egui::Label::new(RichText::new(&l.about).font(kit::theme::small()).color(c.muted)).wrap()); }
            });
        });
    }));
    ui.add_space(8.0);
    hit
}
/// "camera:192.0.2.40@router" or "wattbox:AABBCCDDEEFF": what it is, and where.
fn device(key: &str) -> (String, String) {
    let (what, at) = key.split_once(':').unwrap_or(("", key));
    let what = match what { "camera" => "Camera", "router" => "Router", "wattbox" => "WattBox", "" => "Device", w => w };
    (what.into(), at.split('@').next().unwrap_or(at).into())
}

impl Parts {
    /// Settings > Sign-ins.
    pub(crate) fn sign_ins_ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        wrap(ui, "Every place this program can be signed in to. Each keeps its own sign-in, in the password store of this computer. Where there is none: in a private file, and GitHub only until Composer is closed.");
        ui.add_space(8.0);
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        let st = cx.read("shell", "account_status", json!({}));
        let v = st.value.as_deref().cloned().unwrap_or(Value::Null);
        let on = v["signed_in"] == true;
        if line(ui, &Line { icon: Icon::Account, name: "Dealer account (Control4)".into(), on: (!v.is_null()).then_some(on), says: if on { text(&v, "user") } else { st.error.as_ref().map_or(String::new(), |e| e.message.clone()) }, about: "Opens customers' systems from anywhere and gets this computer its dealer certificate.".into(), button: if on { "Open" } else { "Sign in..." } }, |_| {}) { self.settings.tab = Tab::Account }

        if Self::has_ovrc(cx) {
            let st = cx.read("ovrc", "status", json!({}));
            let v = st.value.as_deref().cloned().unwrap_or(Value::Null);
            let on = v["signed_in"] == true;
            let says = if on { text(&v, "user") } else { text(&v, "why") };
            if line(ui, &Line { icon: Icon::Site, name: "OvrC".into(), on: (!v.is_null()).then_some(on), says, about: "Your customers, their addresses and their devices, and registering controllers.".into(), button: if on { "Open" } else { "Sign in..." } }, |_| {}) { self.window = None; cx.publish(Msg::Show("ovrc")) }
        }

        if cx.ops.has("ai") {
            let st = cx.read("ai", "list", json!({}));
            let v = st.value.as_deref().cloned().unwrap_or(Value::Null);
            let used = v["all"].as_array().into_iter().flatten().find(|a| a["used"] == true).cloned().unwrap_or(Value::Null);
            let name = if used.is_null() { "Your AI".to_string() } else { format!("Your AI: {}", text(&used, "name")) };
            if st.busy && v.is_null() { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking for AI programs..."); }); }
            else if line(ui, &Line { icon: Icon::Ai, name, on: used["signed_in"].as_bool(), says: if used.is_null() { text(&v, "says") } else { text(&used, "says") }, about: "Works inside Plan, Programming and the Workshop with your own account. Everything also works without one.".into(), button: "Choose..." }, |_| {}) { self.settings.tab = Tab::Ai }
        }

        if cx.shared.pages.iter().any(|p| p.key == "field") || cx.ops.list().iter().any(|l| l.0 == "field") {
            let st = cx.read("field", "status", json!({}));
            let g = st.value.as_deref().map(|v| v["github"].clone()).unwrap_or(Value::Null);
            let on = g["state"] == "connected";
            if line(ui, &Line { icon: Icon::Github, name: "GitHub".into(), on: (!g.is_null()).then_some(on), says: if on { text(&g, "login") } else if g["state"] == "ended" { "The sign-in has ended.".into() } else { String::new() }, about: "Updates of this program and problem reports.".into(), button: if on { "Open" } else { "Sign in..." } }, |_| {}) { self.window = None; cx.publish(Msg::Run("field.github".into())) }
        }

        if cx.shared.pages.iter().any(|p| p.key == "net") {
            controls::heading(ui, "Devices on a network");
            let st = cx.read("net", "sign_ins", json!({}));
            let list = st.value.as_deref().and_then(|v| v["sign_ins"].as_array().cloned()).unwrap_or_default();
            if let Some(e) = &st.error { states::note(ui, Icon::Warning, &e.message) }
            else if list.is_empty() { controls::hint(ui, "None. A camera, a router or a WattBox asks for its sign-in when you open it on the page Network."); }
            let mut out = None;
            for s in &list {
                let key = text(s, "device");
                let (what, at) = device(&key);
                let l = Line { icon: Icon::Key, name: format!("{what} {at}"), on: None, says: format!("As {}{}", text(s, "user"), if s["saved"] == true { "" } else { ", until the program closes" }), about: String::new(), button: "Forget" };
                if line(ui, &l, |_| {}) { out = Some(key) }
            }
            if let Some(key) = out { self.jobs.start(Todo::Forget, cx.run("net", "sign_out", json!({ "device": key }))) }
        }
    }

    /// Settings > AI, the first part: the AI that works inside this program.
    pub(crate) fn own_ai_ui(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let c = colors();
        controls::heading(ui, "Your AI in Plan, Programming and the Workshop");
        wrap(ui, "Pick it once, here. It works with your own account at its maker: you sign in there, in the browser, and no password goes through Composer. Without an AI everything still works by hand.");
        ui.add_space(4.0);
        let st = cx.read("ai", "list", json!({}));
        let Some(v) = st.value.clone() else {
            if let Some(e) = &st.error { states::note(ui, Icon::Warning, &e.message); if button(ui, Icon::Refresh, "Look again").clicked() { cx.ops.refresh("ai") } }
            else { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Looking for AI programs..."); }); }
            return;
        };
        states::note(ui, if v["ready"] == true { Icon::Ok } else { Icon::Info }, v["says"].as_str().unwrap_or(""));
        let busy = self.jobs.running(|t| matches!(t, Todo::Ai(_)));
        for a in v["all"].as_array().into_iter().flatten() {
            let s = |k: &str| a[k].as_str().unwrap_or("");
            let (key, name) = (s("ai").to_string(), s("name").to_string());
            let (here, used) = (a["installed"] == true, a["used"] == true);
            ui.push_id(&key, |ui| ui.horizontal(|ui| {
                Icon::Ai.show_with(ui, 18.0, if used { c.accent } else { c.muted });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = |ui: &mut Ui, text: &str, tone: Tone, tip: &str| { let r = controls::named(button_with(ui, Icon::None, text, tone, !busy, "One moment"), &format!("{text}: {name}")); if tip.is_empty() { r.clicked() } else { r.on_hover_text(tip).clicked() } };
                    if !here { if b(ui, "How to get it", Tone::Quiet, s("page")) && let Err(e) = kit::outside::open(s("page")) { cx.error(&area::AreaError::internal(e)) } }
                    else {
                        if !used && b(ui, "Use this one", Tone::Primary, "Plan, Programming and the Workshop work with it from now on") { self.jobs.start(Todo::Ai("chosen"), cx.run("ai", "choose", json!({ "ai": key }))) }
                        if a["can_sign_in"] == true && b(ui, if a["signed_in"] == true { "Sign in again" } else { "Sign in" }, if used && a["signed_in"] == false { Tone::Primary } else { Tone::Quiet }, "Opens its own sign-in in your browser") { self.jobs.start(Todo::Ai("sign"), cx.run("ai", "sign_in", json!({ "ai": key }))) }
                    }
                    ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.horizontal(|ui| { ui.label(RichText::new(&name).color(c.strong)); if used { controls::badge(ui, "In use", c.ok); } });
                        controls::hint(ui, s("says"));
                        if a["tried"] == false { controls::hint(ui, "Not tried inside this program yet."); }
                    });
                });
            }));
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            if button_with(ui, Icon::Refresh, "Look again", Tone::Quiet, !busy, "One moment").on_hover_text("After you installed one or signed in").clicked() { self.jobs.start(Todo::Ai("again"), cx.run("ai", "list", json!({ "again": true }))) }
            if v["chosen"].is_string() && controls::link(ui, "Let the program choose").on_hover_text("Takes the first one that is on this computer").clicked() { self.jobs.start(Todo::Ai("chosen"), cx.run("ai", "choose", json!({ "ai": "" }))) }
        });
        ui.add_space(8.0);
        ui.separator();
    }
    /// What became of a press on that page.
    pub(crate) fn ai_done(&mut self, what: &str, v: &Value, cx: &mut Cx) {
        cx.ops.refresh("ai");
        if what == "sign" { cx.ok(v["says"].as_str().filter(|s| !s.is_empty()).unwrap_or("Sign in there, in your browser. Then press Look again.")) }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_kept_sign_in_says_what_and_where() {
        assert_eq!(super::device("camera:192.0.2.40@000FFF000000"), ("Camera".into(), "192.0.2.40".into()));
        assert_eq!(super::device("wattbox:000FFF000001"), ("WattBox".into(), "000FFF000001".into()));
    }
}
