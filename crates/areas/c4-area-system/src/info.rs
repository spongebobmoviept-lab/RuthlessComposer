//! The Information tab of the project: who owns the system, who installed it, and notes. Composer keeps
//! them in the project item under `project_info`, as tabs with entries (read from its own traffic on
//! 3.4.2; what is written here, Composer shows). The controller replaces that part whole, so every tab is
//! always sent, those this program does not know too.

use c4_ctx::c4_core::item_type as t;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

use crate::write::back;
use crate::KEY;

/// A tab as it is stored, where Composer puts it, and its entries.
struct Tab {
    key: &'static str,
    name: &'static str,
    position: &'static str,
    kind: &'static str,
    entries: &'static [(&'static str, &'static str)],
}
const TABS: &[Tab] = &[
    Tab { key: "owner", name: "System Owner", position: "FIRST", kind: "STRING", entries: &[("name", "Name"), ("address", "Address"), ("phone", "Phone"), ("email", "Email")] },
    Tab {
        key: "dealer",
        name: "Dealer",
        position: "FIRST",
        kind: "STRING",
        entries: &[
            ("name", "Name"), ("address", "Address"), ("phone", "Phone"), ("email", "Email"), ("primary_contact", "Primary Contact"),
            ("lead_installer", "Lead Installer"), ("installed", "Original Install Date"), ("updated", "Date of Last Update"),
        ],
    },
    Tab { key: "notes", name: "Installation Notes", position: "LAST", kind: "TEXT", entries: &[("notes", "Notes")] },
];

/// Line ends stand in the project as words.
fn stored(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "{CR}{LF}")
}
fn read(text: &str) -> String {
    text.replace("{CR}{LF}", "\n").replace("{LF}", "\n").replace("{CR}", "\n").replace("\r\n", "\n")
}
fn named<'a>(at: &'a Element, tag: &'a str, name: &'a str) -> Option<&'a Element> {
    at.children.iter().find(|c| c.name == tag && c.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

/// What stands in it, by tab and entry; empty where nothing was written yet.
pub(crate) fn information(data: Option<&Element>) -> Value {
    let info = data.and_then(|d| d.child("project_info"));
    let mut out = json!({});
    for tab in TABS {
        let there = info.and_then(|i| named(i, "tab", tab.name));
        for (key, name) in tab.entries {
            out[tab.key][*key] = json!(there.and_then(|x| named(x, "entry", name)).map(|e| read(&e.text)).unwrap_or_default());
        }
    }
    out
}

fn child(name: &str, attrs: &[(&str, &str)]) -> Element {
    let mut e = Element { name: name.into(), ..Default::default() };
    e.attrs = attrs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    e
}
/// The whole part again with one entry changed. Tabs and entries that are missing are made as Composer
/// makes them, everything else stays as it is.
fn changed(data: &Element, tab_key: &str, field: &str, value: &str) -> AreaResult<Element> {
    let mut info = data.child("project_info").cloned().unwrap_or_else(|| child("project_info", &[]));
    for tab in TABS {
        let at = match info.children.iter().position(|c| c.name == "tab" && c.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(tab.name))) {
            Some(i) => i,
            None => {
                info.children.push(child("tab", &[("name", tab.name), ("position", tab.position)]));
                info.children.len() - 1
            }
        };
        for (_, name) in tab.entries {
            if named(&info.children[at], "entry", name).is_none() {
                info.children[at].children.push(child("entry", &[("name", name), ("type", tab.kind), ("default", "")]));
            }
        }
    }
    let tab = TABS.iter().find(|x| x.key == tab_key).ok_or_else(|| AreaError::bad_request("The tab is owner, dealer or notes."))?;
    let name = tab.entries.iter().find(|e| e.0 == field).map(|e| e.1).ok_or_else(|| {
        AreaError::bad_request(format!("{} has: {}.", tab.name, tab.entries.iter().map(|e| e.0).collect::<Vec<_>>().join(", ")))
    })?;
    let entry = info.children.iter_mut().find(|c| c.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(tab.name))).and_then(|x| x.children.iter_mut().find(|e| e.attr("name").is_some_and(|n| n.eq_ignore_ascii_case(name))));
    if let Some(e) = entry {
        e.text = stored(value);
        e.children.clear();
    }
    Ok(info)
}

