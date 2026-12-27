//! Decoders: turn the XML of the common read calls into plain structs (all `Serialize`,
//! so an API layer can hand them straight out as JSON).
//!
//! Each takes the reply's root (`&response.root`). They never fail: a field that is
//! missing or not a number comes back as `None` or empty.

use crate::xml::Element;
use serde::Serialize;

fn text_of(e: &Element, name: &str) -> String {
    e.child_text(name).unwrap_or("").trim().to_string()
}

fn int_of(e: &Element, name: &str) -> Option<i64> {
    e.child_text(name).and_then(|t| t.trim().parse().ok())
}

fn bool_text(t: &str) -> bool {
    matches!(t.trim(), "1" | "True" | "true" | "TRUE")
}

/// `GetDirectorInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct DirectorInfo {
    /// Director (project) name.
    pub name: String,
    /// Controller UUID string.
    pub uuid: String,
    /// The `devId` field.
    pub dev_id: String,
}

impl DirectorInfo {
    /// Control4's Director on a computer (a virtual controller) calls itself "Windows"; a real controller says its model.
    pub fn is_pc(&self) -> bool { self.name.trim().eq_ignore_ascii_case("windows") }
}

/// Decode a `GetDirectorInfo` reply.
pub fn director_info(root: &Element) -> DirectorInfo {
    match root.find(".//directorinfo") {
        Some(d) => DirectorInfo {
            name: text_of(d, "name"),
            uuid: text_of(d, "uuid"),
            dev_id: text_of(d, "devId"),
        },
        None => DirectorInfo::default(),
    }
}

/// One `<version>` of `GetVersionInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct VersionEntry {
    /// Component name (`Navigator`, `Flash`, ...).
    pub name: String,
    /// Version string.
    pub version: String,
    /// Build type.
    pub buildtype: String,
    /// Build date.
    pub builddate: String,
    /// Build time.
    pub buildtime: String,
}

/// Decode a `GetVersionInfo` reply.
pub fn versions(root: &Element) -> Vec<VersionEntry> {
    root.iter("version")
        .map(|v| VersionEntry {
            name: v.attr("name").unwrap_or("").to_string(),
            version: v.attr("version").unwrap_or("").to_string(),
            buildtype: v.attr("buildtype").unwrap_or("").to_string(),
            builddate: v.attr("builddate").unwrap_or("").to_string(),
            buildtime: v.attr("buildtime").unwrap_or("").to_string(),
        })
        .collect()
}

/// One row of the flat item list. Same fields and values as the Python `items_to_json`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Item {
    /// Item id.
    pub id: String,
    /// Item name.
    pub name: String,
    /// Wire type: 1 project, 2 site, 3 building, 4 floor, 6 driver, 7 proxy, 8 room, 9 agent.
    #[serde(rename = "type")]
    pub item_type: Option<String>,
    /// The driver file: `device_data_ref`, or else `config_data_file`.
    pub driver: Option<String>,
    /// The proxy name, if any.
    pub proxy: Option<String>,
    /// Id of the item this one sits under: an explicit `parentid`, or else the enclosing item.
    pub parent: Option<String>,
}

/// First `<tag>` under this item without going into its `<subitems>` (breadth-first, like
/// the Python client), as trimmed non-empty text.
fn own<'a>(item: &'a Element, tag: &str) -> Option<&'a str> {
    let mut queue: std::collections::VecDeque<&Element> =
        item.children.iter().filter(|c| c.name != "subitems").collect();
    while let Some(e) = queue.pop_front() {
        if e.name == tag {
            let t = e.text.trim();
            return if t.is_empty() { None } else { Some(t) };
        }
        queue.extend(e.children.iter().filter(|c| c.name != "subitems"));
    }
    None
}

fn project_item_id(e: &Element) -> Option<&str> {
    if e.name != "item" {
        return None;
    }
    e.child_text("id").map(str::trim).filter(|t| !t.is_empty())
}

