//! Agent and device setup commands: the editing half of the `SendToDevice` channel.
//!
//! Every shape here is one the Python engine sends (`build_from_template.py`,
//! `device_setup.py`, `c4director.py`) or one seen on the wire from Composer
//! (`coverage/wire-dictionary.json`). All of them travel as
//! `SendToDevice(iddevice, <devicecommand><command>CMD</command><params>..</params></devicecommand>)`
//! with every value a `STRING` param ([`crate::agent_command`]).
//!
//! What was learned the hard way and is built into these helpers:
//! - a scene edit always carries `SCENE_ID`; an `EDIT_SCENE` with only a `SCENE_XML` is
//!   accepted and changes nothing;
//! - `color_x` and `color_y` go in one request;
//! - set `color_mode` before a colour preset: changing the mode clears the preset;
//! - a setting is written with `UPDATE_PROPERTY` (`Name`, `Value`); a password setting
//!   reads back scrambled and must never be written back as read.
//!
//! The scene, timer, screen and property writes were proven by the Python engine on the
//! sealed 4.3.0 virtual Director. From this crate only the reads were run on the lab:
//! every write here is **untested live from this crate**. After any of them, read the scene
//! (or the item) back and compare.

use crate::director::Director;
use crate::error::Result;
use crate::payload::SCHEDULER_AGENT;
use crate::response::Response;

/// The scene id Advanced Lighting uses for "no scene" in `toggle_id` / `off_toggle_id`.
pub const NO_SCENE: i64 = 65535;

/// The three buttons of a scene, as `BUTTON_ID` counts them.
pub mod scene_button {
    #![allow(missing_docs)]
    pub const TOP: i64 = 0;
    pub const BOTTOM: i64 = 1;
    pub const TOGGLE: i64 = 2;
}

/// One change to an element of a scene member (one step of a light inside a scene).
/// Each variant is one `EDIT_ELEMENT` request, with the param names the agent reads.
/// Values are text **in the form `GET_SCENE` shows them** for the matching field
/// (`levelEnabled`, `level`, `colorX`, ...): the agent stores what it is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElementEdit {
    /// `level_enabled` (scene field `levelEnabled`): whether this step sets a level.
    LevelEnabled(String),
    /// `color_enabled` (`colorEnabled`): whether this step sets a colour.
    ColorEnabled(String),
    /// `level` (`level`).
    Level(String),
    /// `level_preset_id` (`levelPresetID`): a brightness preset of the light, `0` = none.
    /// With a preset, send [`ElementEdit::Level`] first and the preset after it; without
    /// one, the preset (`0`) first and the level after it.
    LevelPreset(String),
    /// `color_mode` (`colorMode`). Send before a colour preset: it clears the preset.
    ColorMode(String),
    /// `color_x` and `color_y` (`colorX`, `colorY`), always together.
    ColorXy(String, String),
    /// `color_preset_id` and `color_preset_origin` (`colorPresetID`, `colorPresetOrigin`),
    /// together.
    ColorPreset(String, String),
    /// `level_rate` (`levelRate`).
    LevelRate(String),
    /// `color_rate` (`colorRate`).
    ColorRate(String),
    /// `delay` (`delay`).
    Delay(String),
}

impl ElementEdit {
    /// The `(name, value)` params of this edit, as sent.
    pub fn params(&self) -> Vec<(&'static str, String)> {
        match self {
            ElementEdit::LevelEnabled(v) => vec![("level_enabled", v.clone())],
            ElementEdit::ColorEnabled(v) => vec![("color_enabled", v.clone())],
            ElementEdit::Level(v) => vec![("level", v.clone())],
            ElementEdit::LevelPreset(v) => vec![("level_preset_id", v.clone())],
            ElementEdit::ColorMode(v) => vec![("color_mode", v.clone())],
            ElementEdit::ColorXy(x, y) => vec![("color_x", x.clone()), ("color_y", y.clone())],
            ElementEdit::ColorPreset(id, origin) => {
                vec![("color_preset_id", id.clone()), ("color_preset_origin", origin.clone())]
            }
            ElementEdit::LevelRate(v) => vec![("level_rate", v.clone())],
            ElementEdit::ColorRate(v) => vec![("color_rate", v.clone())],
            ElementEdit::Delay(v) => vec![("delay", v.clone())],
        }
    }

