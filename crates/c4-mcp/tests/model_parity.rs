//! The readable programming must be the same text the Python engine prints.
//!
//! Needs the three lab fixtures (`lab_code.xml`, `lab_items.xml`, `lab_vars.xml`; they hold
//! a real project and are kept outside the repo) and the Python engine:
//!
//! ```bash
//! C4_LAB_FIXTURES=<folder> C4_ENGINE_DIR=<repo>/engine cargo test -p c4-mcp --test model_parity -- --ignored
//! ```

use c4_ctx::c4_core::{decode, Element};
use c4_mcp::model::{decode_events, render, var_name_map, Names};
use std::path::PathBuf;
use std::process::Command;

const PYTHON: &str = r#"
import sys, xml.etree.ElementTree as ET
sys.path.insert(0, sys.argv[1])
import program_model as pm
from c4director import items_to_json
d = sys.argv[2]
events = pm.decode_events(ET.parse(d + "/lab_code.xml").getroot())
names = {str(i["id"]): i["name"] for i in items_to_json(ET.parse(d + "/lab_items.xml").getroot()) if i.get("id") is not None and i.get("name")}
varnames = pm._var_name_map(ET.parse(d + "/lab_vars.xml").getroot())
sys.stdout.write(pm.render(events, names, varnames))
"#;

#[test]
#[ignore = "needs C4_LAB_FIXTURES and C4_ENGINE_DIR"]
fn programming_text_matches_the_python_engine() {
    let fixtures = PathBuf::from(std::env::var("C4_LAB_FIXTURES").expect("set C4_LAB_FIXTURES"));
    let engine = std::env::var("C4_ENGINE_DIR").expect("set C4_ENGINE_DIR");
    let read = |n: &str| Element::parse(&std::fs::read_to_string(fixtures.join(n)).unwrap()).unwrap();
    let (code, items, vars) = (read("lab_code.xml"), read("lab_items.xml"), read("lab_vars.xml"));

    let events = decode_events(&code, false);
    let names = Names {
        items: decode::items_flat(&items)
            .into_iter()
            .filter(|i| !i.name.is_empty())
            .map(|i| (i.id, i.name))
            .collect(),
        variables: var_name_map(&vars),
        events: Default::default(),
    };
    let ours = render(&events, &names);

    let out = Command::new("python3")
        .args(["-I", "-c", PYTHON, &engine, fixtures.to_str().unwrap()])
        .output()
        .expect("python3 runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let theirs = String::from_utf8(out.stdout).unwrap();

    assert!(events.len() > 10, "the fixture holds a real project");
    for (i, (a, b)) in ours.lines().zip(theirs.lines()).enumerate() {
        assert_eq!(a, b, "line {} differs", i + 1);
    }
    assert_eq!(ours.lines().count(), theirs.lines().count());
    assert_eq!(ours, theirs);
}
