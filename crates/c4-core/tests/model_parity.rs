//! The Rust decoders (`program`, `agents`) against the Python engine's, on a made-up
//! project. The expected values come from `tests/gen_model_fixtures.py`.

use c4_core::xml::Element;
use c4_core::{agents, program};
use serde_json::Value;
use std::collections::HashMap;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/model_parity.json")).expect("fixture parses")
}

fn root(fx: &Value, key: &str) -> Element {
    Element::parse(fx[key].as_str().unwrap()).expect("xml parses")
}

#[test]
fn programming_renders_exactly_like_python() {
    let fx = fixture();
    let (code, items, vars) = (root(&fx, "code_xml"), root(&fx, "items_xml"), root(&fx, "variables_xml"));
    let names = program::Names::from_replies(&items, Some(&vars));
    let events = program::decode_events(&code, false);
    assert_eq!(events.len() as u64, fx["event_count"].as_u64().unwrap());
    let counts: Vec<u64> = events.iter().map(|e| e.step_count as u64).collect();
    let want: Vec<u64> = fx["step_counts"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert_eq!(counts, want);
    assert_eq!(program::render(&events, &names), fx["render"].as_str().unwrap());

    let all = program::decode_events(&code, true);
    assert_eq!(all.len() as u64, fx["event_count_all"].as_u64().unwrap());
    assert_eq!(program::render(&all, &program::Names::default()), fx["render_bare"].as_str().unwrap());
}

#[test]
fn name_maps_match_python() {
    let fx = fixture();
    let (items, vars) = (root(&fx, "items_xml"), root(&fx, "variables_xml"));
    let got = program::var_name_map(&vars);
    let want: HashMap<String, String> = fx["var_names"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
        .collect();
    assert_eq!(got, want);
    let mut got: Vec<(String, String, String)> = program::event_name_map(&items)
        .into_iter()
        .map(|((d, e), v)| (d, e, v))
        .collect();
    got.sort();
    let want: Vec<(String, String, String)> = fx["event_names"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r[0].as_str().unwrap().to_string(),
                r[1].as_str().unwrap().to_string(),
                r[2].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(got, want);
    // The declared events keep the ones without a description too.
    let declared = program::declared_events(&items);
    assert_eq!(declared.len(), 2);
    assert_eq!((declared[1].event_id.as_str(), declared[1].name.as_str()), ("5", "Released"));
}

#[test]
fn agents_decode_and_render_like_python() {
    let fx = fixture();
    let items = root(&fx, "items_xml");
    let got = agents::decode(&items);
    let names = program::device_name_map(&items);
    // The one intended difference: Rust has one model, so an OS 4 agent is shown with its
    // OS 4 kind where Python's classic renderer only says "Agent".
    let want = fx["agents_render"]
        .as_str()
        .unwrap()
        .replace("\u{2501} Agent: Routines", "\u{2501} Routines: Routines");
    assert_eq!(agents::render(&got, &names), want);

    let classic = fx["agents_classic"].as_array().unwrap();
    let os4 = fx["agents_os4"].as_array().unwrap();
    assert_eq!(got.len(), os4.len());
    for ((g, c), o) in got.iter().zip(classic).zip(os4) {
        assert_eq!(g["id"], o["id"]);
        // One model in Rust: the classic kind where Python's classic decoder knows the
        // agent, the OS 4 kind otherwise.
        let kind = if c["kind"] != "Agent" { &c["kind"] } else { &o["kind"] };
        assert_eq!(&g["kind"], kind, "agent {}", g["id"]);
        assert_eq!(g["config"], o["config"]);
        assert_eq!(g["store"], o["store"]);
        for key in ["agent_version", "routine_count", "routines", "opaque_values"] {
            if !o[key].is_null() {
                assert_eq!(g[key], o[key], "{key} of agent {}", g["id"]);
            }
        }
        if g["kind"] == "Agent" {
            assert_eq!(g.get("state_root").cloned().unwrap_or(Value::Null), o["state_root"]);
        }
    }
}

#[test]
fn stored_values_decode_like_python() {
    let fx = fixture();
    for row in fx["values"].as_array().unwrap() {
        let text = row[0].as_str().unwrap();
        assert_eq!(agents::decode_value(Some(text)), row[1], "value {text:?}");
    }
}