/// Flatten a reply into one row per PROJECT item, in document order, exactly like the Python
/// `items_to_json`. Works for any wrapper (`GetItems`, `GetItem`, `GetMultipleItems`): an
/// `<item>` with an `<id>` is a project item wherever it sits; project items nest through
/// `<subitems>`. Driver property and command lists are also spelled `<item>` but have no
/// `<id>`; those are skipped.
pub fn items_flat(root: &Element) -> Vec<Item> {
    fn walk(node: &Element, parent_id: Option<&str>, out: &mut Vec<Item>) {
        for child in &node.children {
            if let Some(id) = project_item_id(child) {
                out.push(Item {
                    id: id.to_string(),
                    name: child.child_text("name").unwrap_or("").trim().to_string(),
                    item_type: child
                        .child_text("type")
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(str::to_string),
                    driver: own(child, "device_data_ref")
                        .or_else(|| own(child, "config_data_file"))
                        .map(str::to_string),
                    proxy: own(child, "proxy").map(str::to_string),
                    parent: own(child, "parentid").or(parent_id).map(str::to_string),
                });
                if let Some(sub) = child.child("subitems") {
                    walk(sub, Some(id), out);
                }
            } else if child.name != "item" {
                walk(child, parent_id, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, None, &mut out);
    out
}

/// One project item with its place in the tree.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct ItemNode {
    /// Item id.
    pub id: i64,
    /// Item name.
    pub name: String,
    /// Wire type: 1 project, 2 site, 3 building, 4 floor, 6 driver, 7 proxy, 8 room, 9 agent.
    #[serde(rename = "type")]
    pub item_type: i64,
    /// Id of the item this one sits under (0 for a top-level item).
    pub parent: i64,
    /// The driver file (`itemdata/config_data_file`), for example `light_v2.c4i`.
    pub driver_file: Option<String>,
    /// The `device_data_ref` value.
    pub driver_ref: Option<String>,
    /// The proxy name, if any.
    pub proxy: Option<String>,
    /// Small icon reference (`itemdata/small_image`).
    pub small_image: Option<String>,
    /// Large icon reference (`itemdata/large_image`).
    pub large_image: Option<String>,
    /// Items under this one, in project order.
    pub children: Vec<ItemNode>,
}

impl ItemNode {
    /// This node and everything under it, depth-first in project order.
    pub fn walk(&self) -> Vec<&ItemNode> {
        fn go<'a>(n: &'a ItemNode, out: &mut Vec<&'a ItemNode>) {
            out.push(n);
            for c in &n.children {
                go(c, out);
            }
        }
        let mut out = Vec::new();
        go(self, &mut out);
        out
    }

    /// Find an item by id in this subtree.
    pub fn find(&self, id: i64) -> Option<&ItemNode> {
        self.walk().into_iter().find(|n| n.id == id)
    }
}

/// The project tree of a `GetItems` / `GetItem` / `GetMultipleItems` reply. Same rule as
/// [`items_flat`] for what counts as a project item, kept as a tree with typed ids.
pub fn item_tree(root: &Element) -> Vec<ItemNode> {
    fn walk(node: &Element, parent: i64, out: &mut Vec<ItemNode>) {
        for child in &node.children {
            if let Some(id_text) = project_item_id(child) {
                let id = id_text.parse::<i64>().unwrap_or(0);
                let mut children = Vec::new();
                if let Some(sub) = child.child("subitems") {
                    walk(sub, id, &mut children);
                }
                let data = child.child("itemdata");
                let from_data = |name: &str| {
                    data.and_then(|d| d.child_text(name))
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(str::to_string)
                };
                out.push(ItemNode {
                    id,
                    name: text_of(child, "name"),
                    item_type: int_of(child, "type").unwrap_or(0),
                    parent,
                    driver_file: from_data("config_data_file"),
                    driver_ref: own(child, "device_data_ref").map(str::to_string),
                    proxy: own(child, "proxy").map(str::to_string),
                    small_image: from_data("small_image"),
                    large_image: from_data("large_image"),
                    children,
                });
            } else if child.name != "item" {
                walk(child, parent, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out
}

/// Number of project items in a reply (see [`items_flat`]).
pub fn count_items(root: &Element) -> usize {
    item_tree(root).iter().map(|n| n.walk().len()).sum()
}

/// One `<variable>` of `GetVariables` and friends.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Variable {
    /// Owning device id.
    pub device_id: i64,
    /// Variable id (unique per device).
    pub variable_id: i64,
    /// Variable name.
    pub name: String,
    /// Director variable type (see `payload::variable_type`).
    #[serde(rename = "type")]
    pub var_type: i64,
    /// Read-only flag.
    pub readonly: bool,
    /// Hidden flag.
    pub hidden: bool,
    /// Description.
    pub description: String,
    /// Current value as text.
    pub value: String,
}

/// Decode every `<variable>` in a reply.
pub fn variables(root: &Element) -> Vec<Variable> {
    root.iter("variable")
        .map(|v| {
            let int = |n: &str| v.attr(n).and_then(|t| t.trim().parse().ok()).unwrap_or(0);
            Variable {
                device_id: int("deviceid"),
                variable_id: int("variableid"),
                name: v.attr("name").unwrap_or("").to_string(),
                var_type: int("type"),
                readonly: bool_text(v.attr("readonly").unwrap_or("0")),
                hidden: bool_text(v.attr("hidden").unwrap_or("0")),
                description: v.attr("description").unwrap_or("").to_string(),
                value: v.text.clone(),
            }
        })
        .collect()
}

/// One programming step.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct CodeItem {
    /// Step id (0 for the root shell of an event).
    pub id: i64,
    /// Target device of the command or condition.
    pub device: i64,
    /// 1 action, 2 if, 3 while, 4 else.
    #[serde(rename = "type")]
    pub kind: i64,
    /// The label Composer shows.
    pub display: String,
    /// The stored command or condition as XML (what is inside `<cmdcond>`), empty if none.
    pub cmdcond_xml: String,
    /// The `<command>` name when the step is a device command.
    pub command: Option<String>,
    /// Enabled flag.
    pub enabled: bool,
    /// Creator id.
    pub creator: i64,
    /// Nested steps.
    pub subitems: Vec<CodeItem>,
}

impl CodeItem {
    /// Number of steps under this one, at any depth.
    pub fn count_nested(&self) -> usize {
        self.subitems.iter().map(|s| 1 + s.count_nested()).sum()
    }
}

/// Decode one `<codeitem>` element.
pub fn code_item(e: &Element) -> CodeItem {
    let cmdcond = e.child("cmdcond");
    CodeItem {
        id: int_of(e, "id").unwrap_or(0),
        device: int_of(e, "device").unwrap_or(0),
        kind: int_of(e, "type").unwrap_or(0),
        display: e.child_text("display").unwrap_or("").to_string(),
        cmdcond_xml: cmdcond.map(|c| c.inner_xml()).unwrap_or_default(),
        command: cmdcond
            .and_then(|c| c.find_text(".//command"))
            .map(|t| t.trim().to_string()),
        enabled: bool_text(e.child_text("enabled").unwrap_or("True")),
        creator: int_of(e, "creator").unwrap_or(0),
        subitems: e
            .child("subitems")
            .map(|s| s.children_named("codeitem").map(code_item).collect())
            .unwrap_or_default(),
    }
}

/// The programming of one event.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct CodeEvent {
    /// Device that owns the event.
    pub device_id: i64,
    /// Event id on that device.
    pub event_id: i64,
    /// The steps of the script, top level first.
    pub steps: Vec<CodeItem>,
}

impl CodeEvent {
    /// Number of steps in the script, at any depth.
    pub fn count_steps(&self) -> usize {
        self.steps.iter().map(|s| 1 + s.count_nested()).sum()
    }
}

/// Decode a `GetAllCodeItems` reply: one entry per event. Each event stores a root shell
/// step (id 0) whose sub-items are the script; the shell is unwrapped here.
pub fn code_events(root: &Element) -> Vec<CodeEvent> {
    root.iter("event")
        .map(|ev| {
            let mut steps = Vec::new();
            for ci in ev.children_named("codeitem") {
                steps.extend(code_item(ci).subitems);
            }
            CodeEvent {
                device_id: int_of(ev, "deviceid").unwrap_or(0),
                event_id: int_of(ev, "eventid").unwrap_or(0),
                steps,
            }
        })
        .collect()
}

/// Decode a `GetCodeItems` reply (one event): the steps of the script, root shell unwrapped.
pub fn code_steps(root: &Element) -> Vec<CodeItem> {
    let top = root.find("codeitems").unwrap_or(root);
    let mut steps = Vec::new();
    for ci in top.children_named("codeitem") {
        steps.extend(code_item(ci).subitems);
    }
    steps
}

/// One class a binding can connect with.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct BindingClass {
    /// Class name, for example `HDMI`, `RS_232`, `BUTTON_LINK`.
    pub class: String,
    /// Rank.
    pub rank: i64,
    /// Autobind flag.
    pub autobind: bool,
}

/// The other end of a bound connection.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct BoundEnd {
    /// Device id of the other end.
    pub device_id: i64,
    /// Binding id on that device.
    pub binding_id: i64,
    /// Name of the other end's binding.
    pub name: String,
    /// Classes the connection is made with.
    pub classes: Vec<String>,
}

