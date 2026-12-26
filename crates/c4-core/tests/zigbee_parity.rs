//! The Zigbee protobuf decoder against the Python engine: generated messages of every
//! type in the schema must decode to the same JSON (`tests/gen_zigbee_fixtures.py`).

use c4_core::zigbee;
use serde_json::Value;

fn unhex(h: &str) -> Vec<u8> {
    (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect()
}

/// JSON equality where 1 and 1.0 are the same number (Python prints a float32 it read
/// as a float; both sides agree on the value).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

#[test]
fn every_schema_type_decodes_like_python() {
    let fx: Value = serde_json::from_str(include_str!("fixtures/zigbee_parity.json")).unwrap();
    let cases = fx["cases"].as_array().unwrap();
    assert!(cases.len() > 600, "{}", cases.len());
    let mut types = std::collections::BTreeSet::new();
    for c in cases {
        let t = c["type"].as_str().unwrap();
        let got = zigbee::decode(t, &unhex(c["hex"].as_str().unwrap())).unwrap_or_else(|e| panic!("{t}: {e}"));
        assert!(same(&got, &c["want"]), "{t}\n got  {got}\n want {}", c["want"]);
        types.insert(t);
    }
    assert_eq!(types.len(), 215, "every message type of the schema");
    for a in fx["any"].as_array().unwrap() {
        let (name, got) = zigbee::decode_any(&unhex(a["hex"].as_str().unwrap())).unwrap();
        assert_eq!(name, a["type"].as_str().unwrap());
        assert!(same(&got, &a["want"]), "{name}");
    }
}
