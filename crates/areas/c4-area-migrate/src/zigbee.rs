//! The Zigbee mesh of a controller: is there one, can it be moved by a command, and did it move.
//!
//! `MoveMesh` with `id_old_coordinator` and `id_new_coordinator` (the driver items of the controllers) was tried on a
//! sealed 4.3.0 Director: each of the two alone changes its answer, so the names are right. **A mesh that really moves
//! was never seen by us**: a sealed controller has no radio. The answer is `result="1"` also when it refuses; the reason
//! stands in the text. The newer Zigbee 3 service takes its command another way, which this program does not have.
use crate::ask;
use c4_core::{Element, Event, Param};
use c4_ctx::{json, Ctx, Value};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::time::{sleep, timeout_at, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mesh { /** The controller did not say. */ #[default] Unknown, None, /** `MoveMesh` moves it. */ Classic, /** Run by the Zigbee 3 service. */ Three }

/// What the two controllers say (`tools/zigbee`), by their driver items.
fn answers<'a>(v: &'a Value, id: i64, command: &str) -> Option<&'a Value> {
    v["controllers"].as_array()?.iter().find(|c| c["id"] == id)?["zigbee"].as_array()?.iter().find(|r| r["command"] == command && r["answered"] == true)
}
fn mesh_of(v: &Value, id: i64) -> Mesh {
    let is = |command: &str| answers(v, id, command).and_then(|r| r["value"].as_str()).map(|t| t.trim().to_ascii_lowercase());
    let mqtt = answers(v, id, "GET_ZIGBEE3_CAPABLE").and_then(|r| r["raw"].as_str()).is_some_and(|r| r.contains("mqtt=\"true\""));
    let server = is("GET_ZSERVER_USER_STATE_EX").unwrap_or_default();
    match is("GET_ZAP_IS_COORDINATOR_EX").as_deref() {
        Some("1" | "true") if mqtt => Mesh::Three,
        Some("1" | "true") => Mesh::Classic,
        // The newer service may keep its state to itself.
        Some("0" | "false") if !mqtt && server == "not running" => Mesh::None,
        _ => Mesh::Unknown,
    }
}
pub async fn mesh(ctx: &Ctx, id: i64) -> Mesh { ask(ctx, "tools", "zigbee", json!({})).await.map(|v| mesh_of(&v, id)).unwrap_or_default() }
pub async fn leads(ctx: &Ctx, id: i64) -> bool { matches!(mesh(ctx, id).await, Mesh::Classic | Mesh::Three) }

fn pan_in(e: &Element) -> Option<String> {
    if let Some(p) = e.iter("panid_").next() { return Some(p.text.trim().to_string()).filter(|p| !p.is_empty() && p != "0") }
    let t = e.text.trim();
    if t.starts_with('<') { pan_in(&Element::parse(&format!("<a>{t}</a>")).ok()?) } else { None }
}
fn pan_told(ev: &Event, id: i64) -> Option<String> {
    if ev.name != "OnZigbeeMeshChanged" { return None }
    let mine = ev.param("id").or_else(|| ev.param("iddevice")).is_some_and(|p| p.text.trim() == id.to_string());
    if mine { pan_in(&ev.root) } else { None }
}
/// The number of the mesh a controller leads, when it tells. It is the same mesh only as long as the number stays.
pub async fn pan(ctx: &Ctx, id: i64) -> Option<String> {
    let mut rx = ctx.events();
    ctx.call("GetZigbeeMeshInfo", &[Param::number("iddevice", id)]).await.ok()?;
    let end = Instant::now() + Duration::from_secs(6);
    while let Ok(got) = timeout_at(end, rx.recv()).await {
        match got {
            Ok(ev) => if let Some(p) = pan_told(&ev, id) { return Some(p) },
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
            Err(_) => return None,
        }
    }
    None
}

