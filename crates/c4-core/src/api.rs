//! Typed helpers: one async method per Director call the Python client knows.
//!
//! Every wire name here comes from `c4director.py`, a Composer capture, or a live read-back
//! on the lab controller. None is guessed: the Director accepts and ignores names it does
//! not know, so a guess would look like it worked.
//!
//! Each doc comment says how sure the shape is:
//! - **live** — round-tripped against a real Director (reads) or confirmed by reading the
//!   change back (writes).
//! - **capture** — the exact request Composer sends, taken from a TLS capture.
//! - **unverified-live** — wire names read from the Director's own handler code, not yet
//!   proven by a live read-back. A clean reply proves nothing: read the result back.
//!
//! What the Director does with a request (all checked live on the lab):
//! - an unknown *method* is answered with a fault (still `result="1"`), so
//!   [`Response::ok`](crate::Response::ok) tells you whether a method exists;
//! - an unknown or misspelled *param* is silently ignored, and a missing one usually gives
//!   an empty reply;
//! - param names are matched case-insensitively and the `type=""` attribute is not enforced.

use crate::director::Director;
use crate::error::{Error, Result};
use crate::payload::{
    self, agent_command, building_item_data, cmd_payload, floor_item_data, item_type, room_item_data, scene_activate,
    site_item_data, var_assign, var_condition, CodeItemType, SCHEDULER_AGENT,
};
use crate::response::Response;
use crate::wire::{Param, RequestOptions};
use std::fmt::Display;
use std::time::Duration;

fn num(name: &str, v: i64) -> Param {
    Param::number(name, v)
}

/// Everything `AddCodeItem` takes. [`CodeItemSpec::new`] fills in the Python defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeItemSpec {
    /// Device that owns the event being programmed.
    pub id_device: i64,
    /// Event id on that device.
    pub id_event: i64,
    /// The step itself: a [`payload::cmd_payload`], [`payload::var_assign`],
    /// [`payload::var_condition`] or [`payload::scene_activate`] string.
    pub xml_codeitem: String,
    /// The label shown in the script.
    pub display: String,
    /// Action, If, Loop or Else.
    pub kind: CodeItemType,
    /// Parent step id (0 = top level of the event).
    pub id_parent: i64,
    /// Insert before this step. A negative value is sent as 0, as the Python client does.
    pub id_before: i64,
    /// Creator id (0 for hand-made programming).
    pub id_creator: i64,
    /// The device the command or condition acts on.
    pub id_cmdcond_device: i64,
}

impl CodeItemSpec {
    /// An action step at the top level of an event, with the Python defaults.
    pub fn new(id_device: i64, id_event: i64, xml_codeitem: impl Into<String>) -> CodeItemSpec {
        CodeItemSpec {
            id_device,
            id_event,
            xml_codeitem: xml_codeitem.into(),
            display: String::new(),
            kind: CodeItemType::Action,
            id_parent: 0,
            id_before: -1,
            id_creator: 0,
            id_cmdcond_device: 0,
        }
    }
}

fn opt_provider(params: &mut Vec<Param>, isprovider: Option<bool>) {
    if let Some(p) = isprovider {
        params.push(Param::bool("isprovider", p));
    }
}

/// `<items><item>ID</item>...</items>`, the id-list form several reads take.
pub fn ids_xml(ids: &[i64]) -> String {
    let mut s = String::from("<items>");
    for id in ids {
        s.push_str(&format!("<item>{id}</item>"));
    }
    s.push_str("</items>");
    s
}

/// Which `AddDevice` param carries a driver file name, and the name as it is sent:
/// `("c4z_name", "x.c4z")` for a .c4z, `("c4i_name", "x.c4i")` otherwise (`.c4i` is
/// appended when the name has neither extension).
pub fn add_device_param(driver_file: &str) -> (&'static str, String) {
    let lower = driver_file.to_lowercase();
    if lower.ends_with(".c4z") {
        ("c4z_name", driver_file.to_string())
    } else if lower.ends_with(".c4i") {
        ("c4i_name", driver_file.to_string())
    } else {
        ("c4i_name", format!("{driver_file}.c4i"))
    }
}

/// The `<currentstate ..>..</currentstate>` element inside an `Upload` reply.
pub fn project_of_upload(raw: &str) -> Result<&str> {
    const END: &str = "</currentstate>";
    match (raw.find("<currentstate"), raw.rfind(END)) {
        (Some(a), Some(b)) if a < b => Ok(&raw[a..b + END.len()]),
        _ => Err(Error::Invalid("the Director returned no project".to_string())),
    }
}

/// Exports of an OS 3 project made with `flags` 0 (ours until 2026-12-23) hold the whole driver where only the name of
/// its file belongs. Put back like that every item is there and no driver runs. This gives them the name; the text is
/// then letter by letter the one of a good export, and the drivers run. Proven on a sealed 3.4.2. Anything else comes
/// back as it is.
pub fn mend_export(xml: &str) -> std::borrow::Cow<'_, str> {
    const OPEN: &str = "<devicedata>";
    const END: &str = "</devicedata>";
    const FILE: &str = "<config_data_file>";
    if !xml.contains(OPEN) || xml.contains("<c4i>") { return xml.into() }
    let (mut out, mut rest) = (String::with_capacity(xml.len() / 2), xml);
    while let Some(at) = rest.find(OPEN) {
        let (head, tail) = rest.split_at(at);
        // The item's own file stands before its driver.
        let file = head.rfind(FILE).and_then(|i| head[i + FILE.len()..].split_once("</config_data_file>")).map_or("", |f| f.0);
        out.push_str(head);
        out.push_str(&format!("<c4i>{file}</c4i>"));
        // A driver can hold a part of the same name.
        let (mut deep, mut end) = (1i64, OPEN.len());
        while deep > 0 {
            let Some(close) = tail[end..].find(END).map(|i| end + i) else { return xml.into() };
            deep += tail[end..close].matches(OPEN).count() as i64 - 1;
            end = close + END.len();
        }
        rest = &tail[end..];
    }
    (out + rest).into()
}

impl Director {
    /// The Scheduler agent's device id.
    pub const SCHEDULER_AGENT: i64 = SCHEDULER_AGENT;

    /// The `GetItems` filter Composer itself sends: no `<state>` blobs, no per-item sub-item
    /// rows. The reply is about half the size of an unfiltered one.
    pub const ITEMS_FILTER_COMPOSER: i64 = 16896;

    /// Interface GUID of the System Manager device, for
    /// [`Director::get_devices_by_interface`]. Sent without braces.
    pub const SYSMAN_INTERFACE_GUID: &'static str = "9CB5D586-87EE-4c90-98D7-784BB5B4E8C3";

    // ------------------------------------------------------------------ session / events

    /// `EnableEvents` with `enable` = 1 or 0. See [`Director::enable_events`].
    pub async fn set_events_enabled(&self, enable: bool) -> Result<Response> {
        self.call(
            "EnableEvents",
            &[Param::new("enable", "bool", if enable { "1" } else { "0" })],
        )
        .await
    }

    /// Stop the event push on this connection (`EnableEvents` with `enable = 0`).
    pub async fn disable_events(&self) -> Result<Response> {
        self.set_events_enabled(false).await
    }

    /// `RegisterEventListener` — subscribe to ONE event type without `EnableEvents`.
    /// `event_name` is the event's name (for example `OnItemAdded`); numeric ids are
    /// answered `<fail>Unknown event</fail>`. **live**
    pub async fn register_event_listener(&self, event_name: &str) -> Result<Response> {
        self.call("RegisterEventListener", &[Param::string("idevent", event_name)])
            .await
    }

