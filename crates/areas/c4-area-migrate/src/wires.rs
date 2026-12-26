//! Which connection point of the new controller takes the place of which point of the old one.
//!
//! Points go into groups: the same type, class, direction and, for outputs, the same sort of plug. Within a group the
//! connected points of the old controller take the free points of the new one, in their order. A plug that is a serial
//! and an infrared port in one is used once (the vendor's wizard does not look at that, and loses one of the two).
use c4_ctx::Value;
use serde::{Deserialize, Serialize};

/// They belong to the controller itself: every controller has its own.
const OWN: &[&str] = &["DIGITAL_AUDIO_CLIENT", "DIGITAL_AUDIO_SERVER", "RF_INTERNET", "CONTROLLER", "UI_DEVICE"];

#[derive(Clone, Debug, PartialEq)]
pub struct End { pub device: i64, pub binding: i64, pub label: String, pub classes: Vec<String> }
#[derive(Clone, Debug, PartialEq)]
pub struct Point { pub device: i64, pub binding: i64, pub name: String, pub kind: i64, pub output: bool, pub internal: bool, pub classes: Vec<String>, pub bound: Vec<End>, /** Points with the same word here are one plug: only one of them can be used. */ pub shares: Vec<String> }

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum At { #[default] Old, /** The person does not want it. */ Left, New, /** It is on neither. */ Nowhere }
/// One connection that moves. `other` keeps its place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wire {
    pub key: String,
    pub old: (i64, i64), pub new: (i64, i64), pub other: (i64, i64),
    pub old_name: String, pub new_name: String, pub other_name: String,
    pub class: String,
    /// The controllers' side is the output.
    pub output: bool,
    pub at: At,
    #[serde(default)] pub said: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alone { pub old_name: String, pub other_name: String, pub class: String, pub why: String }

/// The points as the op `connections/bindings` tells them.
pub fn points(v: &Value) -> Vec<Point> {
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    v["points"].as_array().into_iter().flatten().map(|p| Point {
        device: p["device_id"].as_i64().unwrap_or(0), binding: p["binding_id"].as_i64().unwrap_or(0), name: s(&p["name"]),
        kind: p["type"].as_i64().unwrap_or(0), output: p["provider"] == true, internal: p["internal"] == true,
        classes: p["classes"].as_array().into_iter().flatten().map(|c| s(&c["class"])).collect(),
        shares: p["exclude"].as_array().into_iter().flatten().map(s).collect(),
        bound: p["bound"].as_array().into_iter().flatten().map(|b| End {
            device: b["device_id"].as_i64().unwrap_or(0), binding: b["binding_id"].as_i64().unwrap_or(0),
            label: { let mut l = vec![s(&b["room"]), s(&b["device_name"]), s(&b["name"])]; l.retain(|t| !t.is_empty()); l.dedup(); l.join(" > ") },
            classes: b["classes"].as_array().into_iter().flatten().map(s).collect(),
        }).collect(),
    }).collect()
}
/// What tells two outputs of one class apart: the plug, or the sort of sound. `kind`: the controller.
fn sort(p: &Point, class: &str, kind: &str) -> &'static str {
    if !p.output { return "" }
    let n = p.name.to_lowercase();
    match class {
        "IR_OUT" if n.contains("blaster") => "blaster",
        "RS_232" => match kind {
            "ea5" | "core5" if n.contains("db-9") => "db9",
            "ea1" | "ea3" | "ea5" | "core1" | "core3" | "core5" => "35mm",
            _ => "db9",
        },
        "AUDIO_VOLUME" | "AUDIO_SELECTION" if n.contains("digital") => "digital",
        "AUDIO_SELECTION" if n.contains("hdmi") => "hdmi",
        "AUDIO_VOLUME" | "AUDIO_SELECTION" => "analog",
        _ => "",
    }
}
fn counts(p: &Point) -> bool { !p.internal && !p.classes.iter().any(|c| OWN.contains(&c.as_str())) }