    /// Every edit that makes a step equal to a scene `<element>` as `GET_SCENE` returns
    /// it, in the order that works (mode before preset, x with y, level and preset in the
    /// order the preset needs). Fields the element does not have are left out.
    pub fn all_from_element(e: &crate::xml::Element) -> Vec<ElementEdit> {
        let get = |n: &str| e.child(n).map(|c| c.text.clone());
        let mut out = Vec::new();
        if let Some(v) = get("levelEnabled") {
            out.push(ElementEdit::LevelEnabled(v));
        }
        if let Some(v) = get("colorEnabled") {
            out.push(ElementEdit::ColorEnabled(v));
        }
        let preset = get("levelPresetID");
        let has_preset = preset.as_deref().map(|p| !p.is_empty() && p != "0").unwrap_or(false);
        let level = get("level").map(ElementEdit::Level);
        let preset = preset.map(ElementEdit::LevelPreset);
        if has_preset {
            out.extend(level);
            out.extend(preset);
        } else {
            out.extend(preset);
            out.extend(level);
        }
        if let Some(v) = get("colorMode") {
            out.push(ElementEdit::ColorMode(v));
        }
        if let (Some(x), Some(y)) = (get("colorX"), get("colorY")) {
            out.push(ElementEdit::ColorXy(x, y));
        }
        let cp = get("colorPresetID");
        if cp.as_deref().map(|p| !p.is_empty() && p != "0").unwrap_or(false) {
            if let (Some(id), Some(origin)) = (cp, get("colorPresetOrigin")) {
                out.push(ElementEdit::ColorPreset(id, origin));
            }
        }
        if let Some(v) = get("levelRate") {
            out.push(ElementEdit::LevelRate(v));
        }
        if let Some(v) = get("colorRate") {
            out.push(ElementEdit::ColorRate(v));
        }
        if let Some(v) = get("delay") {
            out.push(ElementEdit::Delay(v));
        }
        out
    }
}

