//! The three buttons of a Halo under its screen. What stands on them, and which of the room's commands each one sends,
//! are properties of the Halo's driver (`Button 1 Name`, `Button 1 Room Action`, up to 3; the name has at most 9
//! letters). Read from Control4's own driver file: `control4-halo-remote.c4z`. The Halo Touch has no such buttons.

use crate::model::{self, Project};
use c4_ctx::c4_core::Element;
use c4_ctx::{json, AreaResult, Ctx, Value};
use std::collections::HashMap;

/// The hub of the Halos and the Halo Touch have files of their own, with other endings.
fn is_halo(file: &str) -> bool { file.eq_ignore_ascii_case("control4-halo-remote.c4z") }

/// The three buttons out of the settings a driver keeps. What was never changed is what the driver starts with.
fn buttons(state: &str) -> Vec<Value> {
    let mut has: HashMap<String, String> = HashMap::new();
    if let Ok(root) = Element::parse(state) {
        for p in root.iter("property") {
            if let Some(n) = p.child_text("name") { has.insert(n.trim().to_string(), p.child_text("value").unwrap_or("").trim().to_string()); }
        }
    }
    (1..=3).map(|i| {
        let name = has.get(&format!("Button {i} Name")).cloned().unwrap_or_default();
        let does = has.get(&format!("Button {i} Room Action")).filter(|v| !v.is_empty()).cloned().unwrap_or(format!("Custom {i}"));
        let key = match does.as_str() { "Custom 1" => json!("custom_1"), "Custom 2" => json!("custom_2"), "Custom 3" => json!("custom_3"), _ => Value::Null };
        json!({ "name": name, "key": key })
    }).collect()
}

/// `halos`: every Halo of the project with its room and its three buttons.
pub async fn halos(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let found: Vec<(i64, String)> = items.all().iter().filter(|n| n.driver_file.as_deref().is_some_and(is_halo)).map(|n| (n.id, n.name.clone())).collect();
    if found.is_empty() { return Ok(json!({ "remotes": [] })) }
    let ids: Vec<i64> = found.iter().map(|f| f.0).collect();
    let reply = ctx.director().await?.get_multiple_items(&ids, None).await?.check()?;
    let states = model::room_states(&reply.root, &ids);
    let project = Project::new(&items.tree);
    Ok(json!({ "remotes": found.iter().map(|(id, name)| {
        let room = project.room_of(*id);
        json!({ "id": id, "name": name, "room": room.map(|r| r.id), "room_name": room.map(|r| r.name.clone()), "buttons": buttons(states.get(id).map_or("", String::as_str)) })
    }).collect::<Vec<_>>() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_names_and_what_each_button_sends_come_from_the_driver() {
        let s = "<state><lua_gen_persisting><properties><property><name>Button 1 Name</name><value>Movie</value></property><property><name>Button 2 Name</name><value> </value></property><property><name>Button 1 Room Action</name><value>Custom 3</value></property><property><name>Button 3 Room Action</name><value>None</value></property></properties></lua_gen_persisting></state>";
        assert_eq!(buttons(s), [json!({ "name": "Movie", "key": "custom_3" }), json!({ "name": "", "key": "custom_2" }), json!({ "name": "", "key": null })]);
        assert_eq!(buttons("")[2], json!({ "name": "", "key": "custom_3" }));
        assert!(is_halo("control4-halo-remote.c4z") && !is_halo("control4-halo-remote-touch.c4z") && !is_halo("control4-halo-remote-hub.c4z"));
    }
}
