//! What goes along when something of an agent is deleted.
//!
//! The controller then takes every line about it out of all scripts, an If with everything inside, and
//! empties the scripts on its own events. Seen on 4.3.0 with a scene, timer, macro, schedule,
//! announcement, push message, media scene, wake-up and guest service. An email is the exception: a line that sends one
//! holds a copy of the whole email, stays, and goes on sending it.

use crate::state::{agent_item, Names};
use c4_ctx::c4_core::decode;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaResult, Args, Ctx, Value};

/// A line belongs to the thing its command names as owner; that is what the controller goes by.
fn is_about(item: &Element, agent: i64, id: i64, email: bool) -> bool {
    if item.child_text("device").and_then(|t| t.trim().parse::<i64>().ok()) != Some(agent) { return false }
    let Some(c) = item.child("cmdcond") else { return false };
    if email {
        let x = c.inner_xml().replace("&lt;", "<").replace("&gt;", ">");
        return x.contains(&format!("<templateid>{id}</templateid>"));
    }
    c.children.iter().any(|e| e.attr("owneridtype") == Some("agent") && e.attr("owneriditem").and_then(|v| v.trim().parse::<i64>().ok()) == Some(id))
}
/// The values a line sends: `(name, value)`.
fn values(item: &Element) -> Vec<(String, String)> {
    item.child("cmdcond").into_iter().flat_map(|c| c.iter("param")).map(|p| (p.child_text("name").unwrap_or("").trim().to_string(), p.find_text("value/static").or_else(|| p.child_text("value")).unwrap_or("").trim().to_string())).collect()
}
/// What a line is about when the controller does not write an owner into it: a Color preset, a Daylight program, a group or
/// an event of the intercom.
enum Quiet { /** Named in the lines of lights: `.._PRESET_ID` with `.._PRESET_ORIGIN` 2, the Color agent. */ Color, /** In a line of the agent itself: a value of this name, the number or the name of the thing. */ Named(&'static str) }
fn quiet(base: &str) -> Option<Quiet> {
    Some(match base { b if b.contains("agent_color") => Quiet::Color, b if b.contains("agent_daylight") => Quiet::Named("program"), b if b.contains("videointercom") => Quiet::Named("group"), _ => return None })
}
impl Quiet {
    fn is_in(&self, item: &Element, agent: i64, id: i64, name: &str) -> bool {
        let all = values(item);
        match self {
            Quiet::Color => all.iter().any(|(k, v)| k.strip_suffix("_ID").is_some_and(|of| v.parse() == Ok(id) && all.iter().any(|(o, w)| o.strip_suffix("_ORIGIN") == Some(of) && w == "2"))),
            Quiet::Named(word) => {
                if item.child_text("device").and_then(|t| t.trim().parse::<i64>().ok()) != Some(agent) { return false }
                all.iter().any(|(k, v)| k.to_ascii_lowercase().contains(word) && v.parse() == Ok(id) || !name.is_empty() && v == name)
            }
        }
    }
}
/// Whether an event of the agent is one of this thing's own (F8).
fn is_own(base: &str, event: i64, id: i64) -> bool {
    match base {
        b if b.contains("adv_lighting") => event / 5 == id,
        b if b.contains("announcements") => event == id || event == id + 50_000,
        // Asked for or run, and canceled or put to sleep.
        b if b.contains("wakeup") || b.contains("agent_services") => event == id || event == id + 10_000,
        b if b.contains("audioscenes") => [0, 1000, 2000].contains(&(event - id)),
        b if b.contains("agent_timer") => event >= 100_000 && event % 100_000 == id,
        b if b.contains("macros") || b.contains("scheduler") => event == id,
        // Two for each button of the screen: pressed and released.
        b if b.contains("custombuttons") => event / 100 == id,
        _ => false,
    }
}
fn walk<'a>(item: &'a Element, out: &mut Vec<&'a Element>) {
    for list in ["subitems", "expression"] { for c in item.child(list).into_iter().flat_map(|s| s.children_named("codeitem")) { out.push(c); walk(c, out); } }
}
fn count(root: &Element) -> usize { let mut v = Vec::new(); for c in root.children_named("codeitem") { walk(c, &mut v) } v.len() }

/// The events of an agent that have a script.
pub(crate) async fn scripts_of(ctx: &Ctx, agent: i64) -> AreaResult<Vec<i64>> {
    let code = ctx.director().await?.get_code_items().await?.check()?;
    let n = |e: &Element, t: &str| e.child_text(t).and_then(|t| t.trim().parse::<i64>().ok());
    Ok(code.root.iter("event").filter(|e| n(e, "deviceid") == Some(agent) && count(e) > 0).filter_map(|e| n(e, "eventid")).collect())
}

/// Empties the scripts on some events of an agent, line by line.
pub(crate) async fn empty(ctx: &Ctx, agent: i64, which: impl Fn(i64) -> bool) -> AreaResult<()> {
    let d = ctx.director().await?;
    let code = d.get_code_items().await?.check()?;
    let n = |e: &Element, t: &str| e.child_text(t).and_then(|t| t.trim().parse::<i64>().ok());
    for e in code.root.iter("event").filter(|e| n(e, "deviceid") == Some(agent)) {
        let Some(event) = n(e, "eventid").filter(|e| which(*e)) else { continue };
        for line in e.children_named("codeitem").filter_map(|c| c.child("subitems")).flat_map(|s| s.children_named("codeitem")).filter_map(|c| n(c, "id")) { d.remove_code_item(agent, event, line).await?.check()?; }
    }
    Ok(())
}

/// `uses`: the script lines about one scene, timer, announcement and so on, its own scripts, and the
/// buttons that are wired to a scene.
pub async fn uses(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = args.i64("agent")?;
    let base = agent_item(ctx, agent).await?.driver.clone();
    let name = args.opt_str("name")?.unwrap_or("").trim().to_string();
    // An event of the communication server is known by its name; its number is the one of its script.
    let server = base.contains("videointercom") && !args.has("id");
    let id = if server { crate::intercom::event_number(ctx, agent, &name).await? } else { args.i64("id")? };
    let about = quiet(&base);
    let names = Names::load(ctx).await?;
    let on = |device: i64| if device == crate::variables::VARIABLES_DEVICE { "Variables".to_string() } else { names.label(device) };
    let email = base.contains("emailnotification");
    // Switched on and switched off are events of the room of a wake-up.
    let room = if base.contains("wakeup") { crate::wake::room_of(ctx, agent, id).await? } else { None };
    let d = ctx.director().await?;
    let code = d.get_code_items().await?.check()?;
    let (mut lines, mut own) = (Vec::new(), Vec::new());
    for e in code.root.iter("event") {
        let n = |t: &str| e.child_text(t).and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
        let (device, event) = (n("deviceid"), n("eventid"));
        if device == agent && (is_own(&base, event, id) || server && event == id || room.is_some_and(|r| event == r + 60_000 || event == r + 70_000)) && count(e) > 0 { own.push(json!({ "device": device, "event": event, "steps": count(e) })) }
        let mut all = Vec::new();
        for c in e.children_named("codeitem") { walk(c, &mut all) }
        for c in all.into_iter().filter(|c| match &about { Some(q) if !server => q.is_in(c, agent, id, &name), Some(_) => is_server_event(c, agent, id, &name), None => is_about(c, agent, id, email) }) {
            lines.push(json!({ "device": device, "event": event, "on": on(device), "step": c.child_text("id").and_then(|t| t.trim().parse::<i64>().ok()), "text": c.child_text("display").unwrap_or("").trim() }));
        }
    }
    let (mut wires, mut toggle_of): (Vec<Value>, Vec<Value>) = Default::default();
    if base.contains("adv_lighting") {
        // Composer keeps the number of the scene in the line and puts the name there when it shows it.
        let scene = if lines.is_empty() { None } else { crate::scenes::read_scene_element(ctx, agent, id).await.ok() };
        if let Some(name) = scene.as_ref().and_then(|s| s.child_text("name")) {
            for l in &mut lines { l["text"] = json!(l["text"].as_str().unwrap_or("").replace(&format!("SCENE_ID={id}\""), &format!("{name}\""))) }
        }
        wires = wired(ctx, agent, id, &names).await?;
        // Other scenes that run this one on a second press: they lose their toggle scene with it.
        if let Ok(all) = crate::scenes::list(ctx).await {
            toggle_of = all["scenes"].as_array().into_iter().flatten().filter(|s| s["toggle_id"] == id && s["scene_id"] != id).map(|s| json!({ "scene_id": s["scene_id"], "name": s["name"] })).collect();
        }
    }
    // The scenes that show a light in this color.
    let scenes: Vec<Value> = if matches!(about, Some(Quiet::Color)) { crate::scenes::with_preset(ctx, id).await.unwrap_or_default() } else { vec![] };
    Ok(json!({ "agent": agent, "id": id, "lines": lines, "own_scripts": own, "wires": wires, "toggle_of": toggle_of, "scenes": scenes, "lines_stay": email, "lines_unsure": about.is_some() }))
}
fn is_server_event(item: &Element, agent: i64, id: i64, name: &str) -> bool {
    if item.child_text("device").and_then(|t| t.trim().parse::<i64>().ok()) != Some(agent) || !item.child("cmdcond").is_some_and(|c| c.iter("command").any(|c| c.text_content().trim() == "SEND_REMOTE_EVENT")) { return false }
    values(item).iter().any(|(k, v)| k == "id" && v.parse() == Ok(id) || k == "name" && v == name)
}
/// The buttons at the three connections every scene has on the agent: top, bottom and toggle.
async fn wired(ctx: &Ctx, agent: i64, id: i64, names: &Names) -> AreaResult<Vec<Value>> {
    let r = ctx.director().await?.get_bindings_by_device(agent).await?.check()?;
    let mut wires = Vec::new();
    for b in decode::bindings(&r.root).iter().filter(|b| (3 * id + 1..=3 * id + 3).contains(&b.binding_id)) {
        let press = ["Top", "Bottom", "Toggle"][(b.binding_id - 3 * id - 1) as usize];
        for o in &b.bound { wires.push(json!({ "press": press, "device": o.device_id, "name": names.label(o.device_id), "button": o.name, "binding": b.binding_id })) }
    }
    Ok(wires)
}
/// `scene_buttons`: the keypad buttons that are connected to a scene, and whether each presses its top, bottom or toggle.
pub async fn buttons(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("scene_id")?;
    let agent = crate::state::find_agent(ctx, "lighting").await?;
    let names = Names::load(ctx).await?;
    Ok(json!({ "scene_id": id, "buttons": wired(ctx, agent, id, &names).await? }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_belongs_to_its_owner() {
        let line = |x: &str| Element::parse(x).unwrap();
        let scene = line(r#"<codeitem><id>3</id><device>3</device><type>1</type><cmdcond><devicecommand owneridtype="agent" owneriditem="2"><command>ACTIVATE_SCENE</command></devicecommand></cmdcond></codeitem>"#);
        assert!(is_about(&scene, 3, 2, false) && !is_about(&scene, 3, 1, false) && !is_about(&scene, 4, 2, false));
        let mail = line(r#"<codeitem><id>1</id><device>100113</device><type>1</type><cmdcond><devicecommand owneridtype="agent" owneriditem="1"><command>SEND_EMAIL</command><params><param><name>EMAIL_XML</name><value type="XML"><static><template><templateid>4</templateid></template></static></value></param></params></devicecommand></cmdcond></codeitem>"#);
        assert!(is_about(&mail, 100113, 4, true) && !is_about(&mail, 100113, 1, true));
        assert!(is_own("control4_agent_timer", 300_001, 1) && !is_own("control4_agent_timer", 1, 1) && is_own("control4_agent_adv_lighting", 14, 2) && !is_own("control4_agent_backup", 1, 1));
        assert!(is_own("control4_agent_services", 10_002, 2) && !is_own("control4_agent_services", 10_002, 1));
        assert!(is_own("control4_agent_custombuttons", 31_204, 312) && !is_own("control4_agent_custombuttons", 31_304, 312));
    }
    #[test]
    fn a_preset_a_program_and_a_server_event_are_found_by_their_values() {
        let line = |device: i64, command: &str, of: &[(&str, &str)]| Element::parse(&format!("<codeitem><id>1</id><device>{device}</device><cmdcond><devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>{command}</command><params>{}</params></devicecommand></cmdcond></codeitem>", of.iter().map(|(k, v)| format!("<param><name>{k}</name><value type=\"INTEGER\"><static>{v}</static></value></param>")).collect::<String>())).unwrap();
        let color = quiet("control4_agent_color.c4z").unwrap();
        let hue = |id: &str, origin: &str| line(31, "SET_COLOR_TARGET", &[("LIGHT_COLOR_TARGET_PRESET_ID", id), ("LIGHT_COLOR_TARGET_PRESET_ORIGIN", origin), ("RATE", "5")]);
        assert!(color.is_in(&hue("5", "2"), 14, 5, "") && !color.is_in(&hue("5", "1"), 14, 5, ""), "a preset of the light itself has the same number");
        assert!(!color.is_in(&hue("6", "2"), 14, 5, ""));
        let day = quiet("control4_agent_daylight.c4z").unwrap();
        assert!(day.is_in(&line(14, "Start", &[("Program", "3")]), 14, 3, "Living") && day.is_in(&line(14, "Start", &[("Which", "Living")]), 14, 3, "Living"));
        assert!(!day.is_in(&line(14, "Start", &[("Level", "3")]), 14, 3, "Living") && !day.is_in(&line(15, "Start", &[("Program", "3")]), 14, 3, "Living"));
        let sent = line(81, "SEND_REMOTE_EVENT", &[("id", "500001"), ("name", "Gate")]);
        assert!(is_server_event(&sent, 81, 500_001, "Gate") && !is_server_event(&sent, 81, 500_002, "Door"));
    }
    #[test]
    fn nested_lines_are_counted() {
        let e = Element::parse("<event><codeitem><id>0</id><subitems><codeitem><id>1</id><subitems><codeitem><id>2</id></codeitem></subitems><expression><codeitem><id>3</id></codeitem></expression></codeitem></subitems></codeitem></event>").unwrap();
        assert_eq!(count(&e), 3);
    }
}