    /// `UnregisterEventListener` — undo [`Director::register_event_listener`]. **live**
    pub async fn unregister_event_listener(&self, event_name: &str) -> Result<Response> {
        self.call("UnregisterEventListener", &[Param::string("idevent", event_name)])
            .await
    }

    /// `Ping` — the reply body is `Ping`. **live**
    pub async fn ping(&self) -> Result<Response> {
        self.call("Ping", &[]).await
    }

    /// `GetDirectorInfo` — name, uuid, devId. **live**
    pub async fn director_info(&self) -> Result<Response> {
        self.call("GetDirectorInfo", &[]).await
    }

    /// `GetVersionInfo` — component versions. **live**
    pub async fn version_info(&self) -> Result<Response> {
        self.call("GetVersionInfo", &[]).await
    }

    /// `GetCommonName` — the controller's common name. **live**
    pub async fn common_name(&self) -> Result<Response> {
        self.call("GetCommonName", &[]).await
    }

    // ------------------------------------------------------------------ items (read)

    /// `GetItems` — the project tree. The only param the Director reads is `filter`, a number
    /// bitmask. `None` = everything, with `<state>`. Composer sends
    /// [`Director::ITEMS_FILTER_COMPOSER`] (512 drops the `<state>` blobs, 16384 drops the
    /// per-item sub-item rows). **capture + live**
    pub async fn get_items(&self, filter: Option<i64>) -> Result<Response> {
        match filter {
            Some(f) => self.call("GetItems", &[num("filter", f)]).await,
            None => self.call("GetItems", &[]).await,
        }
    }

    /// `GetItems` the way Composer loads a project (`filter = 16896`).
    pub async fn get_items_composer(&self) -> Result<Response> {
        self.get_items(Some(Self::ITEMS_FILTER_COMPOSER)).await
    }

    /// `GetItem` — one item by id. **live**
    pub async fn get_item(&self, iditem: i64) -> Result<Response> {
        self.call("GetItem", &[num("iditem", iditem)]).await
    }

    /// `GetItemByName` — one item by exact name (param `itemname`). **live**
    pub async fn get_item_by_name(&self, name: &str) -> Result<Response> {
        self.call("GetItemByName", &[Param::string("itemname", name)]).await
    }

    /// `GetMultipleItems` — several items in one call. The ids go as an XML list
    /// (`<items><item>ID</item>..</items>`; a comma list returns nothing). **live**
    pub async fn get_multiple_items(&self, ids: &[i64], filter: Option<i64>) -> Result<Response> {
        let mut ps = vec![Param::raw("items", ids_xml(ids))];
        if let Some(f) = filter {
            ps.push(num("filter", f));
        }
        self.call("GetMultipleItems", &ps).await
    }

    /// `GetItemIds` — ids of an item and everything under it:
    /// `<systemitems><id>..</id>..</systemitems>`. Without `idparent` the Director returns an
    /// empty list. **live**
    pub async fn get_item_ids(&self, idparent: Option<i64>) -> Result<Response> {
        match idparent {
            Some(p) => self.call("GetItemIds", &[num("idparent", p)]).await,
            None => self.call("GetItemIds", &[]).await,
        }
    }

    /// `GetItemsChangedTickCount` — a counter that goes up when items change. **live**
    pub async fn get_items_changed_tick_count(&self) -> Result<Response> {
        self.call("GetItemsChangedTickCount", &[]).await
    }

    /// `GetProjectItems`. **live**
    pub async fn get_project_items(&self) -> Result<Response> {
        self.call("GetProjectItems", &[]).await
    }

    /// `GetRoomItems`. **live**
    pub async fn get_room_items(&self, idroom: i64) -> Result<Response> {
        self.call("GetRoomItems", &[num("idroom", idroom)]).await
    }

    /// `GetProjectC4i` — the `<devicedata>` of a driver file the project uses (commands,
    /// connections, ...). `name` is the `.c4i` / `.c4z` file name; without one (or with an
    /// empty one) the Director returns nothing. **live**
    pub async fn get_project_c4i(&self, name: Option<&str>) -> Result<Response> {
        match name {
            Some(n) if !n.is_empty() => self.call("GetProjectC4i", &[Param::string("name", n)]).await,
            _ => self.call("GetProjectC4i", &[]).await,
        }
    }

    /// `GetDeviceState` — a device's or agent's saved `<State>` blob (for example every
    /// Advanced Lighting scene). Devices with no state return an empty reply. **live**
    pub async fn get_device_state(&self, iddevice: i64) -> Result<Response> {
        self.call("GetDeviceState", &[num("iddevice", iddevice)]).await
    }

    /// `GetConfigValue`. **unverified-live**: the wire name `name` is from the Director's
    /// handler, but no config name tried on the lab returned a value.
    pub async fn get_config_value(&self, name: &str) -> Result<Response> {
        self.call("GetConfigValue", &[Param::string("name", name)]).await
    }

    /// `GetDataFromVault` — a value from the controller's vault: `<value>..</value>`.
    /// Composer asks for `solr.drivers_url`. Treat the value as private. **capture + live**
    pub async fn get_data_from_vault(&self, name: &str) -> Result<Response> {
        self.call("GetDataFromVault", &[Param::string("name", name)]).await
    }

    /// `GetDirectorMemoryUsage` — Director heap report (text). **live**
    pub async fn get_director_memory_usage(&self) -> Result<Response> {
        self.call("GetDirectorMemoryUsage", &[]).await
    }

    /// `GetDeviceMemoryUsage` — driver memory use of one device, or of every device when
    /// `iddevice` is `None`. **live**
    pub async fn get_device_memory_usage(&self, iddevice: Option<i64>) -> Result<Response> {
        match iddevice {
            Some(d) => self.call("GetDeviceMemoryUsage", &[num("iddevice", d)]).await,
            None => self.call("GetDeviceMemoryUsage", &[]).await,
        }
    }

    /// `GetProjectVersion`. **live**
    pub async fn get_project_version(&self) -> Result<Response> {
        self.call("GetProjectVersion", &[]).await
    }

    /// `IsProjectLocked` — the reply text is `0` or `1`. **live**
    pub async fn is_project_locked(&self) -> Result<Response> {
        self.call("IsProjectLocked", &[]).await
    }

    // ------------------------------------------------------------------ variables (read)

    /// `GetVariables` — all variables; `useronly = true` returns only the user-made ones
    /// (the Variables agent, device 100001). **capture + live**
    pub async fn get_variables(&self, useronly: bool) -> Result<Response> {
        self.call("GetVariables", &[num("useronly", useronly as i64)]).await
    }

    /// `GetVariable` — one variable. **live**
    pub async fn get_variable(&self, iddevice: i64, idvariable: i64) -> Result<Response> {
        self.call(
            "GetVariable",
            &[num("iddevice", iddevice), num("idvariable", idvariable)],
        )
        .await
    }

    /// `GetVariablesByDevice`. **live**
    pub async fn get_variables_by_device(&self, iddevice: i64) -> Result<Response> {
        self.call("GetVariablesByDevice", &[num("iddevice", iddevice)]).await
    }

    /// `GetVariablesByType` (see [`payload::variable_type`]). **live**
    pub async fn get_variables_by_type(&self, vtype: i64) -> Result<Response> {
        self.call("GetVariablesByType", &[num("type", vtype)]).await
    }

    // ------------------------------------------------------------------ programming (read)

    /// `GetAllCodeItems` — all programming, every event. **live**
    pub async fn get_code_items(&self) -> Result<Response> {
        self.call("GetAllCodeItems", &[]).await
    }

