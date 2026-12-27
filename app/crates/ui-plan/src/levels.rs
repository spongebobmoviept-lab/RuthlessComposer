//! Levels of scenes and times of schedules, changed where they are shown.
use area::{Value, json};
use egui::{Key, Rect, Ui, UiBuilder};
use kit::theme::small;
use kit::{colors, controls};

/// One number or time of a plan. Scenes and schedules are counted from 0.
#[derive(Debug, Clone, PartialEq)]
pub enum Change { /** The light the way the scene writes it. */ Level(usize, String, i64), Seconds(usize, f64), /** "06:45", "sunset" or "sunrise", and the minutes after it (before it: below 0). */ Time(usize, String, i64) }

/// The field that is open, and the letters in it.
#[derive(Default)]
pub struct Edit { at: Option<(Spot, String)>, focus: bool, /** What was there before. */ was: String, /** Enter was pressed, and the words cannot be read. */ wrong: bool }
#[derive(Clone, PartialEq)]
pub enum Spot { Level(usize, usize), Seconds(usize), Time(usize), /** Another name for a device, a room, a floor. */ Device(String), Room(String), Floor(String) }

impl Edit {
    pub fn begin(&mut self, s: Spot, now: String) { (self.was, self.wrong, self.at, self.focus) = (now.clone(), false, Some((s, now)), true) }
    /// Whether a field is open somewhere.
    pub fn any(&self) -> bool { self.at.is_some() }
    pub fn is(&self, s: &Spot) -> bool { self.at.as_ref().is_some_and(|a| a.0 == *s) }
    /// The field itself, as long as it is open. Answers what `read` makes of the words once they are finished: words it
    /// cannot read leave the field open after Enter, with `want` below it: what can stand there.
    pub fn field<T>(&mut self, ui: &mut Ui, at: Rect, name: &str, want: &str, read: impl Fn(&str) -> Option<T>) -> Option<T> {
        let (_, text) = self.at.as_mut()?;
        let r = ui.scope_builder(UiBuilder::new().max_rect(at).id_salt("plan.edit"), |ui| controls::named(controls::field(ui, text, "", at.width()), name)).inner;
        if std::mem::take(&mut self.focus) {
            r.request_focus();
            // What is there is replaced by what is typed.
            let mut state = egui::TextEdit::load_state(ui.ctx(), r.id).unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.chars().count()))));
            state.store(ui.ctx(), r.id);
            return None;
        }
        if r.changed() { self.wrong = false }
        if self.wrong {
            let c = colors();
            egui::Area::new(r.id.with("want")).order(egui::Order::Foreground).fixed_pos(at.left_bottom() + egui::vec2(0.0, 3.0)).constrain(true).interactable(false).show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(8, 4)).stroke(egui::Stroke::new(1.0, c.warn)).show(ui, |ui| ui.add(egui::Label::new(egui::RichText::new(want).font(small()).color(c.text)).extend()));
            });
        }
        if !r.lost_focus() { return None }
        let out = if ui.input(|i| i.key_pressed(Key::Escape)) { None } else { read(text) };
        if out.is_none() && ui.input(|i| i.key_pressed(Key::Enter)) { r.request_focus(); self.wrong = true; return None }
        // Left with a click somewhere else: the old one stays, and that is said.
        if out.is_none() && *text != self.was && !ui.input(|i| i.key_pressed(Key::Escape)) { kit::toast::info(ui.ctx(), format!("Not changed. {want}")) }
        self.at = None;
        out
    }
}

/// "35" or "35%": 0 to 100. "off" and "on" say it as well.
pub fn level(t: &str) -> Option<i64> {
    let t = t.trim().trim_end_matches('%').trim().to_lowercase();
    match t.as_str() { "off" => Some(0), "on" => Some(100), t => t.parse().ok().filter(|n| (0..=100).contains(n)) }
}
pub fn seconds(t: &str) -> Option<f64> { t.to_lowercase().split_whitespace().next()?.trim_end_matches('s').parse().ok().filter(|n: &f64| (0.0..=3600.0).contains(n)) }
/// "6:45 AM", "18:30", "7pm", "sunset", "10 minutes before sunset", "1 hour after sunrise".
pub fn time(t: &str) -> Option<(String, i64)> {
    let t = t.trim().to_lowercase();
    if let Some(sun) = ["sunset", "sunrise"].into_iter().find(|s| t.ends_with(s)) {
        let rest = t[..t.len() - sun.len()].trim().trim_end_matches(" at").trim();
        if rest.is_empty() || rest == "at" { return Some((sun.into(), 0)) }
        let (n, way) = if let Some(n) = rest.strip_suffix("before") { (n, -1) } else { (rest.strip_suffix("after")?, 1) };
        // "1 hour 30 minutes"; a number alone is minutes.
        let (mut all, mut had) = (0, None);
        for w in n.split_whitespace() {
            if let Ok(x) = w.parse::<i64>() { if had.is_some() { return None } had = Some(x) }
            else if w.starts_with("hour") || w == "h" { all += 60 * had.take()? }
            else if w.starts_with("min") || w == "m" { all += had.take()? }
            else { return None }
        }
        all += had.unwrap_or(0);
        return (0..=720).contains(&all).then(|| (sun.into(), way * all));
    }
    let t = t.trim_start_matches("at ").replace([' ', '.'], "");
    let (t, half) = if let Some(t) = t.strip_suffix("am") { (t, Some(0)) } else if let Some(t) = t.strip_suffix("pm") { (t, Some(12)) } else { (&*t, None) };
    let (h, m) = t.split_once(':').unwrap_or((t, "00"));
    // "7" alone may be the morning or the evening.
    if half.is_none() && !t.contains(':') || m.len() != 2 { return None }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    let h = match half { Some(add) => if (1..=12).contains(&h) { h % 12 + add } else { return None }, None => h };
    (h < 24 && m < 60).then(|| (format!("{h:02}:{m:02}"), 0))
}
/// The words for a time in its field: what [`time`] reads.
pub fn said(at: &str, minutes: i64) -> String {
    if at.starts_with("sun") { return if minutes == 0 { at.into() } else { format!("{} minutes {} {at}", minutes.abs(), if minutes < 0 { "before" } else { "after" }) } }
    let hm = at.split_once(':').and_then(|(h, m)| Some((h.trim().parse::<u32>().ok()?, m.trim().parse::<u32>().ok()?)));
    hm.map_or(at.into(), |(h, m)| format!("{}:{m:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" }))
}

