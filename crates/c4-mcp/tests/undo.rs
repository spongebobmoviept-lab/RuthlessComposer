//! What Undo says about everything the program can write.
/// Everything that can write, against what Undo can say about it. Whoever adds an op or a tool says there whether it can be
/// taken back; nothing is left out, and nothing stands there that is no longer in the program.
#[test]
fn undo_has_an_answer_for_everything_that_writes() {
    let s = c4_mcp::Server::new(c4_ctx::Ctx::new(c4_ctx::CtxConfig::default()), c4_mcp::Options::default());
    let (mut unknown, mut there, mut warned) = (vec![], std::collections::HashSet::new(), 0);
    for set in s.program().sets() {
        for o in set.ops.iter() {
            there.insert((set.key, o.name));
            if o.write && c4_ctx::way(set.key, o.name).is_none() {
                unknown.push(format!("{}/{}", set.key, o.name));
            }
            if !o.write && c4_ctx::way(set.key, o.name).is_some() {
                unknown.push(format!("{}/{} only reads", set.key, o.name));
            }
            // The step is called by what was done, not by the warning in the help.
            let title = c4_ctx::title_of(Some(o), &serde_json::json!({ "id": 1 }), &serde_json::json!({ "name": "House Asleep" }));
            assert!(!title.contains("DESTROYS") && title.starts_with(|c: char| c.is_uppercase() || c.is_numeric()), "{}/{}: {title}", set.key, o.name);
            if o.summary.starts_with("DESTROYS") {
                warned += 1;
                assert!(title.starts_with("Deleted ") || title.starts_with("Removed ") || title.starts_with("Put "), "{}/{} has no title of its own: {title}", set.key, o.name);
            }
        }
    }
    assert!(warned > 5 && there.len() > 500, "{warned} {}", there.len());
    assert_eq!(unknown, [""; 0], "write down in c4-ctx/src/way.rs whether these can be undone");
    // Areas that are not in this build cannot be looked at.
    let areas: std::collections::HashSet<_> = there.iter().map(|(a, _)| *a).collect();
    let stale: Vec<_> = c4_ctx::ways().filter(|w| areas.contains(w.0) && !there.contains(w)).collect();
    assert_eq!(stale, [("", ""); 0], "these are no longer in the program");
}