    /// `GetCodeItems` — one event's steps (what Composer reads when you click an event).
    /// An event with no steps answers `<codeitems/>`. **live**
    pub async fn get_event_code_items(&self, id_device: i64, id_event: i64) -> Result<Response> {
        self.call("GetCodeItems", &[num("iddevice", id_device), num("idevent", id_event)])
            .await
    }

    // ------------------------------------------------------------------ bindings (read)
    //
    // The ByClass / ByType / ByDeviceAndType reads return ONE side only: `isprovider` absent
    // or false = consumer bindings, true = provider bindings. Call both to get everything.

    /// `GetBindingsByDevice` — one device's connections (both sides). **live**
    pub async fn get_bindings_by_device(&self, iddevice: i64) -> Result<Response> {
        self.call("GetBindingsByDevice", &[num("iddevice", iddevice)]).await
    }

    /// `GetBindings` — every binding in the project in one reply (both sides). **live**
    pub async fn get_bindings(&self) -> Result<Response> {
        self.call("GetBindings", &[]).await
    }

    /// `GetBindingsByClass` (for example `HDMI`, `BUTTON_LINK`). One side only: `isprovider`
    /// `None`/`Some(false)` = consumers, `Some(true)` = providers. **live**
    pub async fn get_bindings_by_class(&self, bind_class: &str, isprovider: Option<bool>) -> Result<Response> {
        let mut ps = vec![Param::string("class", bind_class)];
        opt_provider(&mut ps, isprovider);
        self.call("GetBindingsByClass", &ps).await
    }

    /// `GetBindingsByType`. One side only, see [`Director::get_bindings_by_class`]. **live**
    pub async fn get_bindings_by_type(&self, btype: i64, isprovider: Option<bool>) -> Result<Response> {
        let mut ps = vec![num("type", btype)];
        opt_provider(&mut ps, isprovider);
        self.call("GetBindingsByType", &ps).await
    }

    /// `GetBindingsByDeviceAndType`. One side only. An unknown type answers
    /// `<data>Invalid binding type</data>`. **live**
    pub async fn get_bindings_by_device_and_type(
        &self,
        iddevice: i64,
        btype: i64,
        isprovider: Option<bool>,
    ) -> Result<Response> {
        let mut ps = vec![num("iddevice", iddevice), num("type", btype)];
        opt_provider(&mut ps, isprovider);
        self.call("GetBindingsByDeviceAndType", &ps).await
    }

    /// `GetNetworkBindings` — all network bindings. The optional `type` narrows by address
    /// type (measured live: 1 = SDDP/uuid entries only, 3 = ZigBee entries only, 2 = IP plus
    /// SDDP entries, 0 or absent = all). **live**
    pub async fn get_network_bindings(&self, addresstype: Option<i64>) -> Result<Response> {
        match addresstype {
            Some(t) => self.call("GetNetworkBindings", &[num("type", t)]).await,
            None => self.call("GetNetworkBindings", &[]).await,
        }
    }

    /// `GetNetworkBinding` — one network binding. **capture + live**
    pub async fn get_network_binding(&self, iddevice: i64, idbinding: i64) -> Result<Response> {
        self.call(
            "GetNetworkBinding",
            &[num("iddevice", iddevice), num("idbinding", idbinding)],
        )
        .await
    }

    /// `FindNetworkBinding` — look a network binding up by SDDP uuid and/or IP address.
    /// Empty or `None` values are not sent. **live**
    pub async fn find_network_binding(&self, uuid: Option<&str>, address: Option<&str>) -> Result<Response> {
        let mut ps = Vec::new();
        if let Some(u) = uuid.filter(|u| !u.is_empty()) {
            ps.push(Param::string("uuid", u));
        }
        if let Some(a) = address.filter(|a| !a.is_empty()) {
            ps.push(Param::string("address", a));
        }
        self.call("FindNetworkBinding", &ps).await
    }

    /// `GetNetworkBindingsByDevice`. **live**
    pub async fn get_network_bindings_by_device(&self, iddevice: i64) -> Result<Response> {
        self.call("GetNetworkBindingsByDevice", &[num("iddevice", iddevice)])
            .await
    }

    /// `GetNetworkConnections`. **live**
    pub async fn get_network_connections(&self) -> Result<Response> {
        self.call("GetNetworkConnections", &[]).await
    }

    /// `GetNetworkConnectionsByDevice`. **live**
    pub async fn get_network_connections_by_device(&self, iddevice: i64) -> Result<Response> {
        self.call("GetNetworkConnectionsByDevice", &[num("iddevice", iddevice)])
            .await
    }

    /// `GetNetworkServers`. **live**
    pub async fn get_network_servers(&self) -> Result<Response> {
        self.call("GetNetworkServers", &[]).await
    }

    // ------------------------------------------------------------------ discovery

    /// `GetDiscoveredDevices` (the "Discovered" tab). **live**
    pub async fn get_discovered_devices(&self) -> Result<Response> {
        self.call("GetDiscoveredDevices", &[]).await
    }

    /// `GetSDDPDevices`. `hidden = Some(true)` lists the hidden ones instead. **live**
    pub async fn get_sddp_devices(&self, hidden: Option<bool>) -> Result<Response> {
        match hidden {
            Some(h) => {
                self.call(
                    "GetSDDPDevices",
                    &[Param::new("hidden", "bool", if h { "1" } else { "0" })],
                )
                .await
            }
            None => self.call("GetSDDPDevices", &[]).await,
        }
    }

    /// `HideSDDPDevice` — hide or unhide a discovered device. **unverified-live**: the wire
    /// names `uuid` / `hide` are from the Director's handler; not run on the lab.
    pub async fn hide_sddp_device(&self, uuid: &str, hide: bool) -> Result<Response> {
        self.call(
            "HideSDDPDevice",
            &[
                Param::string("uuid", uuid),
                Param::new("hide", "bool", if hide { "1" } else { "0" }),
            ],
        )
        .await
    }

    /// `GetSSDPDevices`. **live**
    pub async fn get_ssdp_devices(&self) -> Result<Response> {
        self.call("GetSSDPDevices", &[]).await
    }

    /// `GetDDDPDevices`. **live**
    pub async fn get_dddp_devices(&self) -> Result<Response> {
        self.call("GetDDDPDevices", &[]).await
    }

    /// `GetPhysicalDevices`. **live**
    pub async fn get_physical_devices(&self) -> Result<Response> {
        self.call("GetPhysicalDevices", &[]).await
    }

    /// `GetDevicesByC4i` — devices made from one driver file. **live**
    pub async fn get_devices_by_c4i(&self, c4i_name: &str) -> Result<Response> {
        self.call("GetDevicesByC4i", &[Param::string("c4i_name", c4i_name)])
            .await
    }

    // ------------------------------------------------------------------ project settings (read)
    //
    // Live on the lab except get_timezones / get_date / get_time: real methods (no fault) that
    // answer an empty reply there, because the value comes from the System Manager relay.

    /// `GetLocale`. **live**
    pub async fn get_locale(&self) -> Result<Response> {
        self.call("GetLocale", &[]).await
    }

    /// `GetCountry`. **live**
    pub async fn get_country(&self) -> Result<Response> {
        self.call("GetCountry", &[]).await
    }

    /// `GetTimezone`. **live**
    pub async fn get_timezone(&self) -> Result<Response> {
        self.call("GetTimezone", &[]).await
    }

    /// `GetTimeZones` — the list of known zones. Empty on the lab.
    pub async fn get_timezones(&self) -> Result<Response> {
        self.call("GetTimeZones", &[]).await
    }

    /// `GetLatitude`. **live**
    pub async fn get_latitude(&self) -> Result<Response> {
        self.call("GetLatitude", &[]).await
    }