fn pairs<'a>(fixed: &'a [(&'a str, String)], extra: &'a [(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut v: Vec<(&str, &str)> = fixed.iter().map(|(k, v)| (*k, v.as_str())).collect();
    v.extend_from_slice(extra);
    v
}

impl Director {
    // ------------------------------------------------------------------ any device or agent

    /// A setup command to any device or agent (the same wire shape as
    /// [`Director::agent_request`]; this name is for devices). `params` are sent as
    /// `STRING` values in the order given.
    pub async fn device_request(&self, id_device: i64, command: &str, params: &[(&str, &str)]) -> Result<Response> {
        self.agent_request(id_device, command, params).await
    }

    /// Change one setting of a driver (a row of its Properties page): `UPDATE_PROPERTY`
    /// with `Name` and `Value`. Read the item back to confirm: a driver may refuse or
    /// change the value. Never send a password setting's read-back text: it is scrambled.
    /// **untested live from this crate**
    pub async fn update_property(&self, id_device: i64, name: &str, value: &str) -> Result<Response> {
        self.agent_request(id_device, "UPDATE_PROPERTY", &[("Name", name), ("Value", value)])
            .await
    }

    /// `GET_PROPERTIES_SYNC`: a driver's settings, answered in the reply (seen from
    /// Composer). **capture**
    pub async fn get_properties_sync(&self, id_device: i64) -> Result<Response> {
        self.agent_request(id_device, "GET_PROPERTIES_SYNC", &[]).await
    }

    /// `GET_COMMANDS`: the commands a device offers to programming (seen from Composer).
    /// **capture, not proven here**: on the lab (OS 3.4.2) a light proxy answered with an
    /// empty reply, so do not build on this until a reply with content has been seen. The
    /// commands a driver declares are in its file: [`crate::drivers`].
    pub async fn get_device_commands(&self, id_device: i64) -> Result<Response> {
        self.agent_request(id_device, "GET_COMMANDS", &[]).await
    }

    /// `GET_CONDITIONALS`: the conditions a device offers to programming.
    /// **capture, not proven here**: empty reply from a light proxy on the lab.
    pub async fn get_device_conditionals(&self, id_device: i64) -> Result<Response> {
        self.agent_request(id_device, "GET_CONDITIONALS", &[]).await
    }

    /// `GET_EVENTS`: the events a device offers to programming. **capture**; on the lab a
    /// light proxy answered `<events/>` (the shape is real, the list was empty).
    pub async fn get_device_events(&self, id_device: i64) -> Result<Response> {
        self.agent_request(id_device, "GET_EVENTS", &[]).await
    }

    /// `GET_AGENT_INFO` to an agent. **capture, not proven here**: the Scheduler agent on
    /// the lab answered with an empty reply.
    pub async fn get_agent_info(&self, id_agent: i64) -> Result<Response> {
        self.agent_request(id_agent, "GET_AGENT_INFO", &[]).await
    }

    // ------------------------------------------------------------------ scheduler

    /// `GET_ENTRY_OCCURRENCES`: when the Scheduler's entries fire between two dates
    /// (day, month, year each). **live (read)**: the lab answered with `<entries>`.
    pub async fn get_schedule_occurrences(&self, from: (u32, u32, i32), to: (u32, u32, i32)) -> Result<Response> {
        let v = [
            from.0.to_string(),
            from.1.to_string(),
            from.2.to_string(),
            to.0.to_string(),
            to.1.to_string(),
            to.2.to_string(),
        ];
        self.agent_request(
            SCHEDULER_AGENT,
            "GET_ENTRY_OCCURRENCES",
            &[
                ("FROM_DAY", &v[0]),
                ("FROM_MONTH", &v[1]),
                ("FROM_YEAR", &v[2]),
                ("TO_DAY", &v[3]),
                ("TO_MONTH", &v[4]),
                ("TO_YEAR", &v[5]),
            ],
        )
        .await
    }

    /// `GET_SUNRISE_SUNSET` for one date (params `day`, `month`, `year`). **live (read)**:
    /// the lab answered `<sunrise_sunset>` with `timezone`, `sunrise` and `sunset` (hour, min).
    pub async fn get_sunrise_sunset(&self, day: u32, month: u32, year: i32) -> Result<Response> {
        let (d, m, y) = (day.to_string(), month.to_string(), year.to_string());
        self.agent_request(
            SCHEDULER_AGENT,
            "GET_SUNRISE_SUNSET",
            &[("day", &d), ("month", &m), ("year", &y)],
        )
        .await
    }

    // ------------------------------------------------------------------ Advanced Lighting scenes

    /// `NEW_SCENE` (param `name`): create a scene. Returns the reply and the new scene id
    /// (the first `scene_id` in the reply). The agent gives the lowest free number.
    /// **untested live from this crate**
    pub async fn new_scene(&self, id_agent: i64, name: &str) -> Result<(Response, Option<i64>)> {
        let r = self.agent_request(id_agent, "NEW_SCENE", &[("name", name)]).await?;
        let id = r.root.find_i64(".//scene_id");
        Ok((r, id))
    }

    /// `EDIT_SCENE` with `SCENE_ID` and any of the scene-level fields, one request:
    /// `RENAME`, `TRACK_MODE`, `HOLD_RATE_UP`, `HOLD_RATE_DOWN`, `TOGGLE_ID`,
    /// `OFF_TOGGLE_ID`, or `ACTIVE_COLOR` / `INACTIVE_COLOR` together with `BUTTON_ID`.
    /// **untested live from this crate**
    pub async fn scene_set(&self, id_agent: i64, scene_id: i64, fields: &[(&str, &str)]) -> Result<Response> {
        let fixed = [("SCENE_ID", scene_id.to_string())];
        self.agent_request(id_agent, "EDIT_SCENE", &pairs(&fixed, fields)).await
    }

    /// Rename a scene (`EDIT_SCENE` with `RENAME`). **untested live from this crate**
    pub async fn rename_scene(&self, id_agent: i64, scene_id: i64, name: &str) -> Result<Response> {
        self.scene_set(id_agent, scene_id, &[("RENAME", name)]).await
    }

    /// The LED colour of one of a scene's buttons ([`scene_button`]) while the scene is
    /// active or inactive. `color` is the six-digit hex string the scene stores.
    /// **untested live from this crate**
    pub async fn scene_button_color(
        &self,
        id_agent: i64,
        scene_id: i64,
        button: i64,
        active: bool,
        color: &str,
    ) -> Result<Response> {
        let key = if active { "ACTIVE_COLOR" } else { "INACTIVE_COLOR" };
        self.scene_set(id_agent, scene_id, &[(key, color), ("BUTTON_ID", &button.to_string())])
            .await
    }

    /// `DELETE_SCENE`. Removes the scene for good. **untested live from this crate**
    pub async fn delete_scene(&self, id_agent: i64, scene_id: i64) -> Result<Response> {
        self.agent_request(id_agent, "DELETE_SCENE", &[("SCENE_ID", &scene_id.to_string())])
            .await
    }

    /// `ADD_MEMBERS`: put lights into a scene. The `members` param is a run of
    /// `<MEMBER_ID>id</MEMBER_ID>`. A light the agent does not accept is simply not
    /// there afterwards: read the scene back. **untested live from this crate**
    pub async fn scene_add_members(&self, id_agent: i64, scene_id: i64, device_ids: &[i64]) -> Result<Response> {
        let members: String = device_ids
            .iter()
            .map(|id| format!("<MEMBER_ID>{id}</MEMBER_ID>"))
            .collect();
        self.agent_request(
            id_agent,
            "ADD_MEMBERS",
            &[("SCENE_ID", &scene_id.to_string()), ("members", &members)],
        )
        .await
    }

    /// `EDIT_MEMBER`: member-level fields of one light in a scene, one request: `flash`,
    /// `track_level_tracking`, `track_level`, `track_color_tracking`, `ignore_ramp`, or
    /// `track_color_x` + `track_color_y` + `track_color_mode` together.
    /// **untested live from this crate**
    pub async fn scene_edit_member(
        &self,
        id_agent: i64,
        scene_id: i64,
        member_id: i64,
        fields: &[(&str, &str)],
    ) -> Result<Response> {
        let fixed = [("SCENE_ID", scene_id.to_string()), ("MEMBER_ID", member_id.to_string())];
        self.agent_request(id_agent, "EDIT_MEMBER", &pairs(&fixed, fields)).await
    }

    /// `ADD_ELEMENT`: add one more step to a light inside a scene (it is added at the
    /// end). **untested live from this crate**
    pub async fn scene_add_element(&self, id_agent: i64, scene_id: i64, member_id: i64) -> Result<Response> {
        let fixed = [("SCENE_ID", scene_id.to_string()), ("MEMBER_ID", member_id.to_string())];
        self.agent_request(id_agent, "ADD_ELEMENT", &pairs(&fixed, &[])).await
    }

    /// `DELETE_ELEMENT`: remove step `element_id` (0-based) of a light inside a scene.
    /// **untested live from this crate**
    pub async fn scene_delete_element(
        &self,
        id_agent: i64,
        scene_id: i64,
        member_id: i64,
        element_id: i64,
    ) -> Result<Response> {
        let fixed = [
            ("SCENE_ID", scene_id.to_string()),
            ("MEMBER_ID", member_id.to_string()),
            ("ELEMENT_ID", element_id.to_string()),
        ];
        self.agent_request(id_agent, "DELETE_ELEMENT", &pairs(&fixed, &[])).await
    }

    /// `EDIT_ELEMENT`: one change to step `element_id` (0-based) of a light inside a
    /// scene. **untested live from this crate**
    pub async fn scene_edit_element(
        &self,
        id_agent: i64,
        scene_id: i64,
        member_id: i64,
        element_id: i64,
        edit: &ElementEdit,
    ) -> Result<Response> {
        let mut fixed = vec![
            ("SCENE_ID", scene_id.to_string()),
            ("MEMBER_ID", member_id.to_string()),
            ("ELEMENT_ID", element_id.to_string()),
        ];
        fixed.extend(edit.params());
        self.agent_request(id_agent, "EDIT_ELEMENT", &pairs(&fixed, &[])).await
    }

    /// `LOCK_SCENE_LOADS` (param `lock_loads`, the value as the scene stores it).
    /// **untested live from this crate**
    pub async fn scene_lock_loads(&self, id_agent: i64, scene_id: i64, lock_loads: &str) -> Result<Response> {
        self.agent_request(
            id_agent,
            "LOCK_SCENE_LOADS",
            &[("SCENE_ID", &scene_id.to_string()), ("lock_loads", lock_loads)],
        )
        .await
    }

    // ------------------------------------------------------------------ Timer agent

    /// The Timer agent's timers (`GetTimers` to the agent): `<timer id name timeval
    /// repeating>` rows. Different from the Director method [`Director::get_timers`].
    /// **live (read)**: the lab's Timer agent answered with its `<timer>` rows.
    pub async fn agent_timers(&self, id_agent: i64) -> Result<Response> {
        self.agent_request(id_agent, "GetTimers", &[]).await
    }

    /// `AddTimer` to the Timer agent (`name`, `timeval`, `repeating`, the values as the
    /// agent stores them). **untested live from this crate**
    pub async fn agent_add_timer(&self, id_agent: i64, name: &str, timeval: &str, repeating: &str) -> Result<Response> {
        self.agent_request(
            id_agent,
            "AddTimer",
            &[("name", name), ("timeval", timeval), ("repeating", repeating)],
        )
        .await
    }

    // ------------------------------------------------------------------ Custom Buttons agent

    /// `GET_ALL_SCREENS` to the Custom Buttons agent: `<screen>` rows. **capture**
    pub async fn custom_button_screens(&self, id_agent: i64) -> Result<Response> {
        self.agent_request(id_agent, "GET_ALL_SCREENS", &[]).await
    }

    /// `GET_ROOM_SCREENS` (param `ROOM_ID`) to the Custom Buttons agent. **capture**
    pub async fn custom_button_room_screens(&self, id_agent: i64, room_id: i64) -> Result<Response> {
        self.agent_request(id_agent, "GET_ROOM_SCREENS", &[("ROOM_ID", &room_id.to_string())])
            .await
    }

    /// `ADD_SCREEN` (param `SCREEN_XML`, a `<screen>` element) to the Custom Buttons
    /// agent. **untested live from this crate**
    pub async fn custom_button_add_screen(&self, id_agent: i64, screen_xml: &str) -> Result<Response> {
        self.agent_request(id_agent, "ADD_SCREEN", &[("SCREEN_XML", screen_xml)])
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xml::Element;

    #[test]
    fn element_edits_carry_the_names_the_agent_reads() {
        assert_eq!(ElementEdit::LevelEnabled("True".into()).params(), vec![("level_enabled", "True".to_string())]);
        assert_eq!(
            ElementEdit::ColorXy("0.31".into(), "0.33".into()).params(),
            vec![("color_x", "0.31".to_string()), ("color_y", "0.33".to_string())]
        );
    }

    #[test]
    fn edits_from_an_element_come_in_the_order_that_works() {
        let e = Element::parse(
            "<element><levelEnabled>True</levelEnabled><level>60</level><levelPresetID>0</levelPresetID>\
             <colorEnabled>True</colorEnabled><colorMode>1</colorMode><colorX>0.3</colorX><colorY>0.4</colorY>\
             <colorPresetID>7</colorPresetID><colorPresetOrigin>2</colorPresetOrigin><levelRate>500</levelRate>\
             <delay>0</delay></element>",
        )
        .unwrap();
        let names: Vec<&str> = ElementEdit::all_from_element(&e)
            .iter()
            .flat_map(|x| x.params().into_iter().map(|(k, _)| k))
            .collect();
        assert_eq!(
            names,
            [
                "level_enabled",
                "color_enabled",
                "level_preset_id",
                "level",
                "color_mode",
                "color_x",
                "color_y",
                "color_preset_id",
                "color_preset_origin",
                "level_rate",
                "delay"
            ]
        );
        // With a level preset the level goes first.
        let e = Element::parse("<element><level>60</level><levelPresetID>3</levelPresetID></element>").unwrap();
        let names: Vec<&str> = ElementEdit::all_from_element(&e)
            .iter()
            .flat_map(|x| x.params().into_iter().map(|(k, _)| k))
            .collect();
        assert_eq!(names, ["level", "level_preset_id"]);
    }
}
