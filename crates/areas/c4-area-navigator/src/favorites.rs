//! What the app and the touch screens show first in a room: the favorites people picked there.
//!
//! The Identity agent keeps them for each user and each room, and answers `GET_LOCATION` {USERNAME, LOCATION_ID} with
//! them (read on a real EA-1). Seen there: entries with `id`, `menu`, `path` (`/v1/rooms/31/watch`), and `title` and
//! `type` that can both be empty. Around these the form of the answer is not written down anywhere, so they are looked for
//! wherever they stand, and an answer that has paths and no such entry is called unknown, not empty.
//!
//! One favorite cannot be set from here: no program was ever seen doing it. The whole groups are the UI Configuration
//! agent's (`agents/favorites`).
use crate::model::Project;
use crate::need_room;
use c4_ctx::c4_core::{item_type, Element};
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};

/// The user all screens share while nobody else signed in to them.
const HOUSE: &str = "primaryuser";

/// The experiences by the word in a path, with Composer's label.
const EXPERIENCES: &[(&str, &str)] = &[
    ("watch", "Watch"), ("listen", "Listen"), ("lights", "Lighting"), ("lighting", "Lighting"), ("shades", "Shades"), ("comfort", "Comfort"), ("security", "Security"), ("cameras", "Cameras"),
    ("intercom", "Intercom"), ("wakeup", "Wake"), ("goodnight", "Sleep"), ("history", "History"), ("services", "Guest Services"), ("custom_buttons", "Custom Buttons"),
];

struct Fav { title: String, path: String, kind: String }

/// Every entry with a path, whether its fields are attributes, elements, or JSON inside a text.
fn entries(root: &Element) -> Vec<Fav> {
    let mut out: Vec<Fav> = Vec::new();
    let mut add = |f: Fav| if !f.path.trim().is_empty() && !out.iter().any(|o| o.path == f.path && o.title == f.title) { out.push(f) };
    for e in root.descendants() {
        let field = |k: &str| e.attr(k).or_else(|| e.child_text(k)).unwrap_or("").trim().to_string();
        add(Fav { title: field("title"), path: field("path"), kind: field("type") });
        let inside = Some(e.text.trim()).filter(|t| t.starts_with(['[', '{'])).and_then(|t| serde_json::from_str::<Value>(t).ok());
        if let Some(v) = inside {
            json_entries(&v, &mut add)
        }
    }
    out
}
fn json_entries(v: &Value, add: &mut impl FnMut(Fav)) {
    match v {
        Value::Array(a) => a.iter().for_each(|v| json_entries(v, add)),
        Value::Object(o) => {
            let field = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
            if o.contains_key("path") { add(Fav { title: field("title"), path: field("path"), kind: field("type") }) }
            o.values().filter(|v| v.is_array() || v.is_object()).for_each(|v| json_entries(v, add));
        }
        _ => {}
    }
}
/// What a person calls it: its own title, the experience, or the name of the item its path ends in.
fn name(f: &Fav, project: &Project) -> String {
    if !f.title.is_empty() { return f.title.clone() }
    let last = f.path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    if let Some(x) = EXPERIENCES.iter().find(|x| x.0.eq_ignore_ascii_case(last)) { return x.1.into() }
    if let Some(n) = last.parse().ok().and_then(|id| project.item(id)) { return n.name.clone() }
    f.path.clone()
}
/// The answer for the room. `None`: it says something about paths, in a form nobody has seen.
fn told(root: &Element, project: &Project) -> Option<Vec<Value>> {
    let all = entries(root);
    if all.is_empty() && root.descendants().any(|e| e.text.contains("/rooms/")) { return None }
    Some(all.iter().map(|f| json!({ "name": name(f, project), "path": f.path, "type": f.kind })).collect())
}

pub async fn favorites(ctx: &Ctx, room: i64, user: Option<&str>) -> AreaResult {
    let items = ctx.items().await?;
    let project = Project::new(&items.tree);
    let node = need_room(&project, room)?;
    let user = user.map(str::trim).filter(|u| !u.is_empty()).unwrap_or(HOUSE);
    let agent = items.of_type(item_type::AGENT).into_iter().find(|n| n.driver_file.as_deref().unwrap_or("").contains("agent_identity")).map(|n| n.id);
    let agent = agent.ok_or_else(|| AreaError::unsupported("This project has no Identity agent, which keeps the favorites. Controllers with OS 3 or newer have it."))?;
    let r = ctx.director().await?.agent_request(agent, "GET_LOCATION", &[("USERNAME", user), ("LOCATION_ID", &room.to_string())]).await?.check()?;
    let list = told(&r.root, &project);
    Ok(json!({ "room": room, "room_name": node.name, "user": user, "known": list.is_some(), "favorites": list.unwrap_or_default() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::fixture;

    #[test]
    fn favorites_are_found_and_named_whatever_stands_around_them() {
        let (_, tree, _) = fixture();
        let p = Project::new(&tree);
        let names = |xml: &str| told(&Element::parse(xml).unwrap(), &p).map(|l| l.iter().map(|f| f["name"].as_str().unwrap().to_string()).collect::<Vec<_>>());
        // The entry that was read on the EA-1, as attributes, as elements and as JSON.
        assert_eq!(names(r#"<r><favorites><favorite id="0" menu="watch" path="/v1/rooms/31/watch" title="" type=""/></favorites></r>"#).unwrap(), ["Watch"]);
        assert_eq!(names("<r><favorite><id>0</id><menu>lights</menu><path>/v1/rooms/31/lights</path><title/><type/></favorite></r>").unwrap(), ["Lighting"]);
        assert_eq!(names(r#"<r><location>[{"id":0,"menu":"watch","path":"/v1/rooms/31/Comfort","title":"","type":""},{"path":"/v1/rooms/31/watch/33","title":"","type":"device"},{"path":"/v1/x","title":"Movie Night","type":"scene"}]</location></r>"#).unwrap(), ["Comfort", "Player", "Movie Night"]);
        // Nobody picked anything there.
        assert_eq!(names("<r><location/></r>").unwrap(), Vec::<String>::new());
        // Something is there, and it cannot be read: that is not "none".
        assert!(names("<r><location>watch=/v1/rooms/31/watch</location></r>").is_none());
    }
}
