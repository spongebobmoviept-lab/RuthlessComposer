//! Who hands out addresses here, and is there more than one?
use crate::list::List;
use crate::ping::length;
use area::{Cx, Jobs, Value, json};
use egui::{RichText, Ui};
use kit::theme::body_medium;
use kit::{Icon, colors, controls, scroll, states};

#[derive(Default)]
pub struct Dhcp { jobs: Jobs<()>, answer: Option<Result<Value, String>> }
impl Dhcp {
    pub fn empty(&self) -> bool { self.answer.is_none() }
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut Cx, list: &List) {
        for (_, r) in self.jobs.done() { self.answer = Some(r.map_err(|e| e.message)) }
        let busy = self.jobs.any();
        let mut go = false;
        controls::toolbar(ui, |ui| {
            go = controls::button_with(ui, Icon::Search, "Look for address servers", controls::Tone::Primary, !busy, "It is asking").clicked();
            if busy { states::busy(ui); controls::hint(ui, "Asking and waiting a few seconds..."); }
        });
        if go { self.answer = None; self.jobs.start((), cx.run("net", "dhcp_check", json!({}))) }
        let v = match &self.answer {
            None => { if !busy { crate::words::DHCP.fill(ui, &[]); } return }
            Some(Err(e)) => { controls::padded(ui, |ui| states::note(ui, Icon::Error, e)); return }
            Some(Ok(v)) => v,
        };
        // A speaker with a radio of its own waits for such questions, too, but for its own kind and not for this network.
        let own = |s: &Value| s["how"] == "listens" && matches!(s["kind"].as_str().unwrap_or(""), "speaker" | "media-player" | "tv" | "camera" | "light" | "printer" | "phone" | "telephone" | "doorstation");
        let (all, others): (Vec<&Value>, Vec<&Value>) = v["servers"].as_array().into_iter().flatten().partition(|s| !own(s));
        let sure = all.iter().filter(|s| s["how"] != "listens").count();
        let asked = v["asked"] == true;
        scroll(ui, "dhcp", |ui| controls::padded(ui, |ui| {
            match (sure, all.len()) {
                (2.., _) => states::note(ui, Icon::Error, "More than one device hands out addresses here. Switch one of them off, or devices will get wrong addresses."),
                (_, 0) if asked => states::note(ui, Icon::Warning, "Nobody offered an address. New devices will not get one on this network."),
                (_, 0) => states::note(ui, Icon::Info, "No address server was found."),
                (_, 1) if asked => states::note(ui, Icon::Ok, "One device hands out addresses. That is right."),
                (_, 1) => states::note(ui, Icon::Ok, "Only one address server was found. No other router or computer in the list waits for such questions."),
                _ => states::note(ui, Icon::Warning, "More than one device may hand out addresses. Look at each of them: on all but one it should be off."),
            }
            ui.add_space(8.0);
            for s in all {
                let t = |k: &str| s[k].as_str().unwrap_or("").to_string();
                let name = Some(t("name")).filter(|n| !n.is_empty() && *n != t("address")).unwrap_or_else(|| list.label(&t("address")));
                controls::card(ui, &if name == t("address") { name } else { format!("{name}   {}", t("address")) }, |ui| {
                    ui.label(RichText::new(match s["how"].as_str() { Some("offer") => "It offered an address just now", Some("lease") => "This computer has its address from it", _ => "It waits for address questions, so it probably hands out addresses" }).font(body_medium()).color(colors().strong));
                    let dns = s["dns"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
                    for (k, x) in [("Gives the address", t("offers")), ("Mask", t("mask")), ("Router", t("router")), ("Name servers", dns), ("Kept for", s["lease"].as_i64().map_or(String::new(), |l| length(l * 1000)))] { if !x.is_empty() { controls::row(ui, k, |ui| controls::code(ui, &x)); } }
                });
                ui.add_space(8.0);
            }
            if !others.is_empty() {
                let names = others.iter().map(|s| format!("{} ({})", s["name"].as_str().unwrap_or(""), s["address"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(", ");
                controls::hint(ui, &format!("Also waits for such questions, but such devices usually do that only for their own wireless parts: {names}"));
            }
            if !asked {
                let (n, silent) = (v["looked"].as_u64().unwrap_or(0), v["silent"].as_u64().unwrap_or(0));
                controls::hint(ui, "This system does not let an ordinary program ask for offers, so this was found another way: whom this computer has its address from, and which devices in the list wait for such questions.");
                if n == 0 { controls::hint(ui, "The device list is empty. Scan the network first, then look again."); }
                else if silent > 0 { controls::hint(ui, &format!("Of {n} devices in the list, {silent} do not say whether they wait for such questions. A second server among those would not show here.")); }
            }
        }));
    }
}
