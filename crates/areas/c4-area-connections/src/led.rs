//! The light of a button that gets connected.
//!
//! The controller changes the LED of a keypad button by itself when the button is joined to a light: the
//! behavior becomes "Follow Connection" and the colors become those of the light. None of it goes back when
//! the connection is taken away (read on 3.4.2 and 4.3.0; seen again on a sealed 4.3.0, 2026-12-24). So
//! whoever makes a connection looks at the buttons before and after, and says in the way back how they were.
//! The writing itself is `system/set_button`.

use std::time::Duration;

use c4_ctx::c4_core::Element;
use c4_ctx::{json, Ctx, Value};

use crate::names::Names;

pub const CLASS: &str = "BUTTON_LINK";

/// One button: what a connection changes of it, as far as it can be set again.
#[derive(Clone, Debug, PartialEq)]
pub struct Led {
    /// The item that was asked about, and the sort of button as `system/set_button` names it.
    id: i64,
    of: &'static str,
    button: i64,
    /// The LED behavior. 0 is "Follow Connection".
    led: Option<i64>,
    on: Option<String>,
    off: Option<String>,
    /// The colors come from the connection and cannot be set.
    locked: bool,
}

/// The buttons in the answer about one item. Its state is elements, or the same as text. What the driver
/// file says the device cannot do is left out: it could not be set again.
fn buttons(id: i64, answer: &Element) -> Vec<Led> {
    let Some(item) = answer.iter("item").next() else { return Vec::new() };
    let Some(s) = item.child("state") else { return Vec::new() };
    let Some(state) = s.children.first().cloned().or_else(|| Element::parse(s.text.trim()).ok()) else { return Vec::new() };
    // The first word counts, and the item's own comes before that of its driver file: what `system/set_button` goes by.
    let can = |n: &str| state.iter("capabilities").chain(item.find("devicedata/capabilities")).find_map(|c| c.child_text(n)).is_some_and(|t| t.trim().eq_ignore_ascii_case("true"));
    let mut out = Vec::new();
    for (tag, of) in [("KEYPAD_BUTTON_INFO", "keypad"), ("TOP_ROCKER", "rocker"), ("BOTTOM_ROCKER", "rocker"), ("BUTTON_INFO", "light")] {
        if of == "light" && (!can("has_leds") || can("proxy_fan_speed_connections")) {
            continue;
        }
        let keypad = of == "keypad";
        for e in state.iter(tag) {
            let text = |n: &str| e.child_text(n).map(str::trim).filter(|t| !t.is_empty());
            let Some(button) = text("BUTTON_ID").and_then(|t| t.parse().ok()) else { continue };
            let color = |n: &str| text(n).filter(|_| !keypad || can("has_leds") && can("leds_have_color")).map(|t| format!("#{t:0>6}"));
            let led = Led {
                id,
                of,
                button,
                led: text("LED_BEHAVIOR").and_then(|t| t.parse().ok()).filter(|_| of == "rocker" || keypad && can("has_leds") && can("led_behavior")),
                on: color("ON_COLOR"),
                off: color("OFF_COLOR"),
                locked: text("LOCK_COLORS").is_some_and(|t| t.eq_ignore_ascii_case("true")),
            };
            if led.led.is_some() || led.on.is_some() || led.off.is_some() {
                out.push(led);
            }
        }
    }
    out
}

/// The buttons of the device this item belongs to. One that cannot be read has none: a connection is not
/// refused because of its light.
async fn read(ctx: &Ctx, names: &Names<'_>, id: i64) -> Vec<Led> {
    let mut ids = names.group(id);
    ids.push(id);
    ids.push(names.driver_item(id));
    ids.sort_unstable();
    ids.dedup();
    let Ok(d) = ctx.director().await else { return Vec::new() };
    let mut out: Vec<Led> = Vec::new();
    for item in ids {
        let Some(r) = d.get_item(item).await.ok().and_then(|r| r.check().ok()) else { continue };
        for b in buttons(id, &r.root) {
            if !out.iter().any(|o| (o.of, o.button) == (b.of, b.button)) {
                out.push(b);
            }
        }
    }
    out
}

/// The buttons at both ends of a connection that is about to be made.
pub async fn before(ctx: &Ctx, names: &Names<'_>, class: &str, ends: [i64; 2]) -> Vec<Led> {
    if class != CLASS {
        return Vec::new();
    }
    let mut out = read(ctx, names, ends[0]).await;
    if ends[0] != ends[1] {
        out.extend(read(ctx, names, ends[1]).await);
    }
    out
}