/// One connection point of a device (`<binding>`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Binding {
    /// Binding type number.
    #[serde(rename = "type")]
    pub binding_type: i64,
    /// Name shown in Connections.
    pub name: String,
    /// Device the binding belongs to.
    pub device_id: i64,
    /// Binding id on that device.
    pub binding_id: i64,
    /// True for a provider (output side), false for a consumer.
    pub provider: bool,
    /// True when something is connected.
    pub is_bound: bool,
    /// Classes this binding offers.
    pub classes: Vec<BindingClass>,
    /// What it is connected to: consumers for a provider (`boundconsumers`), the provider for
    /// a consumer (`boundprovider`).
    pub bound: Vec<BoundEnd>,
}

fn bound_end(b: &Element) -> BoundEnd {
    BoundEnd {
        device_id: int_of(b, "deviceid").unwrap_or(0),
        binding_id: int_of(b, "bindingid").unwrap_or(0),
        name: text_of(b, "name"),
        classes: b.iter("boundclass").map(|c| c.text.trim().to_string()).collect(),
    }
}

/// Decode every `<binding>` in a `GetBindings` / `GetBindingsByDevice` reply.
pub fn bindings(root: &Element) -> Vec<Binding> {
    root.iter("binding")
        .map(|b| {
            let mut bound: Vec<BoundEnd> = Vec::new();
            if let Some(c) = b.child("boundconsumers") {
                bound.extend(c.children_named("bound").map(bound_end));
            }
            if let Some(p) = b.child("boundprovider") {
                if p.child("deviceid").is_some() {
                    bound.push(bound_end(p));
                } else {
                    bound.extend(p.children_named("bound").map(bound_end));
                }
            }
            Binding {
                binding_type: int_of(b, "type").unwrap_or(0),
                name: text_of(b, "name"),
                device_id: int_of(b, "deviceid").unwrap_or(0),
                binding_id: int_of(b, "bindingid").unwrap_or(0),
                provider: bool_text(b.child_text("provider").unwrap_or("0")),
                is_bound: bool_text(b.child_text("isbound").unwrap_or("0")),
                classes: b
                    .child("bindingclasses")
                    .map(|cs| {
                        cs.children_named("bindingclass")
                            .map(|c| BindingClass {
                                class: text_of(c, "class"),
                                rank: int_of(c, "rank").unwrap_or(0),
                                autobind: bool_text(c.child_text("autobind").unwrap_or("0")),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                bound,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(s: &str) -> Element {
        Element::parse(s).unwrap()
    }

    #[test]
    fn decodes_director_info_and_versions() {
        let r = el("<c4soap name=\"GetDirectorInfo\" result=\"1\"><directorinfo><name>Demo</name><uuid>demo-uuid</uuid><devId>0</devId></directorinfo></c4soap>");
        assert_eq!(
            director_info(&r),
            DirectorInfo {
                name: "Demo".into(),
                uuid: "demo-uuid".into(),
                dev_id: "0".into()
            }
        );
        let v = el("<c4soap><versions><version name=\"Navigator\" version=\"1.2.3\" buildtype=\"\" builddate=\"Jan 1 2030\" buildtime=\"00:00:00\"/></versions></c4soap>");
        assert_eq!(versions(&v)[0].version, "1.2.3");
    }

    const ITEMS: &str = "<c4soap name=\"GetItems\" result=\"1\"><systemitems><item><id>1</id><name>Demo Project</name><type>1</type>\
        <itemdata><uuid>x</uuid></itemdata><subitems><item><id>10</id><name>Demo Room</name><type>8</type>\
        <itemdata><config_data_file>roomdevice.c4i</config_data_file><small_image>locations_sm\\room.gif</small_image></itemdata>\
        <device_data_ref>roomdevice.c4i</device_data_ref><subitems>\
        <item><id>11</id><name>Lamp</name><type>7</type><itemdata><config_data_file>light_v2.c4i</config_data_file></itemdata>\
        <state><list><item><label>not a project item</label></item></list></state></item>\
        </subitems></item></subitems></item><config_data_files/></systemitems></c4soap>";

    #[test]
    fn flat_items_match_python_shape() {
        let rows = items_flat(&el(ITEMS));
        assert_eq!(rows.len(), 3); // the nested <item> without an <id> is not a project item
        assert_eq!(rows[0].id, "1");
        assert_eq!(rows[0].parent, None);
        assert_eq!(rows[1].name, "Demo Room");
        assert_eq!(rows[1].item_type.as_deref(), Some("8"));
        assert_eq!(rows[1].driver.as_deref(), Some("roomdevice.c4i"));
        assert_eq!(rows[1].parent.as_deref(), Some("1"));
        // no device_data_ref: falls back to config_data_file; never reads a sub-item's fields
        assert_eq!(rows[0].driver, None);
        assert_eq!(rows[2].driver.as_deref(), Some("light_v2.c4i"));
        assert_eq!(rows[2].parent.as_deref(), Some("10"));
    }

    #[test]
    fn item_tree_follows_subitems_only() {
        let tree = item_tree(&el(ITEMS));
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].children[0].name, "Demo Room");
        assert_eq!(tree[0].children[0].parent, 1);
        assert_eq!(
            tree[0].children[0].children[0].driver_file.as_deref(),
            Some("light_v2.c4i")
        );
        assert_eq!(count_items(&el(ITEMS)), 3);
        let order: Vec<i64> = tree[0].walk().iter().map(|n| n.id).collect();
        assert_eq!(order, vec![1, 10, 11]);
        assert_eq!(tree[0].find(11).unwrap().name, "Lamp");
        // a GetItem reply (no <systemitems> wrapper) works the same way
        let one =
            el("<c4soap name=\"GetItem\" result=\"1\"><item><id>5</id><name>Solo</name><type>8</type></item></c4soap>");
        assert_eq!(item_tree(&one)[0].id, 5);
        assert_eq!(items_flat(&one)[0].name, "Solo");
    }

    #[test]
    fn decodes_variables() {
        let r = el("<c4soap><variables><variable deviceid=\"1\" variableid=\"1001\" name=\"Latitude\" type=\"2\" readonly=\"1\" hidden=\"0\" description=\"\">12.5</variable></variables></c4soap>");
        let v = variables(&r);
        assert_eq!(v.len(), 1);
        assert_eq!((v[0].device_id, v[0].variable_id, v[0].var_type), (1, 1001, 2));
        assert!(v[0].readonly && !v[0].hidden);
        assert_eq!(v[0].value, "12.5");
    }

    #[test]
    fn decodes_programming() {
        let r = el("<c4soap name=\"GetAllCodeItems\" result=\"1\"><event_mgr><event><deviceid>3</deviceid><eventid>16</eventid>\
            <codeitem><id>0</id><device>0</device><type>1</type><display></display><cmdcond/><subitems>\
            <codeitem><id>27</id><device>448</device><type>1</type><display>Stop the show</display>\
            <cmdcond><devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>STOP</command><params/></devicecommand></cmdcond>\
            <subitems/><creator>0</creator><creatorstate></creatorstate><enabled>True</enabled></codeitem>\
            <codeitem><id>28</id><device>1</device><type>2</type><display>If x</display>\
            <cmdcond><deviceconditional owneridtype=\"variable\" owneriditem=\"1001\" name=\"==\"><param name=\"value\" type=\"int\">1</param></deviceconditional></cmdcond>\
            <subitems><codeitem><id>29</id><device>5</device><type>1</type><display>On</display><cmdcond><devicecommand><command>ON</command><params/></devicecommand></cmdcond><subitems/><creator>0</creator><enabled>False</enabled></codeitem></subitems>\
            <creator>0</creator><enabled>True</enabled></codeitem>\
            </subitems><creator>0</creator><creatorstate></creatorstate><enabled>True</enabled></codeitem></event></event_mgr></c4soap>");
        let evs = code_events(&r);
        assert_eq!(evs.len(), 1);
        assert_eq!((evs[0].device_id, evs[0].event_id), (3, 16));
        assert_eq!(evs[0].steps.len(), 2);
        assert_eq!(evs[0].count_steps(), 3);
        assert_eq!(evs[0].steps[0].command.as_deref(), Some("STOP"));
        assert_eq!(
            evs[0].steps[0].cmdcond_xml,
            "<devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>STOP</command><params/></devicecommand>"
        );
        assert_eq!(evs[0].steps[1].kind, 2);
        assert_eq!(evs[0].steps[1].command, None);
        assert!(!evs[0].steps[1].subitems[0].enabled);
    }

    #[test]
    fn decodes_bindings() {
        let r = el("<c4soap><bindings><binding><type>1</type><name>Top Button Link</name><deviceid>3</deviceid><bindingid>21</bindingid>\
            <provider>1</provider><isbound>1</isbound><binding_info></binding_info><flags>0</flags>\
            <bindingclasses><bindingclass><class>BUTTON_LINK</class><rank>0</rank><autobind>0</autobind><excludeids/></bindingclass></bindingclasses>\
            <boundconsumers><bound><deviceid>224</deviceid><bindingid>208</bindingid><name>Bottom Rocker Link</name>\
            <boundclasses><boundclass>BUTTON_LINK</boundclass></boundclasses></bound></boundconsumers></binding></bindings></c4soap>");
        let b = bindings(&r);
        assert_eq!(b.len(), 1);
        assert!(b[0].provider && b[0].is_bound);
        assert_eq!(b[0].classes[0].class, "BUTTON_LINK");
        assert_eq!(b[0].bound[0].device_id, 224);
        assert_eq!(b[0].bound[0].classes, vec!["BUTTON_LINK"]);
    }
}