    /// `GetLongitude`. **live**
    pub async fn get_longitude(&self) -> Result<Response> {
        self.call("GetLongitude", &[]).await
    }

    /// `GetZipcode`. **live**
    pub async fn get_zipcode(&self) -> Result<Response> {
        self.call("GetZipcode", &[]).await
    }

    /// `GetDate`. Empty on the lab.
    pub async fn get_date(&self) -> Result<Response> {
        self.call("GetDate", &[]).await
    }

    /// `GetTime`. Empty on the lab.
    pub async fn get_time(&self) -> Result<Response> {
        self.call("GetTime", &[]).await
    }

    /// `GetSSLOnly`. **live**
    pub async fn get_ssl_only(&self) -> Result<Response> {
        self.call("GetSSLOnly", &[]).await
    }

    /// `GetLocalAddress` — the controller's own address. **live**
    pub async fn get_local_address(&self) -> Result<Response> {
        self.call("GetLocalAddress", &[]).await
    }

    /// `GetControllerDisabled`. **live**
    pub async fn get_controller_disabled(&self) -> Result<Response> {
        self.call("GetControllerDisabled", &[]).await
    }

    /// `GetPrimaryControllerLimited`. **live**
    pub async fn get_primary_controller_limited(&self) -> Result<Response> {
        self.call("GetPrimaryControllerLimited", &[]).await
    }

    /// `GetProxyIDs` — proxy sub-items of devices:
    /// `<ids><iditem id=".."><proxy name=".." type="..">ID</proxy>`. The ids go as an XML
    /// list; with no ids the reply is empty. **live**
    pub async fn get_proxy_ids(&self, ids: &[i64]) -> Result<Response> {
        if ids.is_empty() {
            self.call("GetProxyIDs", &[]).await
        } else {
            self.call("GetProxyIDs", &[Param::raw("items", ids_xml(ids))]).await
        }
    }

    /// `GetDevicesByInterface` — device ids that implement a Director interface:
    /// `<devices><id>..</id></devices>`. The GUID is matched as an exact string (some are
    /// registered with braces, some without). **live** with
    /// [`Director::SYSMAN_INTERFACE_GUID`].
    pub async fn get_devices_by_interface(&self, guid: &str) -> Result<Response> {
        self.call("GetDevicesByInterface", &[Param::string("GUID", guid)]).await
    }

    /// `GetUUIDToDeviceIdMap`. **live**
    pub async fn get_uuid_to_deviceid_map(&self) -> Result<Response> {
        self.call("GetUUIDToDeviceIdMap", &[]).await
    }

    /// `GetTimers`. **live**
    pub async fn get_timers(&self) -> Result<Response> {
        self.call("GetTimers", &[]).await
    }

    // ------------------------------------------------------------------ devices / agents

    /// `IdentifyDevice`: the Director waits for this device to announce itself (press its identify button). `kind` is
    /// the first kind the driver looks for, `others` a `<search_types>` list with the rest. **capture**: with the
    /// device alone it answers success and does not wait; that it waits it says with `OnDevicePreIdentify`.
    /// One call per user click, never in a loop.
    pub async fn identify_device(&self, iddevice: i64, kind: &str, others: &str, idbinding: i64) -> Result<Response> {
        self.call("IdentifyDevice", &[num("iddevice", iddevice), Param::string("type", kind), Param::raw("types", others), num("idbinding", idbinding)]).await
    }

    /// `CancelIdentify`: stop waiting. `types`: a `<search_types>` list with every kind. The Director says
    /// `OnDeviceCancelIdentify`. **capture**
    pub async fn cancel_identify(&self, iddevice: i64, types: &str, address_type: i64) -> Result<Response> {
        self.call("CancelIdentify", &[num("iddevice", iddevice), Param::raw("types", types), num("addresstype", address_type)]).await
    }

    /// `SendToSysman` — relay to the controller's System Manager through the Director.
    /// **unverified-live**: the wire param is `commands` (an XML list, embedded as is); the
    /// inner XML shape still needs a capture. A refusal (`Bad parameters`) comes back as
    /// plain body text, so [`Response::fault`] does not see it.
    pub async fn send_to_sysman(&self, commands_xml: &str) -> Result<Response> {
        self.call("SendToSysman", &[Param::raw("commands", commands_xml)]).await
    }

