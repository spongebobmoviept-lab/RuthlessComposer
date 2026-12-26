//! What the pages of Network do through OvrC, for gear that this computer cannot sign in to itself: restart an outlet or a
//! port, and give a device always the same address. The engine asks first, in its own words; the question and its yes are the
//! ones of the tab OvrC (`ovrc/newjob_ask.rs`), so that it looks the same everywhere.
use crate::list::List;
use crate::ovrc::newjob_ask::{Asking, Came, How, Said, how};
use crate::site::{Want, s, socket};
use area::{Cx, Value, json};
use egui::{Align, Layout, RichText, Ui};
use kit::theme::{body_medium, mono};
use kit::{Icon, colors, controls, scroll, states};

/// The same change where the house needs the thing to stay online: a person does it, who types its name.
fn by_name(op: &str, args: &Value) -> Option<(&'static str, Value)> {
    let mut a = args.clone();
    match op {
        "outlet_set" => return Some(("outlet_network", a)),
        "port_restart" => a["do"] = json!("restart"),
        "port_power" => { a["do"] = json!(if a["on"] == true { "on" } else { "off" }); a.as_object_mut()?.remove("on"); }
        _ => return None,
    }
    Some(("port_network", a))
}

#[derive(Default)]
pub struct Through { asking: Asking<(&'static str, Value)> }
impl Through {
    pub fn busy(&self) -> bool { self.asking.busy() }
    /// First the question. Nothing is sent by this.
    pub fn want(&mut self, cx: &Cx, op: &'static str, args: Value) { self.asking.want(cx, (op, args.clone()), How { no: "", ..how(op) }, op, args) }
    /// Switch or restart something that gives power. `it`: a line of `ovrc/sockets`.
    fn power(&mut self, cx: &Cx, it: &Value, to: &'static str) {
        let (op, args) = if it["kind"] == "outlet" { ("outlet_set", json!({ "device": it["device"], "outlet": it["at"], "do": to })) }
            else if to == "restart" { ("port_restart", json!({ "device": it["device"], "port": it["at"] })) }
            else { ("port_power", json!({ "device": it["device"], "port": it["at"], "on": to == "on" })) };
        // One of these is refused anyway when it comes without the name.
        match by_name(op, &args).filter(|_| it["by_name"] == true) { Some((op, args)) => self.want(cx, op, args), None => self.want(cx, op, args) }
    }
    pub fn restart_port(&mut self, cx: &Cx, device: &str, port: &Value) { self.power(cx, &json!({ "kind": "port", "device": device, "at": port["port"], "by_name": port["restart_by_name"] }), "restart") }
    /// Call it in every frame.
    pub fn poll(&mut self, cx: &mut Cx) {
        let again = |cx: &Cx| for op in ["ovrc/sockets", "ovrc/ports", "ovrc/reservations"] { cx.ops.refresh(op) };
        match self.asking.ui(cx) {
            None | Some(Came::No(_)) => {}
            Some(Came::SignedOut(e)) => cx.error(&e),
            // Only now it is known that the house needs it.
            Some(Came::Failed((op, args), e)) => match by_name(op, &args).filter(|_| e.code == "person_only") {
                Some((op, args)) => self.want(cx, op, args),
                None => { kit::toast::warn(cx.ctx, Said::failed(&e).text); again(cx) }
            },
            Some(Came::Done(_, w)) => { let said = Said::went(&w); if said.good { cx.ok(said.text) } else { kit::toast::warn(cx.ctx, said.text) } again(cx) }
        }
    }

    /// Everything in the house that gives power and that OvrC can switch.
    pub fn sockets(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List) {
        let r = cx.read("ovrc", "sockets", json!({ "location": list.known.location }));
        let Some(v) = r.value else { return match r.error { Some(e) if !r.busy => controls::padded(ui, |ui| states::note(ui, Icon::Warning, &e.message)), _ => states::loading(ui, "Asking OvrC what gives power in this house...") } };
        let all: Vec<&Value> = v["sockets"].as_array().into_iter().flatten().collect();
        if all.is_empty() { return states::empty(ui, Icon::Outlet, "Nothing to switch", s(&v, "says")) }
        let mut want = None;
        let busy = self.busy();
        scroll(ui, "ovrc outlets", |ui| controls::padded(ui, |ui| {
            controls::hint(ui, "The outlets of the WattBoxes and the ports of the switches that give power, all through OvrC. Each asks before anything goes off.");
            for d in v["silent"].as_array().into_iter().flatten() { states::note(ui, Icon::Warning, &format!("{}: OvrC did not show its outlets or ports now.", s(d, "name"))) }
            let mut last = "";
            for (i, o) in all.iter().enumerate() {
                if s(o, "device") != last { last = s(o, "device"); controls::heading(ui, s(o, "device_name")) }
                let on: Vec<&str> = o["plugged"].as_array().into_iter().flatten().map(|p| s(p, "name")).collect();
                let name = if on.is_empty() { s(o, "name").to_string() } else { format!("{}: {}", s(o, "name"), on.join(", ")) };
                let number = o["at"].as_i64().map_or_else(|| s(o, "at").rsplit('-').next().unwrap_or("").to_string(), |n| n.to_string());
                let why = |k: &str| s(o, k).to_string();
                let can = |k: &str| o[k] == true && !busy;
                if let Some(to) = socket(ui, ("ovrc", i), &number, &name, o["on"].as_bool(), false, o["watts"].as_f64(), (can("can_switch"), why("why_not")), (can("can_restart"), why("why_not_restart"))) { want = Some((i, to)) }
            }
        }));
        if let Some((i, to)) = want { self.power(cx, all[i], to) }
    }

    /// The fixed addresses of a router that OvrC has. `false`: OvrC cannot show them, so the page helps in another way.
    pub fn reservations(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List, router: &str, want: &mut Option<Want>) -> bool {
        let at = json!({ "location": list.known.location, "device": router });
        let r = cx.read("ovrc", "reservations", at.clone());
        let Some(v) = r.value else {
            if r.error.is_some() && !r.busy { return false }
            controls::padded(ui, |ui| ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Asking OvrC for the fixed addresses..."); }));
            return true
        };
        if v["router"].is_null() || v["known"] == false { controls::padded(ui, |ui| states::note(ui, Icon::Info, s(&v, "says"))); return false }
        let busy = self.busy();
        let (mut give, mut free, mut away) = (None, None, false);
        let all: Vec<&Value> = v["reservations"].as_array().into_iter().flatten().collect();
        scroll(ui, "ovrc addresses", |ui| controls::padded(ui, |ui| {
            if let Some(w) = want.as_ref() {
                controls::card(ui, "", |ui| ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&w.name).font(body_medium()).color(colors().strong));
                    ui.label(RichText::new(format!("{}   {}", w.ip, w.mac)).font(mono()).color(colors().muted));
                    let has = all.iter().any(|r| crate::known::same_mac(s(r, "mac"), &w.mac) && s(r, "address") == w.ip && r["on"] != false);
                    if has { controls::badge(ui, "Always gets it", colors().ok); }
                    else if controls::button_with(ui, Icon::Lock, &format!("Always give it {}", w.ip), controls::Tone::Primary, !busy, "One moment...").clicked() { give = Some(w.clone()) }
                    if controls::icon_button(ui, Icon::Close, "Not this one").clicked() { away = true }
                }));
                ui.add_space(6.0);
            }
            controls::heading(ui, &format!("{}, from OvrC", s(&v["router"], "name")));
            controls::hint(ui, s(&v, "says"));
            for r in &all {
                let name = [s(r, "name"), s(r, "device_name"), "No name"].into_iter().find(|n| !n.is_empty()).unwrap_or("");
                let says = if r["on"] == false { "switched off".to_string() } else if !s(r, "has_now").is_empty() && s(r, "has_now") != s(r, "address") { format!("has {} until it starts again", s(r, "has_now")) } else { String::new() };
                ui.horizontal(|ui| {
                    Icon::Lock.show_with(ui, 14.0, if r["on"] == false { colors().muted } else { colors().ok });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if controls::named(controls::button_with(ui, Icon::Unlock, "Take away...", controls::Tone::Normal, !busy, "One moment..."), &format!("Take the reservation of {name} away")).clicked() { free = Some(s(r, "mac").to_string()) }
                        ui.label(RichText::new(s(r, "address")).font(mono())).on_hover_text(s(r, "mac"));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(name).font(body_medium()).color(colors().strong)).truncate()));
                    });
                });
                if !says.is_empty() { ui.horizontal(|ui| { ui.add_space(20.0); controls::hint(ui, &says); }); }
            }
            if want.is_none() { ui.add_space(4.0); controls::hint(ui, "For another device: right-click it in the list and choose \"Always give it this address\"."); }
        }));
        if away { *want = None }
        let mut ask = |more: Value| { let mut a = at.clone(); for (k, v) in more.as_object().into_iter().flatten() { a[k.as_str()] = v.clone() } self.want(cx, "reserve", a) };
        if let Some(w) = give { ask(json!({ "mac": w.mac, "address": w.ip, "name": w.name })) }
        if let Some(mac) = free { ask(json!({ "mac": mac, "remove": true })) }
        true
    }
}
