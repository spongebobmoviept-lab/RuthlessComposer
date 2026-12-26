//! Control4's support page inside this page: what a search and a device have there, and one line with a way to the
//! program's own sign-in while nobody is signed in. There is no second form for the password.
use crate::data::{Guide, icon_of};
use crate::rows::{Row, row};
use area::{Cx, Loaded, Msg, Value, json};
use egui::Ui;
use kit::{Icon, controls, states};
use serde::Deserialize;
use std::sync::Arc;
use std::time::Duration;

/// How often it is looked whether somebody signed in meanwhile, in seconds. It asks this program only, not the site.
const EVERY: f64 = 2.0;

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Status { pub signed_in: bool, pub why: Option<String> }
/// One thing of the support page.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Hit { #[serde(flatten)] pub guide: Guide, pub date: String, pub line: String }
impl Hit {
    /// "Known issue, Mar 4, 2026. Version 1.2".
    pub fn says(&self) -> String {
        let mut s = self.guide.kind.clone();
        if !self.date.is_empty() { s = format!("{s}, {}", kit::when::written(&self.date)) }
        if !self.line.is_empty() { s = format!("{s}. {}", self.line) }
        s
    }
}
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Hits { pub guides: Vec<Hit>, pub total: usize, pub missing: Vec<String>, pub problem: Option<String> }

/// Who is signed in, looked at now and then.
#[derive(Default)]
pub struct Watch { asked: f64, inside: Option<bool> }
impl Watch {
    /// `None`: not known yet.
    pub fn look(&mut self, ui: &Ui, cx: &Cx) -> Option<Arc<Status>> {
        let now = ui.input(|i| i.time);
        if now - self.asked >= EVERY { self.asked = now; cx.ops.refresh("docs/support_status") }
        let s = cx.ops.read::<Status>("docs", "support_status", json!({})).value?;
        ui.ctx().request_repaint_after(Duration::from_secs_f64(EVERY));
        // Pages that said "sign in" are asked for again.
        if self.inside.replace(s.signed_in).is_some_and(|was| was != s.signed_in) { cx.ops.refresh("docs") }
        Some(s)
    }
}

pub fn search(cx: &Cx, text: &str) -> Loaded<Hits> { cx.ops.read("docs", "support_search", json!({ "text": text, "limit": 60 })) }
pub fn of_device(cx: &Cx, args: Value) -> Loaded<Hits> { cx.ops.read("docs", "support_for_device", args) }

/// Nobody is signed in: why that matters, and the way to the sign-in the program has.
pub fn signed_out(ui: &mut Ui, cx: &mut Cx, s: &Status) {
    controls::hint(ui, &format!("{}Sign in with your dealer account to see Control4's support page here.", s.why.as_ref().map(|w| format!("{w} ")).unwrap_or_default()));
    ui.add_space(4.0);
    button(ui, cx);
}
pub fn button(ui: &mut Ui, cx: &mut Cx) {
    if controls::button(ui, Icon::Cloud, "Sign in with the dealer account").on_hover_text("Opens Remote System, where the program signs in").clicked() { cx.publish(Msg::Run("shell.remote".into())) }
}
/// What could not be looked through, in one line.
pub fn missing(ui: &mut Ui, h: &Hits) { if let Some(p) = &h.problem { states::note(ui, Icon::Info, p) } }

/// The part "From the support page" of a device.
pub fn part(ui: &mut Ui, cx: &mut Cx, watch: &mut Watch, args: Value) -> Option<Guide> {
    let s = watch.look(ui, cx)?;
    controls::heading(ui, "From the support page");
    if !s.signed_in { signed_out(ui, cx, &s); return None }
    let r = of_device(cx, args);
    let Some(h) = &r.value else {
        match &r.error { Some(e) if !r.busy => states::note(ui, Icon::Offline, &e.message), _ => { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Asking the support page..."); }); } }
        return None;
    };
    let mut out = None;
    for g in &h.guides { if row(ui, &as_row(g, &g.says(), "", "")).clicked() { out = Some(g.guide.clone()) } }
    if h.guides.is_empty() && h.problem.is_none() { controls::hint(ui, "Nothing there names this model."); }
    missing(ui, h);
    out
}
pub fn as_row<'a>(h: &'a Hit, says: &'a str, words: &'a str, open: &str) -> Row<'a> {
    let g = &h.guide;
    Row { icon: icon_of(&g.kind), away: !g.saved, title: &g.title, right: if g.saved { "saved" } else { "" }, line: says, words, on: g.id == open }
}