    /// `GetBindingsByDevice` for every item of the project, as `(device id, reply)` pairs.
    /// One call per item, so it is slow: [`Director::get_bindings`] gets the whole project
    /// in a single reply.
    pub async fn all_bindings(&self) -> Result<Vec<(i64, Response)>> {
        let items = self.get_items(None).await?;
        let ids: Vec<i64> = items
            .root
            .iter("item")
            .filter_map(|it| it.child_text("id"))
            .map(str::trim)
            .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
            .filter_map(|t| t.parse().ok())
            .collect();
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            out.push((id, self.get_bindings_by_device(id).await?));
        }
        Ok(out)
    }

    /// `SendToDevice` — send a driver command to a device and wait for the Director's reply.
    /// `params_xml` is zero or more [`payload::cmd_param`] strings. This is the control
    /// primitive: it does what the command says on the real device. **capture + live**
    pub async fn send_to_device(&self, iddevice: i64, command: &str, params_xml: &str) -> Result<Response> {
        let data = payload::simple_command(command, params_xml);
        self.call("SendToDevice", &[num("iddevice", iddevice), Param::raw("data", data)])
            .await
    }

    /// `SendToDeviceAsync`, sent the way the Python client does (`async_=True`): the request
    /// still asks for a reply; the device's answer arrives as an `OnDataToUI` event.
    pub async fn send_to_device_async(&self, iddevice: i64, command: &str, params_xml: &str) -> Result<Response> {
        let data = payload::simple_command(command, params_xml);
        self.call(
            "SendToDeviceAsync",
            &[num("iddevice", iddevice), Param::raw("data", data)],
        )
        .await
    }

    /// `SendToDeviceAsync` the way Composer sends it: marked `async="True"`, so the Director
    /// sends no reply at all and the result arrives as an `OnDataToUI` event. **capture**
    pub fn send_to_device_no_reply(&self, iddevice: i64, command: &str, params_xml: &str) -> Result<()> {
        let data = payload::simple_command(command, params_xml);
        self.send_no_reply(
            "SendToDeviceAsync",
            &[num("iddevice", iddevice), Param::raw("data", data)],
        )
    }

    /// `PIP`: tells every navigator (touch screens, apps) that the project changed, so they read it again. What Composer
    /// sends for File > Refresh Navigators: no parameters, `async="True"`, so no reply. The controller raises
    /// `project_version` of item 1 by one and sends `OnPIP`. **capture**
    pub fn refresh_navigators(&self) -> Result<()> {
        self.send_no_reply("PIP", &[])
    }

    /// `SendToDeviceUsingC4i` — send a command to the device(s) of one driver file instead of
    /// an id. **live** (`control4_agent_scheduler.c4i` + `GET_ALL_ENTRIES` returned the same
    /// entries as `SendToDevice(100100)`).
    pub async fn send_to_device_using_c4i(&self, c4i_name: &str, command: &str, params_xml: &str) -> Result<Response> {
        let data = format!(
            "<devicecommand><command>{}</command><params>{params_xml}</params></devicecommand>",
            crate::xml::esc(command)
        );
        self.call(
            "SendToDeviceUsingC4i",
            &[Param::string("c4i_name", c4i_name), Param::raw("data", data)],
        )
        .await
    }

    /// An agent UI request (Scheduler, Advanced Lighting, ...): `SendToDevice` to the agent's
    /// device id with a bare `<devicecommand>`. `params` are `(name, value)` pairs sent as
    /// `STRING` values; an XML value is escaped inside. **live** (read and write)
    pub async fn agent_request(&self, id_agent: i64, command: &str, params: &[(&str, &str)]) -> Result<Response> {
        let data = agent_command(command, params);
        self.call("SendToDevice", &[num("iddevice", id_agent), Param::raw("data", data)])
            .await
    }

    // ------------------------------------------------------------------ schedules

    /// All Scheduler entries (`GET_ALL_ENTRIES`): `<entries><entry>..`. **live**
    pub async fn get_schedules(&self) -> Result<Response> {
        self.agent_request(SCHEDULER_AGENT, "GET_ALL_ENTRIES", &[]).await
    }

    /// One Scheduler entry (`GET_ENTRY`, param `EVENT_ID`). **live**
    pub async fn get_schedule(&self, event_id: i64) -> Result<Response> {
        self.agent_request(SCHEDULER_AGENT, "GET_ENTRY", &[("EVENT_ID", &event_id.to_string())])
            .await
    }

    /// Create a Scheduler entry (`ADD_ENTRY`, param `ENTRY_XML`). `entry_xml` is an `<entry>`
    /// with `<eventid>0</eventid>`; see [`payload::ScheduleEntry`]. **live** (add, read back,
    /// delete)
    pub async fn add_schedule(&self, entry_xml: &str) -> Result<Response> {
        self.agent_request(SCHEDULER_AGENT, "ADD_ENTRY", &[("ENTRY_XML", entry_xml)])
            .await
    }

    /// Change a Scheduler entry (`MODIFY_ENTRY`); `entry_xml` keeps its real `<eventid>`.
    pub async fn modify_schedule(&self, entry_xml: &str) -> Result<Response> {
        self.agent_request(SCHEDULER_AGENT, "MODIFY_ENTRY", &[("ENTRY_XML", entry_xml)])
            .await
    }

    /// Delete a Scheduler entry (`DELETE_ENTRY`, param `EVENT_ID`). **live**
    pub async fn delete_schedule(&self, event_id: i64) -> Result<Response> {
        self.agent_request(SCHEDULER_AGENT, "DELETE_ENTRY", &[("EVENT_ID", &event_id.to_string())])
            .await
    }

    // ------------------------------------------------------------------ scenes

    /// Item id of a named agent (an item of type 9), for example `Advanced Lighting`.
    /// The Scheduler is always [`Director::SCHEDULER_AGENT`].
    pub async fn find_agent_id(&self, name: &str) -> Result<Option<i64>> {
        let items = self.get_items(None).await?;
        let id = items
            .root
            .iter("item")
            .find(|it| it.child_text("type") == Some("9") && it.child_text("name").unwrap_or("") == name)
            .and_then(|it| it.child_text("id"))
            .and_then(|t| t.trim().parse().ok());
        Ok(id)
    }

    /// Summary of every Advanced Lighting scene (`GET_SCENE_LIST`). **live**
    pub async fn get_scene_list(&self, id_agent: i64) -> Result<Response> {
        self.agent_request(id_agent, "GET_SCENE_LIST", &[]).await
    }

    /// The full editable `<AdvScene>` of one scene (`GET_SCENE`, param `SCENE_ID`). **live**
    pub async fn get_scene(&self, id_agent: i64, scene_id: i64) -> Result<Response> {
        self.agent_request(id_agent, "GET_SCENE", &[("SCENE_ID", &scene_id.to_string())])
            .await
    }

    /// Write a scene (`EDIT_SCENE`, param `SCENE_XML`). `scene_xml` is an `<AdvScene>` tree,
    /// normally [`Response::body_raw`] of [`Director::get_scene`] with your edits.
    /// **live** (as a no-op round trip)
    pub async fn edit_scene(&self, id_agent: i64, scene_xml: &str) -> Result<Response> {
        self.agent_request(id_agent, "EDIT_SCENE", &[("SCENE_XML", scene_xml)])
            .await
    }

    // ------------------------------------------------------------------ variables (write)

    /// `AddVariable` — returns the reply and the new variable id. Python defaults:
    /// `value = "0"`, `vtype = variable_type::NUMBER`, `readonly = false`, `description = ""`.
    /// **live**
    pub async fn add_variable(
        &self,
        name: &str,
        value: impl Display,
        vtype: i64,
        readonly: bool,
        description: &str,
    ) -> Result<(Response, Option<i64>)> {
        let r = self
            .call(
                "AddVariable",
                &[
                    Param::string("name", name),
                    Param::string("value", value.to_string()),
                    num("type", vtype),
                    Param::bool("readonly", readonly),
                    Param::string("description", description),
                ],
            )
            .await?;
        let id = r.ret_id();
        Ok((r, id))
    }

    /// `RemoveVariable` (param `idvariable`). **live**
    pub async fn remove_variable(&self, variable_id: i64) -> Result<Response> {
        self.call("RemoveVariable", &[num("idvariable", variable_id)]).await
    }

    /// `RenameVariable`. **live**
    pub async fn rename_variable(&self, variable_id: i64, name: &str) -> Result<Response> {
        self.call(
            "RenameVariable",
            &[num("idvariable", variable_id), Param::string("name", name)],
        )
        .await
    }

    /// `ModifyVariable` — set a variable's value and/or its description. The Director reads
    /// only `idvariable`, `value` and `description`; a `None` is not sent. **live**
    pub async fn modify_variable(
        &self,
        variable_id: i64,
        value: Option<&str>,
        description: Option<&str>,
    ) -> Result<Response> {
        let mut ps = vec![num("idvariable", variable_id)];
        if let Some(v) = value {
            ps.push(Param::string("value", v));
        }
        if let Some(d) = description {
            ps.push(Param::string("description", d));
        }
        self.call("ModifyVariable", &ps).await
    }

    // ------------------------------------------------------------------ programming (write)

    /// `AddCodeItem` — add one programming step; returns the reply and the new step id.
    /// Wire form from a live Composer capture. **capture + live**
    pub async fn add_code_item(&self, spec: &CodeItemSpec) -> Result<(Response, Option<i64>)> {
        let r = self
            .call(
                "AddCodeItem",
                &[
                    num("iddevice", spec.id_device),
                    num("idevent", spec.id_event),
                    num("idparentcodeitem", spec.id_parent),
                    num("idbeforecodeitem", if spec.id_before >= 0 { spec.id_before } else { 0 }),
                    num("idcreator", spec.id_creator),
                    num("type", spec.kind.as_i64()),
                    num("idcmdconddevice", spec.id_cmdcond_device),
                    Param::string("displayname", spec.display.as_str()),
                    Param::raw("cmdcond", spec.xml_codeitem.as_str()),
                ],
            )
            .await?;
        let id = r.ret_id();
        Ok((r, id))
    }

    /// On event (`id_device`, `id_event`), add an action that sends `command` to
    /// `target_device`. Python defaults: `params = ""`, `display = ""` (the command name is
    /// used), `id_parent = 0`, `owneridtype = ""`, `owneriditem = "-1"`.
    #[allow(clippy::too_many_arguments)]
    pub async fn program_command(
        &self,
        id_device: i64,
        id_event: i64,
        target_device: i64,
        command: &str,
        params: &str,
        display: &str,
        id_parent: i64,
        owneridtype: &str,
        owneriditem: &str,
    ) -> Result<(Response, Option<i64>)> {
        let mut spec = CodeItemSpec::new(
            id_device,
            id_event,
            cmd_payload(command, params, owneridtype, owneriditem),
        );
        spec.display = if display.is_empty() {
            command.to_string()
        } else {
            display.to_string()
        };
        spec.kind = CodeItemType::Action;
        spec.id_parent = id_parent;
        spec.id_cmdcond_device = target_device;
        self.add_code_item(&spec).await
    }

    /// Add an action that activates an Advanced Lighting scene when the event fires.
    /// (Adding the step does not activate the scene.) Empty `display` becomes
    /// `Activate scene N`.
    pub async fn program_scene(
        &self,
        id_device: i64,
        id_event: i64,
        agent_item_id: i64,
        scene_id: i64,
        display: &str,
        id_parent: i64,
    ) -> Result<(Response, Option<i64>)> {
        let mut spec = CodeItemSpec::new(id_device, id_event, scene_activate(scene_id, agent_item_id));
        spec.display = if display.is_empty() {
            format!("Activate scene {scene_id}")
        } else {
            display.to_string()
        };
        spec.kind = CodeItemType::Action;
        spec.id_parent = id_parent;
        spec.id_cmdcond_device = agent_item_id;
        self.add_code_item(&spec).await
    }

    /// Add an IF step that tests a variable. Nest steps under it with `id_parent` = the
    /// returned id. Python defaults: `op = "=="`, `vtype = "int"`; empty `display` becomes
    /// `If var N OP VALUE`.
    #[allow(clippy::too_many_arguments)]
    pub async fn program_if(
        &self,
        id_device: i64,
        id_event: i64,
        variable_id: i64,
        value: impl Display,
        var_device: i64,
        op: &str,
        vtype: &str,
        display: &str,
        id_parent: i64,
    ) -> Result<(Response, Option<i64>)> {
        let value = value.to_string();
        let mut spec = CodeItemSpec::new(id_device, id_event, var_condition(variable_id, &value, op, vtype));
        spec.display = if display.is_empty() {
            format!("If var {variable_id} {op} {value}")
        } else {
            display.to_string()
        };
        spec.kind = CodeItemType::If;
        spec.id_parent = id_parent;
        spec.id_cmdcond_device = var_device;
        self.add_code_item(&spec).await
    }

    /// Add an action that assigns a variable. Python defaults: `op = "="`, `vtype = "int"`;
    /// empty `display` becomes `var N OP VALUE`.
    #[allow(clippy::too_many_arguments)]
    pub async fn program_setvar(
        &self,
        id_device: i64,
        id_event: i64,
        variable_id: i64,
        value: impl Display,
        var_device: i64,
        op: &str,
        vtype: &str,
        display: &str,
        id_parent: i64,
    ) -> Result<(Response, Option<i64>)> {
        let value = value.to_string();
        let mut spec = CodeItemSpec::new(id_device, id_event, var_assign(variable_id, &value, op, vtype));
        spec.display = if display.is_empty() {
            format!("var {variable_id} {op} {value}")
        } else {
            display.to_string()
        };
        spec.kind = CodeItemType::Action;
        spec.id_parent = id_parent;
        spec.id_cmdcond_device = var_device;
        self.add_code_item(&spec).await
    }

    /// `UpdateCodeItemCommand` — replace the command and the label of an existing step.
    /// The label param here is `display` (not `displayname` as in `AddCodeItem`).
    /// Python defaults: `display = ""`, `id_codeitem_device = 0`. **live**
    pub async fn update_code_item(
        &self,
        id_device: i64,
        id_event: i64,
        id_codeitem: i64,
        xml_data: &str,
        display: &str,
        id_codeitem_device: i64,
    ) -> Result<Response> {
        self.call(
            "UpdateCodeItemCommand",
            &[
                num("iddevice", id_device),
                num("idevent", id_event),
                num("idcodeitem", id_codeitem),
                num("idcodeitemdevice", id_codeitem_device),
                Param::string("display", display),
                Param::raw("cmdcond", xml_data),
            ],
        )
        .await
    }

    /// `MoveCodeItem` — move a step inside its event. `id_new_parent` 0 = top level;
    /// `id_before` 0 = append at the end, otherwise insert before that step. **live**
    pub async fn move_code_item(
        &self,
        id_device: i64,
        id_event: i64,
        id_codeitem: i64,
        id_new_parent: i64,
        id_before: i64,
    ) -> Result<Response> {
        self.call(
            "MoveCodeItem",
            &[
                num("iddevice", id_device),
                num("idevent", id_event),
                num("idcodeitem", id_codeitem),
                num("idnewparentcodeitem", id_new_parent),
                num("idbeforecodeitem", id_before),
            ],
        )
        .await
    }

    /// `UpdateCodeItemCreator` — set a step's `<creator>` (the agent or device that owns it;
    /// 0 = user). **live**
    pub async fn update_code_item_creator(
        &self,
        id_device: i64,
        id_event: i64,
        id_codeitem: i64,
        id_creator: i64,
    ) -> Result<Response> {
        self.call(
            "UpdateCodeItemCreator",
            &[
                num("iddevice", id_device),
                num("idevent", id_event),
                num("idcodeitem", id_codeitem),
                num("idcreator", id_creator),
            ],
        )
        .await
    }

    /// `EnableCodeItem` — enable or disable one step. **live**
    pub async fn enable_code_item(
        &self,
        id_device: i64,
        id_event: i64,
        id_codeitem: i64,
        enable: bool,
    ) -> Result<Response> {
        self.call(
            "EnableCodeItem",
            &[
                num("iddevice", id_device),
                num("idevent", id_event),
                num("idcodeitem", id_codeitem),
                Param::bool("enable", enable),
            ],
        )
        .await
    }

    /// `RemoveCodeItem`. **live**
    pub async fn remove_code_item(&self, id_device: i64, id_event: i64, id_codeitem: i64) -> Result<Response> {
        self.call(
            "RemoveCodeItem",
            &[
                num("iddevice", id_device),
                num("idevent", id_event),
                num("idcodeitem", id_codeitem),
            ],
        )
        .await
    }

    // ------------------------------------------------------------------ bindings (write)

    /// `AddBinding` — connect a provider binding to a consumer binding. Wire form from a
    /// live Composer capture (all lowercase, the class param is named `class`).
    ///
    /// **Careful:** the controller rebuilds bindings and talks to the member devices. On the
    /// lab this hung the Director once. Never run it against the lab from tests.
    pub async fn add_binding(
        &self,
        prov_dev: i64,
        prov_bind: i64,
        cons_dev: i64,
        cons_bind: i64,
        bindclass: &str,
    ) -> Result<Response> {
        self.call(
            "AddBinding",
            &[
                num("idproviderdevice", prov_dev),
                num("idproviderbinding", prov_bind),
                num("idconsumerdevice", cons_dev),
                num("idconsumerbinding", cons_bind),
                Param::string("class", bindclass),
            ],
        )
        .await
    }

    /// `RemoveBinding` — a binding is removed from its CONSUMER side: `id_device` /
    /// `id_binding` are the consumer device and its binding id. **unverified-live**: the wire
    /// names `idconsumerdevice` / `idconsumerbinding` / `class` are read from the Director's
    /// handler and were never run on the lab. Read the bindings back.
    pub async fn remove_binding(&self, id_device: i64, id_binding: i64, binding_class: &str) -> Result<Response> {
        self.call(
            "RemoveBinding",
            &[
                num("idconsumerdevice", id_device),
                num("idconsumerbinding", id_binding),
                Param::string("class", binding_class),
            ],
        )
        .await
    }

    /// `AddNetworkBinding` — set a device's network address (Connections > Network).
    /// Proven on a sealed 4.3.0 for a device that announces itself: `type` 1, `address` = the uuid it
    /// announced, `searchtype` = its type. Read back through `GetNetworkBindingsByDevice` and the
    /// `deviceid` in `GetDiscoveredDevices`. Other values of `type` are not confirmed.
    /// Python default `search_type = ""`.
    pub async fn add_network_binding(
        &self,
        id_device: i64,
        network_binding_id: i64,
        address_type: i64,
        address: &str,
        search_type: &str,
    ) -> Result<Response> {
        self.call(
            "AddNetworkBinding",
            &[
                num("iddevice", id_device),
                num("networkbindingid", network_binding_id),
                num("type", address_type),
                Param::string("address", address),
                Param::string("searchtype", search_type),
            ],
        )
        .await
    }

    /// `RemoveNetworkBinding`. **unverified-live**: wire names `iddevice` /
    /// `networkbindingid` are read from the Director's handler.
    pub async fn remove_network_binding(&self, id_device: i64, network_binding_id: i64) -> Result<Response> {
        self.call(
            "RemoveNetworkBinding",
            &[num("iddevice", id_device), num("networkbindingid", network_binding_id)],
        )
        .await
    }

    // ------------------------------------------------------------------ items (write)

    /// `AddItem` — add a project item under a parent; returns the reply and the new id.
    /// `data` is a raw `<item>` template (see the `*_item_data` builders); Python default
    /// `id_agent = 0`. **capture + live**
    pub async fn add_item(
        &self,
        id_parent: i64,
        name: &str,
        item_type: i64,
        data: &str,
        id_agent: i64,
    ) -> Result<(Response, Option<i64>)> {
        let r = self
            .call(
                "AddItem",
                &[
                    num("idparent", id_parent),
                    Param::string("name", name),
                    num("type", item_type),
                    Param::raw("data", data),
                    num("idagent", id_agent),
                ],
            )
            .await?;
        let id = r.ret_id();
        Ok((r, id))
    }

    /// Add a room under a floor. `tag = None` makes a fresh tag. **live**
    pub async fn add_room(&self, id_floor: i64, name: &str, tag: Option<&str>) -> Result<(Response, Option<i64>)> {
        self.add_item(id_floor, name, item_type::ROOM, &room_item_data(tag), 0)
            .await
    }

    /// Add a site under the project (the project root is item 1). **live**
    pub async fn add_site(&self, name: &str, id_project: i64, tag: Option<&str>) -> Result<(Response, Option<i64>)> {
        self.add_item(id_project, name, item_type::SITE, &site_item_data(tag), 0)
            .await
    }

    /// Add a building under a site. **live**
    pub async fn add_building(&self, id_site: i64, name: &str, tag: Option<&str>) -> Result<(Response, Option<i64>)> {
        self.add_item(id_site, name, item_type::BUILDING, &building_item_data(tag), 0)
            .await
    }

    /// Add a floor under a building. **live**
    pub async fn add_floor(&self, id_building: i64, name: &str, tag: Option<&str>) -> Result<(Response, Option<i64>)> {
        self.add_item(id_building, name, item_type::FLOOR, &floor_item_data(tag), 0)
            .await
    }

    /// Not available, and it sends nothing. `AddAgent` is a Composer-side name, not a
    /// Director method (the lab answers "Unknown or invalid method"). Use
    /// [`Director::add_agent_item`] (`AddItem` with type 9).
    /// Always returns [`Error::Unsupported`].
    pub async fn add_agent(&self, _id_parent: i64, _name: &str, _item_type: i64) -> Result<(Response, Option<i64>)> {
        Err(Error::Unsupported(
            "AddAgent is not a Director method; add an agent with add_agent_item (AddItem, type 9)"
                .to_string(),
        ))
    }

    /// `AddDevice` — add a device from an installed driver under a room or floor.
    /// `driver_file` is the driver's FULL file name; `.c4i` is appended when it has neither
    /// extension (as in Python). The wire param depends on the kind of file: `c4i_name` for a
    /// `.c4i`, `c4z_name` for a `.c4z`. A `.c4z` sent as `c4i_name` is looked up as a `.c4i`
    /// and fails (verified on 4.3.0). The file must already be on the controller (see
    /// [`ControllerRest::put_driver`](crate::rest::ControllerRest::put_driver)).
    /// Returns the reply and the new device id (the `<protocol>` id of
    /// `<devices><protocol>559</protocol></devices>`; see [`Response::added_device_ids`]
    /// for all of them). **capture + live** (`c4i_name` on 3.4.2, `c4z_name` on 4.3.0)
    pub async fn add_device(&self, id_parent: i64, name: &str, driver_file: &str) -> Result<(Response, Option<i64>)> {
        let (param, file) = add_device_param(driver_file);
        let r = self
            .call(
                "AddDevice",
                &[
                    num("idparent", id_parent),
                    Param::string("name", name),
                    Param::string(param, file),
                ],
            )
            .await?;
        let id = r.added_device_id();
        Ok((r, id))
    }

    /// Add an agent to the project: `AddItem` with type 9 under the project root, the way
    /// the template builder of the Python engine does it (`AddAgent` is not a Director
    /// method). `item_xml` is `<item>` + the agent's `<itemdata>` (it must carry
    /// `<config_data_file>`, the agent's driver file) + optional `<state>`, `<devicedata>`
    /// and `<state_values>` + `</item>`, as copied from an exported project.
    /// Returns the reply and the new id. An agent the controller does not know, or already has, is
    /// answered with an id that then does not exist: read the item back. For the agents that are part
    /// of the controller only the exact name counts, not the file. **live** (all 23, 3.4.2 and 4.3.0)
    pub async fn add_agent_item(&self, id_project: i64, name: &str, item_xml: &str) -> Result<(Response, Option<i64>)> {
        if !item_xml.trim_start().starts_with("<item") {
            return Err(Error::Invalid("an agent is added from an <item>..</item> block".to_string()));
        }
        self.add_item(id_project, name, item_type::AGENT, item_xml, agent_number(name)).await
    }

    /// `EditItemName` — rename an item.
    pub async fn edit_item_name(&self, id_item: i64, name: &str) -> Result<Response> {
        self.call("EditItemName", &[num("iditem", id_item), Param::string("name", name)])
            .await
    }

    /// `EditItemData` — change an item's `<itemdata>`: what is in `data` is set, the rest
    /// stays as it was. To take a value away, send it empty. **live**
    pub async fn edit_item_data(&self, id_item: i64, data: &str) -> Result<Response> {
        self.call("EditItemData", &[num("iditem", id_item), Param::raw("data", data)])
            .await
    }

    /// `EditDeviceData` — same Director handler as `EditItemData`. The handler also reads
    /// `newname`, but on the lab that did not rename the item, so it is not sent; rename
    /// with [`Director::edit_item_name`]. **live**
    pub async fn edit_device_data(&self, id_item: i64, data: &str) -> Result<Response> {
        self.call("EditDeviceData", &[num("iditem", id_item), Param::raw("data", data)])
            .await
    }

    /// `RemoveItem` — delete an item and everything under it. **live**
    pub async fn remove_item(&self, id_item: i64) -> Result<Response> {
        self.call("RemoveItem", &[num("iditem", id_item)]).await
    }

    /// `MoveItem` — move an item under a new parent (wire: `iditem` / `idparent` /
    /// `idbeforeitem`). `id_before` 0 or -1 both append; Python default -1. **live**
    pub async fn move_item(&self, id_item: i64, new_parent: i64, id_before: i64) -> Result<Response> {
        self.call(
            "MoveItem",
            &[
                num("iditem", id_item),
                num("idparent", new_parent),
                num("idbeforeitem", id_before),
            ],
        )
        .await
    }

    // ------------------------------------------------------------------ lifecycle

    /// `SaveProject` — persist the running project on the controller.
    pub async fn save_project(&self) -> Result<Response> {
        self.call("SaveProject", &[]).await
    }

    /// The whole project as XML (`Upload` with `flags` 32, as Composer sends it): tree,
    /// programming, connections, settings, as one `<currentstate ..>..</currentstate>`
    /// element. Read only. With `flags` 0 an OS 3 project comes back with dead drivers, see
    /// [`mend_export`]. Driver files are NOT included, so a restore needs the same drivers
    /// on the controller.
    /// The reply is large (megabytes): `timeout` is how long to wait for it (`None` = at
    /// least 120 s). **live**
    pub async fn export_project(&self, timeout: Option<Duration>) -> Result<String> {
        let opts = RequestOptions {
            timeout: Some(timeout.unwrap_or_else(|| self.call_timeout().max(Duration::from_secs(120)))),
            ..RequestOptions::default()
        };
        let r = self.call_with("Upload", &[num("flags", 32)], &opts).await?;
        project_of_upload(&r.raw).map(str::to_string)
    }

    /// REPLACES the whole project (`Download` with `flags` 0 and the project XML) with the
    /// result of an earlier [`Director::export_project`]. Returns the export of what was
    /// there before, so it can be put back.
    ///
    /// Refuses unless `replace_everything` is true, and refuses a file that is not
    /// well-formed or is not an exported project before anything is sent. An old export is
    /// mended on the way ([`mend_export`]). Proven on sealed 4.3.0 and 3.4.2 controllers,
    /// with real projects; never run on a real system.
    pub async fn restore_project(&self, project_xml: &str, replace_everything: bool) -> Result<String> {
        if !replace_everything {
            return Err(Error::Invalid(
                "restore replaces the entire project; pass replace_everything = true".to_string(),
            ));
        }
        crate::xml::Element::parse(project_xml)
            .map_err(|e| Error::Invalid(format!("the project file is damaged: {e}")))?;
        if !project_xml.trim_start().starts_with("<currentstate") {
            return Err(Error::Invalid("not an exported project".to_string()));
        }
        let project_xml = mend_export(project_xml);
        let before = self.export_project(None).await?;
        let opts = RequestOptions {
            timeout: Some(self.call_timeout().max(Duration::from_secs(300))),
            ..RequestOptions::default()
        };
        let r = self
            .call_with(
                "Download",
                &[num("flags", 0), Param::raw("project", project_xml.as_ref())],
                &opts,
            )
            .await?;
        if let Some(fault) = r.fault() {
            return Err(Error::Fault {
                method: "Download".to_string(),
                message: fault.to_string(),
            });
        }
        Ok(before)
    }

    /// `New` — CLEARS the whole project (what Composer's File > New does). Refuses unless
    /// `clear_everything` is true. Used by the template builder on a controller that is
    /// meant to be rebuilt. **Never run on the lab: untested live from this crate** (run by
    /// the Python engine on the sealed 4.3.0 virtual Director).
    pub async fn new_project(&self, clear_everything: bool) -> Result<Response> {
        if !clear_everything {
            return Err(Error::Invalid(
                "New clears the entire project; pass clear_everything = true".to_string(),
            ));
        }
        self.call("New", &[]).await
    }

    /// `ExecuteCommand` — run an event's programming now (Composer's "Execute"). This fires
    /// real device commands; a disabled step does not run. **live**
    pub async fn execute_command(&self, id_device: i64, id_event: i64) -> Result<Response> {
        self.call(
            "ExecuteCommand",
            &[num("iddevice", id_device), num("idevent", id_event)],
        )
        .await
    }

    /// Old name for [`Director::execute_command`]. (`ExecuteEvent` is not a Director method.)
    pub async fn execute_event(&self, id_device: i64, id_event: i64) -> Result<Response> {
        self.execute_command(id_device, id_event).await
    }

    // ------------------------------------------------------------------ project settings (write)
    //
    // Wire names are the Director's own handler strings. Each was run on the lab only as a
    // no-op (read the value, set the same value, read it back), which shows the call is
    // accepted but cannot by itself prove a new value would be applied. set_locale is
    // stronger: the Director answered with an OnLocaleChanged event carrying the three values.
    // SetDate / SetTime are not wrapped.

    /// `SetLatitude`. Accepted live as a no-op.
    pub async fn set_latitude(&self, latitude: impl Display) -> Result<Response> {
        self.call("SetLatitude", &[Param::string("latitude", latitude.to_string())])
            .await
    }

    /// `SetLongitude`. Accepted live as a no-op.
    pub async fn set_longitude(&self, longitude: impl Display) -> Result<Response> {
        self.call("SetLongitude", &[Param::string("longitude", longitude.to_string())])
            .await
    }

    /// `SetCountry`. Accepted live as a no-op.
    pub async fn set_country(&self, country_code: &str, country_name: &str) -> Result<Response> {
        self.call(
            "SetCountry",
            &[
                Param::string("country_code", country_code),
                Param::string("country_name", country_name),
            ],
        )
        .await
    }

    /// `SetZipcode`. **unverified-live** beyond acceptance.
    pub async fn set_zipcode(&self, zipcode: &str) -> Result<Response> {
        self.call("SetZipcode", &[Param::string("zipcode", zipcode)]).await
    }

    /// `SetLocale`. **live** (the Director answered with an `OnLocaleChanged` event).
    pub async fn set_locale(&self, locale: &str, secondary_locale: &str, encoding: &str) -> Result<Response> {
        self.call(
            "SetLocale",
            &[
                Param::string("locale", locale),
                Param::string("secondary_locale", secondary_locale),
                Param::string("encoding", encoding),
            ],
        )
        .await
    }

    /// `SetTimezone` — an Olson name as `GetTimezone` returns it. The wire param is
    /// `Timezone`. Accepted live as a no-op.
    pub async fn set_timezone(&self, timezone: &str) -> Result<Response> {
        self.call("SetTimezone", &[Param::string("Timezone", timezone)]).await
    }

    /// `SetSSLOnly`. Accepted live as a no-op.
    pub async fn set_ssl_only(&self, ssl_only: bool) -> Result<Response> {
        self.call("SetSSLOnly", &[Param::bool("sslonly", ssl_only)]).await
    }
}

