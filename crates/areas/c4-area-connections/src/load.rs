//! What a light panel can carry. The modules of a lighting panel and the lights on them say in
//! `binding_info` how many watts they take and how many are left on their circuit
//! (`<driver_info>`, read on a sealed 4.3.0 controller, 2026-12-23).
//!
//! The module itself refuses a light it cannot carry, and then says nothing: the Director answers
//! success and the light is not connected. Seen there for a light of 0 W, for more watts than the
//! circuit has left and for an arc-fault light on a circuit without it. So the same is worked out
//! here first, and the dealer is told what to do about it.

use c4_ctx::c4_core::{unescape, Element};
use c4_ctx::{json, Value};

use crate::model::Point;

/// The panel part of one connection point: a channel of a module, or the light on it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Load {
    pub watts: i64,
    /// Of a channel: which circuit of the module, and what that circuit has left.
    pub circuit: Option<i64>,
    pub available: Option<i64>,
    pub dimming_module: bool,
    pub available_dimming: Option<i64>,
    pub dimmable: bool,
    pub arc_fault: bool,
}

/// The connection types whose watts count. A 0-10 V output only gives a signal.
fn counts(p: &Point) -> bool {
    p.classes.iter().any(|c| matches!(c.class.as_str(), "PANEL_DIM_LIGHT" | "PANEL_NONDIM_LIGHT" | "PANEL_0-10V_ON/OFF"))
}

/// A channel of a panel module. It carries one light: with a second one the module lets go of
/// the first without a word.
pub fn channel(p: &Point) -> bool {
    p.provider && counts(p) && of(p).is_some_and(|l| l.circuit.is_some())
}

/// What a point says about its load, when it is a point of a lighting panel.
pub fn of(p: &Point) -> Option<Load> {
    if !p.classes.iter().any(|c| c.class.starts_with("PANEL_")) {
        return None;
    }
    let raw = p.info.as_ref()?.as_str()?;
    let root = Element::parse(raw).or_else(|_| Element::parse(&unescape(raw))).ok()?;
    let text = |k: &str| root.child_text(k).map(str::trim).filter(|t| !t.is_empty());
    let number = |k: &str| text(k).and_then(|t| t.parse::<i64>().ok());
    let yes = |k: &str| text(k).is_some_and(crate::model::truthy);
    Some(Load {
        watts: number("watts")?,
        circuit: number("circuit"),
        available: number("available_watts"),
        dimming_module: yes("dimming_module"),
        available_dimming: number("available_dimming_watts"),
        dimmable: yes("dimmable"),
        arc_fault: yes("arc_fault"),
    })
}

/// For the screen. A 0-10 V output has no watts to show.
pub fn json_of(p: &Point) -> Value {
    match of(p).filter(|_| counts(p)) {
        None => Value::Null,
        Some(l) => json!({
            "watts": l.watts, "circuit": l.circuit, "available": l.available,
            "available_dimming": l.available_dimming.filter(|_| l.dimming_module),
            "dimming_module": l.circuit.map(|_| l.dimming_module), "arc_fault": l.arc_fault,
        }),
    }
}

/// Why this channel cannot carry this light, in words that say what to do; `None` when it can.
/// `back` is what comes free on the circuit by the change itself: the light that is replaced, and
/// this light when it is on the same circuit already.
pub fn refusal(light: &Point, channel: &Point, back: i64) -> Option<String> {
    if !counts(light) {
        return None;
    }
    let (l, c) = (of(light)?, of(channel)?);
    let circuit = c.circuit?;
    if l.watts == 0 {
        return Some("This light has 0 W, and the module refuses that. Type its Watts, then connect it again.".into());
    }
    let left = c.available? + back;
    if l.watts > left {
        return Some(format!("Circuit {circuit} has {left} W left, and this light needs {} W. Choose a channel on another circuit, or another module.", l.watts));
    }
    if l.arc_fault && !c.arc_fault {
        return Some(format!("This light needs an arc-fault breaker, and circuit {circuit} has none. Choose a channel with Arc Fault, or turn off Arc-fault breaker on the light in System Design."));
    }
    if c.dimming_module && c.arc_fault && c.dimmable {
        let left = c.available_dimming? + back;
        if l.watts > left {
            return Some(format!("Circuit {circuit} has {left} W left for dimming, and this light needs {} W. Choose a channel on another circuit, or another module.", l.watts));
        }
    }
    None
}

/// [`refusal`] for a real pair: with what comes free when the light moves within its circuit, or
/// when the one that is on the channel makes room. `siblings` are the points of the channel's module.
pub fn verdict<'a>(light: &Point, on: &Point, siblings: impl IntoIterator<Item = &'a Point>) -> Option<String> {
    if !channel(on) {
        return None;
    }
    let circuit = |p: &Point| of(p).and_then(|l| l.circuit);
    let watts = |p: &Point| of(p).map_or(0, |l| l.watts);
    let here = circuit(on);
    let replaced = if on.bound.is_empty() { 0 } else { watts(on) };
    let moved = siblings.into_iter().any(|s| {
        s.device_id == on.device_id && circuit(s) == here && light.is_bound_to(s.device_id, s.binding_id)
    });
    refusal(light, on, replaced + if moved { watts(light) } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(provider: bool, info: &str) -> Point {
        let xml = format!("<bindings><binding><type>1</type><name>P</name><deviceid>1</deviceid><bindingid>1</bindingid><provider>{provider}</provider><isbound>0</isbound><bindingclasses><bindingclass><class>PANEL_DIM_LIGHT</class></bindingclass></bindingclasses><binding_info>{}</binding_info></binding></bindings>", c4_ctx::c4_core::esc(info));
        crate::model::points(&Element::parse(&xml).unwrap(), None).remove(0)
    }
    fn module(left: i64, arc: bool) -> Point {
        point(true, &format!("<driver_info><watts>0</watts><channel>1</channel><circuit>2</circuit><num_circuits>4</num_circuits><available_watts>{left}</available_watts><dimming_module>True</dimming_module><available_dimming_watts>300</available_dimming_watts><dimmable>True</dimmable><arc_fault>{arc}</arc_fault></driver_info>"))
    }
    fn light(watts: i64, arc: bool) -> Point {
        point(false, &format!("<driver_info><watts>{watts}</watts><dimmable>True</dimmable><arc_fault>{arc}</arc_fault></driver_info>"))
    }

    #[test]
    fn a_circuit_carries_what_it_has_left_and_no_more() {
        assert_eq!(refusal(&light(500, false), &module(500, false), 0), None);
        assert!(refusal(&light(501, false), &module(500, false), 0).unwrap().contains("Circuit 2 has 500 W left, and this light needs 501 W"));
        assert_eq!(refusal(&light(501, false), &module(500, false), 100), None, "what is replaced comes free");
        assert!(refusal(&light(0, false), &module(500, false), 0).unwrap().contains("0 W"));
    }
    #[test]
    fn an_arc_fault_light_needs_an_arc_fault_circuit() {
        assert!(refusal(&light(50, true), &module(500, false), 0).unwrap().contains("arc-fault"));
        assert_eq!(refusal(&light(50, true), &module(500, true), 0), None);
        assert!(refusal(&light(400, true), &module(500, true), 0).unwrap().contains("300 W left for dimming"));
    }
    #[test]
    fn only_a_module_is_a_channel() {
        assert!(channel(&module(1, false)) && !channel(&light(1, false)));
    }
}
