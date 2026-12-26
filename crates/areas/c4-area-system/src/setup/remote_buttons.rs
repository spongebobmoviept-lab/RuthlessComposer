//! Composer's Programmable Remote Buttons of an IR device: which code of the device the colored and the
//! free buttons of a remote send. The driver keeps for each of them whether it does nothing, sends a code
//! or runs a macro (`A_ProgramInfo` and the others), and takes all of it in one command.
//!
//! A macro that Composer chose is shown and kept, but not offered: under which of its two names the driver
//! wants one has not been seen.

use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Ctx, Value};

use super::Kind::{Listed, Text};
use super::{f, stored, until, worded, Field};
use crate::write::back;
use crate::{model, KEY};

const COMMAND: &str = "ASSIGN_BUTTON_PROGRAMMING";
const GROUP: &str = "Programmable Remote Buttons";
/// The buttons as the driver calls them.
const BUTTONS: [&str; 9] = ["A", "B", "C", "D", "Star", "Pound", "Custom1", "Custom2", "Custom3"];

const fn code(tag: &'static str, label: &'static str) -> Field {
    f(tag, label, GROUP, COMMAND, "ExecuteCode", Listed("remote_codes"))
}
const fn help(tag: &'static str, label: &'static str, needs: &'static str) -> Field {
    f(tag, label, GROUP, COMMAND, "HelpString", Text).needs(needs).help("What the remote shows for this button")
}
pub(super) const FIELDS: &[Field] = &[
    code("remote_buttons/A", "Red Button"),
    help("A_ProgramInfo/HelpString", "Red Help Text", "remote_buttons/A!=0"),
    code("remote_buttons/B", "Green Button"),
    help("B_ProgramInfo/HelpString", "Green Help Text", "remote_buttons/B!=0"),
    code("remote_buttons/C", "Yellow Button"),
    help("C_ProgramInfo/HelpString", "Yellow Help Text", "remote_buttons/C!=0"),
    code("remote_buttons/D", "Blue Button"),
    help("D_ProgramInfo/HelpString", "Blue Help Text", "remote_buttons/D!=0"),
    code("remote_buttons/Star", "* Button"),
    help("Star_ProgramInfo/HelpString", "* Help Text", "remote_buttons/Star!=0"),
    code("remote_buttons/Pound", "# Button"),
    help("Pound_ProgramInfo/HelpString", "# Help Text", "remote_buttons/Pound!=0"),
    code("remote_buttons/Custom1", "Custom 1 Button"),
    help("Custom1_ProgramInfo/HelpString", "Custom 1 Help Text", "remote_buttons/Custom1!=0"),
    code("remote_buttons/Custom2", "Custom 2 Button"),
    help("Custom2_ProgramInfo/HelpString", "Custom 2 Help Text", "remote_buttons/Custom2!=0"),
    code("remote_buttons/Custom3", "Custom 3 Button"),
    help("Custom3_ProgramInfo/HelpString", "Custom 3 Help Text", "remote_buttons/Custom3!=0"),
];

/// The codes of the device, by number and name.
fn codes(item: &Element) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = item
        .find("devicedata/config")
        .into_iter()
        .flat_map(|c| c.iter("ircode"))
        .filter_map(|c| Some((c.child_text("id")?.trim().to_string(), c.child_text("name")?.trim().to_string())))
        .filter(|(id, name)| id.parse::<i64>().is_ok_and(|n| n > 0) && !name.is_empty())
        .collect();
    all.sort_by_key(|c| c.1.to_lowercase());
    all.dedup();
    all
}
/// What a button does, as one value: `0` nothing, the number of a code, or `macro NAME`.
fn does(state: &Element, button: &str) -> Option<String> {
    let get = |tag: &str| stored(state, &format!("{button}_ProgramInfo/{tag}"));
    Some(match get("ProgrammingStatus")?.as_str() {
        "CODE" => get("ExecuteCode")?,
        "MACRO" => format!("macro {}", get("ExecuteMacro").unwrap_or_default()),
        _ => "0".into(),
    })
}
/// Beside the stored state: what each button does, and what there is to choose from. Only for a device
/// that has both.
pub(super) fn beside(item: &Element, more: &mut Vec<Element>) {
    let Some(state) = model::state_of(item) else { return };
    let codes = codes(item);
    if codes.is_empty() || does(&state, BUTTONS[0]).is_none() {
        return;
    }
    let mut now = Element::new("remote_buttons");
    now.children = BUTTONS.iter().filter_map(|b| Some(worded(b, &does(&state, b)?))).collect();
    let mut list = Element::new("remote_codes");
    list.children = std::iter::once(("0".to_string(), "None".to_string()))
        .chain(codes)
        .map(|(id, name)| {
            let mut e = Element::new("code");
            e.children = vec![worded("id", &id), worded("name", &name)];
            e
        })
        .collect();
    more.extend([now, list]);
}