impl Led {
    /// Whether a connection can change something here that has to come back: colors that came from
    /// another connection come back with that one.
    fn open(&self) -> bool {
        self.led.is_some_and(|l| l != 0) || !self.locked && (self.on.is_some() || self.off.is_some())
    }
    fn set(&self, field: &str, value: Value) -> Value {
        json!({ "area": "system", "op": "set_button", "args": { "id": self.id, "of": self.of, "button": self.button, "field": field, "value": value, "if_possible": true } })
    }
    /// The calls that make this button what it was. The behavior goes first: while the LED follows the
    /// connection its colors cannot be set.
    fn back(&self, only: impl Fn(&str) -> bool) -> Vec<Value> {
        let mut out = Vec::new();
        if let Some(l) = self.led.filter(|_| only("led")) {
            out.push(self.set("led", json!(l)));
        }
        for (field, color) in [("on_color", &self.on), ("off_color", &self.off)] {
            if let Some(c) = color.as_ref().filter(|_| !self.locked && only(field)) {
                out.push(self.set(field, json!(c)));
            }
        }
        // No call is known that unlocks them. On some keypads they stay locked also when the LED does what it did again, with the
        // same colors as before (4.3.0): whether they are is looked at last, and named.
        if !self.locked && (self.on.is_some() || self.off.is_some()) && only("colors_locked") {
            out.push(self.set("colors_locked", json!(false)));
        }
        out
    }
}

/// The calls that take several connections back, with the lamps of the buttons at the end: a connection that is made again
/// changes them once more. Each lamp once, as it was before the first of the changes. A lamp that cannot be put back stops
/// nothing (`if_possible`), and the answer to its call names it. The colors of a button that followed its connection before
/// too can be locked by the connection that comes back, so they are set before it as well, while the button may still take
/// them (`quiet`: nothing is said yet).
pub fn lamps_last(calls: Vec<Value>) -> Vec<Value> {
    let (lamps, mut out): (Vec<Value>, Vec<Value>) = calls.into_iter().partition(|c| c["op"] == "set_button" && c["args"]["if_possible"] == true);
    let key = |c: &Value| ["id", "of", "button", "field"].map(|k| c["args"][k].clone());
    // The list goes back in time, so the last word about a lamp is the oldest.
    let mut keep: Vec<Value> = Vec::new();
    for c in lamps.into_iter().rev() {
        if !keep.iter().any(|k| key(k) == key(&c)) {
            keep.push(c);
        }
    }
    keep.reverse();
    let button = |c: &Value| ["id", "of", "button"].map(|k| c["args"][k].clone());
    let early: Vec<Value> = keep
        .iter()
        .filter(|c| c["args"]["field"].as_str().is_some_and(|f| f.ends_with("_color")) && !keep.iter().any(|k| button(k) == button(c) && k["args"]["field"] == "led" && k["args"]["value"] != 0))
        .map(|c| { let mut c = c.clone(); c["args"]["quiet"] = json!(true); c })
        .collect();
    if let Some(at) = out.iter().position(|c| c["op"] == "connect") {
        out.splice(at..at, early);
    }
    out.extend(keep);
    out
}

fn changed(was: &[Led], now: &[Led]) -> Vec<Value> {
    was.iter()
        .filter_map(|w| Some((w, now.iter().find(|n| (n.id, n.of, n.button) == (w.id, w.of, w.button))?)))
        // The lock can come a moment after the rest, so any change is a reason to look at it.
        .flat_map(|(w, n)| w.back(|f| match f { "led" => w.led != n.led, "on_color" => w.on != n.on, "off_color" => w.off != n.off, _ => n.locked || (w.led, &w.on, &w.off) != (n.led, &n.on, &n.off) }))
        .collect()
}

/// What the new connection changed: the calls that put it right. The controller does it a moment after
/// the connection, so it is waited for as long as something can change.
pub async fn after(ctx: &Ctx, names: &Names<'_>, was: &[Led]) -> Vec<Value> {
    // Put a button back the way the System Design card does: the controller does not reliably say which
    // button it touched, so every button that a connection could change is read again and compared, and
    // whatever actually changed is set back. `changed` only speaks for a button that really changed, so
    // the buttons a connection left alone stay as they are.
    if !was.iter().any(|w| w.open()) {
        return Vec::new();
    }
    for attempt in 0..5 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        let mut now = Vec::new();
        for id in was.iter().map(|w| w.id).collect::<std::collections::BTreeSet<_>>() {
            now.extend(read(ctx, names, id).await);
        }
        let back = changed(was, &now);
        if !back.is_empty() {
            for id in was.iter().map(|w| w.id).collect::<std::collections::BTreeSet<_>>() {
                ctx.emit("system", "changed", json!({ "what": "button", "id": id }));
            }
            return back;
        }
    }
    Vec::new()
}