/// `from` and `to`: the points of both controllers and their kinds. What finds no place is told too.
pub fn matching(from: &[Point], from_kind: &str, to: &[Point], to_kind: &str) -> (Vec<Wire>, Vec<Alone>) {
    let ours: Vec<i64> = from.iter().chain(to).map(|p| p.device).collect();
    let (mut wires, mut alone) = (vec![], vec![]);
    let mut old: Vec<&Point> = from.iter().filter(|p| counts(p) && !p.bound.is_empty()).collect();
    let mut free: Vec<&Point> = to.iter().filter(|p| counts(p) && p.bound.is_empty()).collect();
    // One plug can be a serial port or an infrared one: whatever is in use blocks the other.
    let mut taken: Vec<&String> = to.iter().filter(|p| !p.bound.is_empty()).flat_map(|p| &p.shares).collect();
    old.sort_by_key(|p| (p.kind, p.binding));
    free.sort_by_key(|p| (p.kind, p.binding));
    for p in old {
        // The class it is connected with counts first.
        let mut classes: Vec<&String> = p.bound.iter().flat_map(|b| &b.classes).filter(|c| p.classes.contains(c)).collect();
        classes.extend(&p.classes);
        let place = classes.iter().find_map(|c| free.iter().position(|q| q.kind == p.kind && q.output == p.output && q.classes.contains(c) && !q.shares.iter().any(|x| taken.contains(&x)) && sort(q, c, to_kind) == sort(p, c, from_kind)));
        // No place is taken for a connection that does not move.
        let place = place.filter(|_| !p.bound.iter().all(|b| ours.contains(&b.device))).map(|i| free.remove(i));
        if let Some(q) = place { taken.extend(&q.shares) }
        for b in &p.bound {
            let class = b.classes.iter().chain(&p.classes).next().cloned().unwrap_or_default();
            let why = match place {
                _ if ours.contains(&b.device) => "It joins the two controllers, or the old one with itself.",
                None => "The new controller has no free connection of this sort.",
                Some(q) if !q.classes.contains(&class) => "The new controller has no connection of this sort.",
                Some(q) => {
                    wires.push(Wire {
                        key: format!("{}:{}>{}:{}", p.device, p.binding, b.device, b.binding),
                        old: (p.device, p.binding), new: (q.device, q.binding), other: (b.device, b.binding),
                        old_name: p.name.clone(), new_name: q.name.clone(), other_name: b.label.clone(), class, output: p.output, at: At::Old, said: String::new(),
                    });
                    continue;
                }
            };
            alone.push(Alone { old_name: p.name.clone(), other_name: b.label.clone(), class, why: why.into() });
        }
    }
    (wires, alone)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(device: i64, binding: i64, name: &str, kind: i64, output: bool, class: &str, to: &[(i64, i64)]) -> Point {
        Point { device, binding, name: name.into(), kind, output, internal: false, shares: vec![], classes: vec![class.into()], bound: to.iter().map(|t| End { device: t.0, binding: t.1, label: format!("Den > Thing {}", t.0), classes: vec![class.into()] }).collect() }
    }
    fn pairs(w: &[Wire]) -> Vec<(i64, i64)> { w.iter().map(|w| (w.old.1, w.new.1)).collect() }

    #[test]
    fn the_same_sort_of_plug_in_order_and_nothing_twice() {
        let old = [
            p(1, 13, "SERIAL 1", 1, true, "RS_232", &[(50, 1)]), p(1, 402, "IR OUT 3", 1, true, "IR_OUT", &[(51, 1)]), p(1, 406, "IR Blaster", 1, true, "IR_OUT", &[(52, 1)]),
            p(1, 400, "IR OUT 1", 1, true, "IR_OUT", &[]), p(1, 7300, "AUDIO OUT Volume", 7, true, "AUDIO_VOLUME", &[(60, 9), (61, 9)]), p(1, 7302, "DIGITAL AUDIO OUT Volume", 7, true, "AUDIO_VOLUME", &[(62, 9)]),
            p(1, 3000, "AUDIO IN", 6, false, "STEREO", &[(70, 4000)]), p(1, 4100, "Digital Audio", 6, true, "DIGITAL_AUDIO_SERVER", &[(71, 1)]), p(1, 200, "RELAY 1", 1, true, "RELAY", &[(2, 100)]),
        ];
        let new = [
            p(2, 13, "SERIAL 1 (DB-9)", 1, true, "RS_232", &[]), p(2, 15, "SERIAL 3", 1, true, "RS_232", &[]), p(2, 400, "IR OUT 1", 1, true, "IR_OUT", &[(80, 1)]), p(2, 401, "IR OUT 2", 1, true, "IR_OUT", &[]),
            p(2, 7300, "AUDIO OUT 1 Volume", 7, true, "AUDIO_VOLUME", &[]), p(2, 7303, "DIGITAL AUDIO OUT 1 Volume", 7, true, "AUDIO_VOLUME", &[]), p(2, 3000, "AUDIO IN", 6, false, "STEREO", &[]), p(2, 201, "RELAY 2", 1, true, "RELAY", &[]),
        ];
        let (w, a) = matching(&old, "ea3", &new, "core5");
        // Serial: the 3.5 mm plug and not the DB-9. Infrared: the port that is taken stays as it is.
        assert_eq!(pairs(&w), [(13, 15), (402, 401), (3000, 3000), (7300, 7300), (7300, 7300), (7302, 7303)]);
        assert_eq!(w[0].key, "1:13>50:1");
        assert!(!w[2].output && w[2].other == (70, 4000));
        assert_eq!(a.iter().map(|a| a.old_name.as_str()).collect::<Vec<_>>(), ["RELAY 1", "IR Blaster"]);
    }
    #[test]
    fn a_plug_that_is_serial_and_infrared_is_used_once() {
        let or = |mut x: Point, g: &str| { x.shares.push(g.into()); x };
        let old = [p(1, 400, "IR OUT 1", 1, true, "IR_OUT", &[(9, 1)]), p(1, 15, "SERIAL 3", 1, true, "RS_232", &[(8, 1)]), p(1, 401, "IR OUT 2", 1, true, "IR_OUT", &[(7, 1)])];
        let new = |busy: &[(i64, i64)]| [or(p(2, 15, "SERIAL 3", 1, true, "RS_232", &[]), "x"), or(p(2, 400, "IR OUT 1", 1, true, "IR_OUT", busy), "x"), p(2, 401, "IR OUT 2", 1, true, "IR_OUT", &[]), p(2, 402, "IR OUT 3", 1, true, "IR_OUT", &[])];
        assert_eq!(pairs(&matching(&old, "ea3", &new(&[]), "core5").0), [(15, 15), (400, 401), (401, 402)]);
        let (w, a) = matching(&old, "ea3", &new(&[(5, 1)]), "core5");
        assert_eq!((pairs(&w), a[0].old_name.as_str()), (vec![(400, 401), (401, 402)], "SERIAL 3"));
    }
    #[test]
    fn a_point_with_two_classes_is_used_once() {
        let two = |d, b, n: &str, to: &[(i64, i64)]| { let mut x = p(d, b, n, 6, true, "HDMI", to); x.classes.push("STEREO".into()); x };
        let (w, a) = matching(&[two(1, 1, "OUT 1", &[(9, 1)]), two(1, 2, "OUT 2", &[(9, 2)])], "ea3", &[two(2, 1, "OUT 1", &[]), p(2, 2, "OUT 2", 6, true, "HDMI", &[])], "ea5");
        assert_eq!((pairs(&w), a.len()), (vec![(1, 1), (2, 2)], 0));
    }
}