/// Agents that always have the same number. A Scheduler with any other one never answers.
fn agent_number(name: &str) -> i64 {
    match name {
        "Scheduler" => SCHEDULER_AGENT,
        "Email Notification" => 100113,
        "System Diagnostics" => 100115,
        "Update Manager" => 100116,
        "Remote Access" => 100117,
        "Z-Wave" => 100123,
        "Driver Update" => 100124,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::mend_export;

    #[test]
    fn an_old_export_gets_its_drivers_back() {
        let item = |of: &str, inner: &str| format!("<item><id>7</id><name>Lamp</name><itemdata><config_data_file>lamp.c4z</config_data_file></itemdata><state>&lt;a/&gt;</state>{of}<subitems>{inner}</subitems></item>");
        let part = |of: &str| format!("<item><id>8</id><itemdata><config_data_file>light_v2.c4i</config_data_file></itemdata>{of}</item>");
        let whole = |a: &str, b: &str| format!("<currentstate><systemitems><item><id>1</id><subitems>{}</subitems></item></systemitems></currentstate>", item(a, &part(b)));
        let good = whole("<c4i>lamp.c4z</c4i>", "<c4i>light_v2.c4i</c4i>");
        let old = whole("<devicedata><name>Lamp</name><config><devicedata><x/></devicedata></config></devicedata>", "<devicedata><name>Light</name></devicedata>");
        assert_eq!(mend_export(&old), good);
        assert_eq!(mend_export(&good), good, "a good one stays as it is");
        let cut = &old[..old.rfind("Light").unwrap()];
        assert_eq!(mend_export(cut), cut, "a damaged one too");
    }
}
