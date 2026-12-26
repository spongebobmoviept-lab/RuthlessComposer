//! Runs the decoders over a saved `GetItems` reply of a real project.
//!
//! The file is not in the repo (it holds a real project). Point `C4_LAB_FIXTURES` at a
//! folder with `lab_items.xml` to run it; without that the test passes without doing anything.

use c4_area_agents::generic;
use c4_area_agents::scenes;
use c4_area_agents::state::{AgentItem, Names};
use c4_ctx::c4_core::xml::Element;

#[test]
fn every_agent_of_a_saved_project_decodes_without_leaking_secrets() {
    let Ok(dir) = std::env::var("C4_LAB_FIXTURES") else { return };
    let Ok(text) = std::fs::read_to_string(std::path::Path::new(&dir).join("lab_items.xml")) else { return };
    let root = Element::parse(&text).expect("the saved reply is XML");
    let names = Names::default();
    let mut agents = 0;
    let mut scenes_seen = 0;
    for item in root.iter("item").filter(|i| i.child_text("type").map(str::trim) == Some("9")) {
        let agent = AgentItem::from_element(item);
        let view = generic::view(&agent, &names);
        let out = serde_json::to_string(&view).unwrap();
        agents += 1;

        // Collect every secret the raw item holds and make sure none is in the output.
        let mut secrets: Vec<String> = Vec::new();
        if let Some(st) = &agent.state {
            for e in st.descendants() {
                if c4_area_agents::state::is_secret_name(&e.name) {
                    let t = e.text_content();
                    if t.trim().len() >= 4 {
                        secrets.push(t.trim().to_string());
                    }
                }
            }
        }
        for s in &secrets {
            assert!(!out.contains(s.as_str()), "agent {} leaks a stored secret", agent.name);
        }
        assert!(view["sections"].is_array());

        if agent.kind() == "lighting" {
            for s in agent.state.as_ref().unwrap().iter("AdvScene") {
                let v = scenes::scene_json(s, &names);
                assert!(v["scene_id"].as_i64().unwrap() >= 0);
                assert!(!v["name"].as_str().unwrap().is_empty());
                for m in v["members"].as_array().unwrap() {
                    assert!(!m["elements"].as_array().unwrap().is_empty());
                }
                scenes_seen += 1;
            }
        }
        eprintln!(
            "{:>7} {:<26} {:<9} sections {:>2} props {:>2} stored {:>2}",
            agent.id,
            agent.name,
            agent.kind(),
            view["sections"].as_array().unwrap().len(),
            view["properties"].as_array().unwrap().len(),
            view["stored"].as_array().unwrap().len()
        );
    }
    assert!(agents > 0, "no agents in the saved project");
    eprintln!("{agents} agents, {scenes_seen} scenes");
}