/// Move the mesh and see that it did. `Err`: why not, and whether the command went out without a clear end.
pub async fn go(ctx: &Ctx, from: i64, to: i64) -> Result<String, String> {
    let was = pan(ctx, from).await;
    let r = ctx.call("MoveMesh", &[Param::number("id_old_coordinator", from), Param::number("id_new_coordinator", to)]).await.map_err(|e| e.message)?;
    let said = r.root.text.trim().to_string();
    if !said.is_empty() { return Err(format!("The controller refused to move the Zigbee network. It says: \"{said}\" Nothing was moved.")) }
    let end = Instant::now() + Duration::from_secs(120);
    loop {
        if leads(ctx, to).await && !leads(ctx, from).await {
            let now = pan(ctx, to).await;
            return match (was, now) {
                (Some(a), Some(b)) if a == b => Ok(format!("The Zigbee network moved. It is the same one (PAN {b}).")),
                (Some(a), Some(b)) => Err(format!("The new controller leads another Zigbee network now (PAN {b}, it was {a}). The devices do not follow it by themselves.")),
                _ => Ok("The new controller leads the Zigbee network now. Whether it is the same network could not be read: try some Zigbee devices.".into()),
            };
        }
        if Instant::now() > end { return Err("The controller took the command, but after two minutes the new one does not lead the Zigbee network. Look at it in Tools > Zigbee before you try again.".into()) }
        sleep(Duration::from_secs(5)).await;
    }
}
/// What a person does where this program cannot.
pub fn by_hand(old: &str, new: &str) -> String {
    format!("Move the Zigbee network with Composer Pro: connect to the main controller, open Tools > Controller Migration Wizard, choose {old} as source and {new} as target, and tick only the Zigbee mesh. Leave both controllers plugged in until it says it is done. Then try some Zigbee devices: a device that stays offline has to be identified again.")
}

pub fn told(m: Mesh) -> &'static str { match m { Mesh::Unknown => "unknown", Mesh::None => "none", Mesh::Classic => "classic", Mesh::Three => "zigbee3" } }

#[cfg(test)]
mod tests {
    use super::*;
    fn v(coordinator: &str, mqtt: bool, server: &str) -> Value {
        json!({ "controllers": [{ "id": 7, "zigbee": [
            { "command": "GET_ZIGBEE3_CAPABLE", "answered": true, "raw": format!("<capable mqtt=\"{mqtt}\">1</capable>"), "value": "1" },
            { "command": "GET_ZAP_IS_COORDINATOR_EX", "answered": true, "raw": "", "value": coordinator },
            { "command": "GET_ZSERVER_USER_STATE_EX", "answered": true, "raw": "", "value": server } ] }] })
    }
    #[test]
    fn which_mesh_a_controller_leads() {
        assert_eq!(mesh_of(&v("1", false, "Running"), 7), Mesh::Classic);
        assert_eq!(mesh_of(&v("1", true, "Running"), 7), Mesh::Three);
        assert_eq!(mesh_of(&v("0", false, "Not Running"), 7), Mesh::None);
        // It is not told as "none" where it may only be silent.
        assert_eq!(mesh_of(&v("0", true, "Not Running"), 7), Mesh::Unknown);
        assert_eq!((mesh_of(&v("1", true, ""), 8), mesh_of(&json!({}), 7)), (Mesh::Unknown, Mesh::Unknown));
    }
    #[test]
    fn the_number_of_the_mesh_is_found_in_both_forms() {
        let e = |t: &str| Element::parse(t).unwrap();
        assert_eq!(pan_in(&e("<c4soap><param name=\"mesh\"><mesh_info><panid_>4660</panid_></mesh_info></param></c4soap>")).as_deref(), Some("4660"));
        assert_eq!(pan_in(&e("<param>&lt;mesh_info&gt;&lt;panid_&gt;4660&lt;/panid_&gt;&lt;/mesh_info&gt;</param>")).as_deref(), Some("4660"));
        assert_eq!(pan_in(&e("<c4soap><param name=\"mesh\"/></c4soap>")), None);
    }
}