/// One button gets another code, or another help text. The driver takes both in one command.
pub(super) async fn set(ctx: &Ctx, (id, target): (i64, i64), key: &str, tag: &str, item: &Element, text: &str) -> AreaResult {
    let button = tag.strip_prefix("remote_buttons/").or_else(|| tag.strip_suffix("_ProgramInfo/HelpString")).unwrap_or_default();
    let state = model::state_of(item).unwrap_or_default();
    let (was, words) = (does(&state, button).unwrap_or_default(), stored(&state, &format!("{button}_ProgramInfo/HelpString")).unwrap_or_default());
    let (to, help) = if tag.ends_with("/HelpString") { (was.clone(), text.to_string()) } else { (text.to_string(), words.clone()) };
    let name = format!("{button}_ProgramInfo");
    let mut send = vec![("ButtonName", name.as_str())];
    let known = codes(item);
    if to == "0" {
        send.push(("ProgrammingStatus", "NONE"));
    } else if let Some(m) = to.strip_prefix("macro ") {
        send.extend([("ProgrammingStatus", "MACRO"), ("ExecuteMacro", m), ("HelpString", help.as_str())]);
    } else {
        let code = known.iter().find(|c| c.0 == to).ok_or_else(|| AreaError::bad_request("This device has no such code."))?;
        send.extend([("ProgrammingStatus", "CODE"), ("ExecuteCode", code.0.as_str()), ("ExecuteCodeString", code.1.as_str()), ("HelpString", help.as_str())]);
    }
    crate::director(ctx).await?.agent_request(target, COMMAND, &send).await?.check()?;
    let is = |s: &Element| does(s, button).as_deref() == Some(to.as_str()) && (to == "0" || stored(s, &format!("{name}/HelpString")).unwrap_or_default() == help);
    if !until(ctx, target, |i| model::state_of(i).is_some_and(|s| is(&s))).await? {
        return Err(AreaError::not_confirmed("The controller accepted the change but the button still does what it did."));
    }
    ctx.invalidate("system:");
    ctx.emit(KEY, "changed", json!({ "what": "setup", "id": id }));
    // Without a code the driver keeps no help text either: the way back brings both.
    let key_of = |t: String| format!("remote_buttons.{t}");
    let mut undo = back("set_setup", json!({ "id": id, "key": key_of(format!("remote_buttons/{button}")), "value": was }));
    if let Some(steps) = undo.as_array_mut().filter(|_| was != "0" && help_goes(&to, &words) || tag.ends_with("/HelpString")) {
        let words = back("set_setup", json!({ "id": id, "key": key_of(format!("{name}/HelpString")), "value": words }));
        if tag.ends_with("/HelpString") {
            steps.clear();
        }
        steps.extend(words.as_array().cloned().unwrap_or_default());
    }
    Ok(json!({ "id": id, "key": key, "value": text, "before": if tag.ends_with("/HelpString") { Value::from(words) } else { Value::from(was) }, "undo": undo }))
}
fn help_goes(to: &str, words: &str) -> bool {
    to == "0" && !words.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_is_one_value_and_a_device_without_codes_has_none() {
        let item = |codes: &str| Element::parse(&format!("<item><state><P><A_ProgramInfo><ProgrammingStatus>CODE</ProgrammingStatus><ExecuteCode>12</ExecuteCode><HelpString>Sleep</HelpString></A_ProgramInfo><B_ProgramInfo><ProgrammingStatus>NONE</ProgrammingStatus><ExecuteCode>-1</ExecuteCode></B_ProgramInfo><C_ProgramInfo><ProgrammingStatus>MACRO</ProgrammingStatus><ExecuteMacro>GO</ExecuteMacro></C_ProgramInfo></P></state><devicedata><config><ircodes>{codes}</ircodes></config></devicedata></item>")).unwrap();
        let (mut more, with) = (vec![], item("<ircode><id>12</id><name>SLEEP</name></ircode><ircode><id>7</id><name>Menu</name></ircode>"));
        beside(&with, &mut more);
        let now: Vec<_> = more[0].children.iter().map(|c| (c.name.as_str(), c.text.as_str())).collect();
        assert_eq!(now, [("A", "12"), ("B", "0"), ("C", "macro GO")]);
        assert_eq!(more[1].children.iter().filter_map(|c| c.child_text("name")).collect::<Vec<_>>(), ["None", "Menu", "SLEEP"]);
        let mut none = vec![];
        beside(&item(""), &mut none);
        assert!(none.is_empty());
    }
}