/// Writes it into a plan. Nothing else in it changes.
pub fn change(plan: &mut Value, c: &Change) -> bool {
    let (list, n) = match c { Change::Level(n, ..) | Change::Seconds(n, _) => ("scenes", n), Change::Time(n, ..) => ("schedules", n) };
    let Some(x) = plan.get_mut(list).and_then(|l| l.get_mut(*n)).and_then(Value::as_object_mut) else { return false };
    match c {
        Change::Level(_, light, to) => match x.get_mut("lights").and_then(|l| l.get_mut(light.as_str())) { Some(l) if *l != *to => { *l = json!(to); true } _ => false },
        // Typed for the whole scene: no light keeps a time of its own.
        Change::Seconds(_, s) => { x.insert("seconds".into(), if s.fract() == 0.0 { json!(*s as i64) } else { json!(s) }); x.remove("light seconds"); true }
        Change::Time(_, at, minutes) => {
            x.insert("at".into(), json!(at));
            if *minutes == 0 { x.remove("minutes"); } else { x.insert("minutes".into(), json!(minutes)); }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_the_way_people_write_them() {
        for (t, want) in [("6:45 AM", ("06:45", 0)), ("18:30", ("18:30", 0)), ("7pm", ("19:00", 0)), ("12:05 a.m.", ("00:05", 0)), ("12 pm", ("12:00", 0)), ("sunset", ("sunset", 0)), ("At Sunrise", ("sunrise", 0)), ("10 minutes before sunset", ("sunset", -10)), ("15 after sunrise", ("sunrise", 15)), ("1 hour 30 minutes after sunset", ("sunset", 90))] {
            assert_eq!(time(t), Some((want.0.to_string(), want.1)), "{t}");
        }
        for t in ["", "7", "25:00", "13 pm", "6:5", "soon", "ten before sunset", "900 before sunset"] { assert_eq!(time(t), None, "{t}") }
        for (at, m) in [("06:45", 0), ("00:05", 0), ("sunset", -10), ("sunrise", 0), ("sunset", 90)] { assert_eq!(time(&said(at, m)), Some((at.to_string(), m))) }
        assert_eq!((level("35%"), level("off"), level("101"), level("x"), seconds("3 seconds"), seconds("0.5"), seconds("-1")), (Some(35), Some(0), None, None, Some(3.0), Some(0.5), None));
    }
    #[test]
    fn only_that_number_changes() {
        let house: Value = serde_json::from_str(include_str!("../../../../crates/areas/c4-area-plan/example/house.json")).unwrap();
        for (i, s) in house["scenes"].as_array().unwrap().iter().enumerate() {
            for light in s["lights"].as_object().unwrap().keys() {
                let mut p = house.clone();
                assert!(change(&mut p, &Change::Level(i, light.clone(), 33)));
                assert_eq!(p["scenes"][i]["lights"][light], 33);
                p["scenes"][i]["lights"][light] = s["lights"][light].clone();
                assert_eq!(p, house);
            }
        }
        let mut p = house.clone();
        assert!(!change(&mut p, &Change::Level(0, "Nobody".into(), 3)) && p == house);
        p["scenes"][0]["light seconds"] = json!({ "Kitchen/Cans": 9 });
        assert!(change(&mut p, &Change::Seconds(0, 2.0)) && p["scenes"][0]["seconds"] == 2 && p["scenes"][0].get("light seconds").is_none());
        assert!(change(&mut p, &Change::Time(0, "19:30".into(), 0)) && p["schedules"][0]["at"] == "19:30" && p["schedules"][0].get("minutes").is_none() && p["schedules"][0]["do"] == house["schedules"][0]["do"]);
    }
}
