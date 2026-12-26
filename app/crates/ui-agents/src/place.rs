//! Where the house is, and what follows from it: today's sunrise and sunset, and the note when the project does not say it.
use crate::work::{i, s};
use area::{Cx, Msg, Value, json};
use chrono::Datelike;
use egui::Ui;
use kit::{Icon, controls, states, when};
use std::sync::Arc;

/// Sunrise and sunset of today, by the calendar of the house.
pub fn sun(cx: &Cx) -> Option<Arc<Value>> {
    let d = when::today();
    cx.ops.read::<Value>("agents", "sun", json!({ "year": d.year(), "month": d.month(), "day": d.day() })).value
}
/// When something at the sun happens today: "5:14 PM". `offset`: 1 sunrise, 2 sunset; `minutes` after it.
pub fn at_sun(sun: &Value, offset: i64, minutes: i64) -> Option<String> {
    let v = &sun[match offset { 1 => "sunrise", 2 => "sunset", _ => return None }];
    v.is_object().then(|| when::clock((i(v, "hour") * 60 + i(v, "min") + minutes).rem_euclid(1440) as u32))
}
/// Whether the project says where the house is. `None` while nobody knows.
fn placed(cx: &Cx) -> Option<bool> {
    let p = cx.ops.read::<Value>("system", "project", json!({})).value?;
    let data = p["data"].as_object()?;
    let said = |k: &str| match data.get(k) { Some(Value::String(t)) => t.trim().parse::<f64>().is_ok(), Some(Value::Number(_)) => true, _ => false };
    (data.contains_key("latitude") || data.contains_key("longitude")).then(|| said("latitude") && said("longitude"))
}
/// The note that the project has no location, with the way to it. `no`: a page knows it already.
pub fn missing(ui: &mut Ui, cx: &mut Cx, no: bool) {
    if !no && placed(cx) != Some(false) { return }
    // OvrC often has the address of the same house.
    let ovrc = if cx.ops.has("ovrc") { cx.ops.read::<Value>("ovrc", "house", json!({})).value.map(|h| s(&h, "address").to_string()).filter(|a| !a.trim().is_empty()) } else { None };
    controls::padded(ui, |ui| {
        states::note(ui, Icon::Warning, "The project does not say where the house is, so nothing can follow sunrise and sunset yet.");
        ui.horizontal_wrapped(|ui| {
            if controls::button(ui, Icon::Target, "Set the location").on_hover_text("Opens Location in System Design").clicked() { cx.publish(Msg::OpenItem { area: "system", id: 1 }) }
            if let Some(a) = ovrc { controls::hint(ui, &format!("OvrC knows it: {a}. Location offers it with one click.")); }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_sun_with_minutes_before_and_after_it() {
        let v = json!({ "sunrise": { "hour": 7, "min": 17 }, "sunset": { "hour": 17, "min": 40 } });
        assert_eq!((at_sun(&v, 2, -30).as_deref(), at_sun(&v, 1, 0).as_deref(), at_sun(&v, 0, 5)), (Some("5:10 PM"), Some("7:17 AM"), None));
        assert_eq!(at_sun(&json!({ "sunset": null }), 2, 0), None);
    }
}