/// `set_information`: change one entry, or several of one tab together (`values`), and read all of it back.
/// Together, because every write sends the whole block: two at once would lose one of them.
pub async fn set(ctx: &Ctx, args: &Args) -> AreaResult {
    let tab = args.str("tab")?;
    let clean = |v: &str| read(v).trim_end().to_string();
    let many = args.get("values").and_then(Value::as_object);
    let values: Vec<(String, String)> = match many {
        Some(m) => m.iter().map(|(k, v)| Ok((k.clone(), clean(v.as_str().ok_or_else(|| AreaError::bad_request("values is { field: text }."))?)))).collect::<AreaResult<_>>()?,
        None => vec![(args.str("field")?.to_string(), clean(args.str("value")?))],
    };
    let items = crate::items_fresh(ctx).await?;
    let root = items.of_type(t::PROJECT).first().map(|p| p.id).ok_or_else(|| AreaError::internal("The project has no root item."))?;
    let mut data = items.element(root).and_then(|e| e.child("itemdata")).cloned().unwrap_or_default();
    let was = information(Some(&data));
    let mut want = was.clone();
    let mut before = json!({});
    for (field, value) in &values {
        let info = changed(&data, tab, field, value)?;
        if was[tab][field] != json!(value) {
            before[field] = was[tab][field].clone();
            want[tab][field] = json!(value);
        }
        data.children.retain(|c| c.name != "project_info");
        data.children.push(info);
    }
    // One entry answers as it always did, several with all of them.
    let one = |v: Value| if many.is_none() { v[&values[0].0].clone() } else { v };
    let set: Value = values.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<serde_json::Map<_, _>>().into();
    let mut out = json!({ "tab": tab });
    if many.is_none() {
        out["field"] = json!(values[0].0);
        out["value"] = one(set);
    } else {
        out["values"] = set;
    }
    if before.as_object().is_some_and(|b| b.is_empty()) {
        out["unchanged"] = json!(true);
        return Ok(out);
    }
    let info = data.child("project_info").map(Element::to_xml).unwrap_or_default();
    crate::director(ctx).await?.edit_item_data(root, &format!("<item><itemdata>{info}</itemdata></item>")).await?.check()?;
    ctx.invalidate_items();
    ctx.emit(KEY, "changed", json!({ "what": "project", "id": root }));
    let again = crate::items_fresh(ctx).await?;
    if information(again.element(root).and_then(|e| e.child("itemdata"))) != want {
        return Err(AreaError::not_confirmed("The controller accepted the change but does not show it on the Information tab."));
    }
    out["undo"] = back("set_information", if many.is_none() { json!({ "tab": tab, "field": values[0].0, "value": before[&values[0].0] }) } else { json!({ "tab": tab, "values": before }) });
    out["before"] = one(before);
    Ok(out)
}

/// The id of the project root item.
async fn root_id(ctx: &Ctx) -> AreaResult<i64> {
    let items = crate::items_fresh(ctx).await?;
    items.of_type(t::PROJECT).first().map(|p| p.id).ok_or_else(|| AreaError::internal("The project has no root item."))
}

/// The project's whole `project_info` block as the controller holds it, or an empty one when the
/// project has none. Other areas read it to find a namespaced block they wrote into it.
pub async fn project_info(ctx: &Ctx) -> AreaResult<Element> {
    let items = crate::items_fresh(ctx).await?;
    let root = items.of_type(t::PROJECT).first().map(|p| p.id).ok_or_else(|| AreaError::internal("The project has no root item."))?;
    Ok(items.element(root).and_then(|e| e.child("itemdata")).and_then(|d| d.child("project_info")).cloned().unwrap_or_else(|| Element::new("project_info")))
}

/// Write the whole `project_info` block to the controller and read it back. The caller builds the
/// block, and every tab it holds is sent as it stands (the Information tabs this area knows, and any
/// namespaced tab another area adds). The controller replaces `project_info` whole and leaves the rest
/// of the project settings untouched, so the caller must include every tab it wants to keep. Answers
/// with the block as the controller returns it, so the caller can confirm what arrived.
pub async fn set_project_info(ctx: &Ctx, info: &Element) -> AreaResult<Element> {
    let root = root_id(ctx).await?;
    crate::director(ctx).await?.edit_item_data(root, &format!("<item><itemdata>{}</itemdata></item>", info.to_xml())).await?.check()?;
    ctx.invalidate_items();
    ctx.emit(KEY, "changed", json!({ "what": "project", "id": root }));
    let again = crate::items_fresh(ctx).await?;
    again.element(root).and_then(|e| e.child("itemdata")).and_then(|d| d.child("project_info")).cloned().ok_or_else(|| {
        AreaError::not_confirmed("The controller accepted the change but returned no project information.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_entry_changes_and_everything_else_is_sent_again() {
        let data = Element::parse(
            "<itemdata><project_info><tab name=\"System Owner\" position=\"FIRST\"><entry name=\"Name\" type=\"STRING\" default=\"\">Example Family</entry></tab>\
             <tab name=\"Extra\" position=\"LAST\"><entry name=\"Own\" type=\"STRING\" default=\"\">stays</entry></tab></project_info></itemdata>",
        )
        .unwrap();
        let info = changed(&data, "owner", "address", "1 Example Way\nSpringfield & Co").unwrap();
        let xml = info.to_xml();
        assert!(xml.contains("Example Family") && xml.contains("stays") && xml.contains("Date of Last Update") && xml.contains("Installation Notes"), "{xml}");
        assert!(xml.contains("1 Example Way{CR}{LF}Springfield &amp; Co"), "{xml}");
        let mut all = Element::default();
        all.children.push(info);
        assert_eq!(information(Some(&all))["owner"], json!({ "name": "Example Family", "address": "1 Example Way\nSpringfield & Co", "phone": "", "email": "" }));
        assert!(changed(&data, "owner", "age", "1").is_err() && changed(&data, "guest", "name", "1").is_err());
    }
    #[test]
    fn a_project_without_information_has_empty_entries() {
        assert_eq!(information(None)["notes"]["notes"], json!(""));
    }
}