/// A connection that is taken away leaves the light as it is, but making it again changes it. So its way
/// back also says how the light of that button was, when it did not follow the connection.
pub async fn kept(ctx: &Ctx, names: &Names<'_>, class: &str, ends: [(i64, i64); 2]) -> Vec<Value> {
    if class != CLASS {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (device, binding) in ends {
        let Some(button) = of_button(binding) else { continue };
        for b in read(ctx, names, device).await.iter().filter(|b| b.of == "keypad" && b.button == button && b.open()) {
            out.extend(b.back(|_| true));
        }
    }
    out
}

/// A keypad button's points are the three numbers from 300 + 3 x its position.
fn of_button(binding: i64) -> Option<i64> {
    (300..400).contains(&binding).then(|| (binding - 300) / 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(button: i64, led: Option<i64>, on: &str, off: &str, locked: bool) -> Led {
        Led { id: 10, of: "keypad", button, led, on: Some(on.into()), off: Some(off.into()), locked }
    }

    /// The gap-E case: a Push/Release button (led 2) with its own colours is connected; the controller
    /// forces Follow Connection (led 0) and locks the light's colours. The way back must put led 2 and the
    /// red colours back — led first, so the colours can be set once it no longer follows the connection.
    #[test]
    fn a_connected_button_goes_back_to_what_it_had() {
        let was = [button(0, Some(2), "#ff0000", "#000000", false)];
        let now = [button(0, Some(0), "#0000ff", "#0000ff", true)];
        let back = changed(&was, &now);
        let fields: Vec<&str> = back.iter().map(|c| c["args"]["field"].as_str().unwrap()).collect();
        assert_eq!(fields, ["led", "on_color", "off_color", "colors_locked"], "led goes back before the colours, and the lock is looked at last");
        assert_eq!(back[0]["op"], json!("set_button"));
        assert_eq!(back[0]["args"]["value"], json!(2), "led behavior, not left at 0 (Follow Connection)");
        assert_eq!(back[1]["args"]["value"], json!("#ff0000"));
        // `after` must not skip this button: a connection can still change it.
        assert!(was[0].open());
    }

    #[test]
    fn what_the_item_says_it_cannot_do_counts_before_the_driver_file() {
        let item = |own: &str| Element::parse(&format!("<x><item><state><keypad><KEYPAD_BUTTON_INFO><BUTTON_ID>1</BUTTON_ID><LED_BEHAVIOR>2</LED_BEHAVIOR><ON_COLOR>ff</ON_COLOR></KEYPAD_BUTTON_INFO>{own}</keypad></state><devicedata><capabilities><has_leds>True</has_leds><led_behavior>True</led_behavior><leds_have_color>True</leds_have_color></capabilities></devicedata></item></x>")).unwrap();
        let seen = |own: &str| buttons(10, &item(own)).into_iter().map(|b| (b.led, b.on)).collect::<Vec<_>>();
        assert_eq!(seen(""), [(Some(2), Some("#0000ff".to_string()))]);
        assert_eq!(seen("<capabilities><leds_have_color>False</leds_have_color></capabilities>"), [(Some(2), None)]);
        assert!(seen("<capabilities><has_leds>False</has_leds></capabilities>").is_empty());
    }
    #[test]
    fn the_lamps_come_after_the_connections_and_each_once() {
        let set = |button: i64, value: &str| button_call(button, value);
        fn button_call(b: i64, v: &str) -> Value { button(b, None, v, "", false).set("on_color", json!(v)) }
        let c = |n: i64| json!({ "op": "connect", "args": { "device": n } });
        let early = |b: i64, v: &str| { let mut c = set(b, v); c["args"]["quiet"] = json!(true); c };
        assert_eq!(lamps_last(vec![c(1), set(0, "new"), c(2), set(0, "old"), set(1, "other")]), [early(0, "old"), early(1, "other"), c(1), c(2), set(0, "old"), set(1, "other")]);
        // One that gets a behavior of its own back takes its colors after that.
        let led = button(0, Some(2), "", "", false).set("led", json!(2));
        assert_eq!(lamps_last(vec![led.clone(), set(0, "old"), c(1)]), [c(1), led, set(0, "old")]);
        // One that a person asked for stays where it is.
        let own = json!({ "op": "set_button", "args": { "id": 10, "button": 0, "field": "led", "value": 2 } });
        assert_eq!(lamps_last(vec![own.clone(), c(1)]), [own, c(1)]);
    }

    /// A button already following its connection (led 0, colours locked) has nothing to put back: its
    /// colours return with the other connection, so `after` leaves it alone.
    #[test]
    fn a_button_already_following_its_connection_is_left_alone() {
        let w = button(1, Some(0), "#0000ff", "#0000ff", true);
        assert!(!w.open());
        assert!(changed(std::slice::from_ref(&w), std::slice::from_ref(&w)).is_empty());
    }
}
