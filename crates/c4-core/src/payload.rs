//! XML payload builders: device commands, programming steps, schedule entries and the
//! item templates `AddItem` needs. Same templates, byte for byte, as `c4director.py`.

use crate::xml::esc;
use std::fmt::Display;

/// Director `CodeItemType` values (the `type` of a programming step).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodeItemType {
    /// A command / action step (1).
    Action = 1,
    /// An IF / conditional step (2).
    If = 2,
    /// A WHILE / loop step (3). The number is assumed from the enum order, not captured.
    Loop = 3,
    /// An ELSE branch (4).
    Else = 4,
}

impl CodeItemType {
    /// Alias used by the Director's own enum.
    pub const COMMAND: CodeItemType = CodeItemType::Action;
    /// Alias used by the Director's own enum.
    pub const CONDITIONAL: CodeItemType = CodeItemType::If;
    /// Alias used by the Director's own enum.
    pub const WHILE: CodeItemType = CodeItemType::Loop;

    /// The wire number.
    pub fn as_i64(self) -> i64 {
        self as i64
    }
}

/// Wire `type` values of project items (confirmed by a live `AddItem` capture and by reads).
pub mod item_type {
    /// The project root.
    pub const PROJECT: i64 = 1;
    /// A site.
    pub const SITE: i64 = 2;
    /// A building.
    pub const BUILDING: i64 = 3;
    /// A floor.
    pub const FLOOR: i64 = 4;
    /// A driver (protocol) device.
    pub const DRIVER: i64 = 6;
    /// A proxy device.
    pub const PROXY: i64 = 7;
    /// A room.
    pub const ROOM: i64 = 8;
    /// An agent (Scheduler, Advanced Lighting, ...). Seen in reads; not in the Python `ItemType`.
    pub const AGENT: i64 = 9;
}

/// Director `VariableType` values (confirmed against the `type=` attributes of `GetVariables`).
pub mod variable_type {
    #![allow(missing_docs)]
    pub const STRING: i64 = 1;
    pub const NUMBER: i64 = 2;
    pub const FLOAT: i64 = 3;
    pub const BOOLEAN: i64 = 4;
    pub const LEVEL: i64 = 5;
    pub const STATE: i64 = 6;
    pub const DATE: i64 = 7;
    pub const TIME: i64 = 8;
    pub const ROOM: i64 = 9;
    pub const MEDIA: i64 = 10;
    pub const LIST: i64 = 11;
    pub const ULONG: i64 = 12;
    pub const XML: i64 = 13;
    pub const DEVICE: i64 = 14;
    pub const COLOR: i64 = 15;
}

/// Scheduler entry start offsets.
pub const SCHED_CLOCK: i64 = 0;
/// Start relative to sunrise.
pub const SCHED_SUNRISE: i64 = 1;
/// Start relative to sunset.
pub const SCHED_SUNSET: i64 = 2;
/// Repeat frequency: once.
pub const SCHED_ONCE: i64 = 0;
/// Repeat frequency: daily.
pub const SCHED_DAILY: i64 = 1;
/// Repeat frequency: weekly.
pub const SCHED_WEEKLY: i64 = 2;
/// Repeat frequency: monthly.
pub const SCHED_MONTHLY: i64 = 3;
/// Repeat frequency: yearly.
pub const SCHED_YEARLY: i64 = 4;

/// The Scheduler agent's device id. It is the same on every project.
pub const SCHEDULER_AGENT: i64 = 100100;

/// The inner `<devicecommand>` payload for `SendToDevice` (the `data` param).
///
/// `params_xml` is zero or more [`cmd_param`] strings. Defaults in the Python client:
/// `owneridtype = ""`, `owneriditem = "-1"`.
pub fn device_command(command: &str, params_xml: &str, owneridtype: &str, owneriditem: &str) -> String {
    format!(
        "<devicecommand owneridtype=\"{owneridtype}\" owneriditem=\"{owneriditem}\">\
         <command>{}</command><params>{params_xml}</params></devicecommand>",
        esc(command)
    )
}

/// A plain driver command with the default owner (`owneridtype=""`, `owneriditem="-1"`).
pub fn simple_command(command: &str, params_xml: &str) -> String {
    device_command(command, params_xml, "", "-1")
}

/// A `<devicecommand>` programming step (driver command). Same shape as [`device_command`].
pub fn cmd_payload(command: &str, params_xml: &str, owneridtype: &str, owneriditem: &str) -> String {
    device_command(command, params_xml, owneridtype, owneriditem)
}

/// One `<param>` of a stored device command, in the wire shape confirmed from live
/// programming: `<param><name>N</name><value type="TYPE"><static>V</static></value></param>`.
/// `vtype` is a Director value type token (`STRING`, `INTEGER`, `BOOLEAN`, `LEVEL`, `FLOAT`, ...).
/// The Python default is `STRING`.
pub fn cmd_param(name: &str, value: impl Display, vtype: &str) -> String {
    format!(
        "<param><name>{}</name><value type=\"{}\"><static>{}</static></value></param>",
        esc(name),
        esc(vtype),
        esc(&value.to_string())
    )
}

/// A variable-assignment action step, for example `{var} = 1`.
/// Python defaults: `op = "="`, `vtype = "int"`.
pub fn var_assign(variable_id: i64, value: impl Display, op: &str, vtype: &str) -> String {
    format!(
        "<devicecommand owneridtype=\"variable\" owneriditem=\"{variable_id}\" name=\"{}\">\
         <param name=\"value\" type=\"{vtype}\">{}</param></devicecommand>",
        esc(op),
        esc(&value.to_string())
    )
}

/// An IF-condition step that tests a variable, for example `If {var} == 1`.
/// Python defaults: `op = "=="`, `vtype = "int"`.
pub fn var_condition(variable_id: i64, value: impl Display, op: &str, vtype: &str) -> String {
    format!(
        "<deviceconditional owneridtype=\"variable\" owneriditem=\"{variable_id}\" name=\"{}\">\
         <param name=\"value\" type=\"{vtype}\">{}</param></deviceconditional>",
        esc(op),
        esc(&value.to_string())
    )
}

/// Activate an Advanced Lighting scene: `ACTIVATE_SCENE` with an integer `SCENE_ID`, owned by
/// the Advanced Lighting agent item. This only builds the XML; it activates nothing.
pub fn scene_activate(scene_id: i64, agent_item_id: i64) -> String {
    device_command(
        "ACTIVATE_SCENE",
        &cmd_param("SCENE_ID", scene_id, "INTEGER"),
        "agent",
        &agent_item_id.to_string(),
    )
}

/// The payload of an agent request (Scheduler, Advanced Lighting, ...), sent with
/// `SendToDevice` to the agent's device id. `params` are `(name, value)` pairs, each sent
/// as a `STRING` [`cmd_param`]. The command name is written as given.
pub fn agent_command(command: &str, params: &[(&str, &str)]) -> String {
    let pxml: String = params.iter().map(|(n, v)| cmd_param(n, v, "STRING")).collect();
    format!("<devicecommand><command>{command}</command><params>{pxml}</params></devicecommand>")
}

/// A Scheduler `<entry>`. `Default` gives the Python defaults: enabled, a clock start at
/// 12:00 (720 minutes), daily, every day, starting 1 Jan 2030, `event_id` 0 (= create).
///
/// An entry does not run before its start date (tested on 4.3.0), so one with the default date is asleep. Set
/// `start_date` for an entry that has to work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleEntry {
    /// Shown name of the entry.
    pub description: String,
    /// Whether the entry fires.
    pub enabled: bool,
    /// [`SCHED_CLOCK`], [`SCHED_SUNRISE`] or [`SCHED_SUNSET`].
    pub offset: i64,
    /// Minutes after midnight for a clock start, or +/- minutes from the sun event.
    pub offset_minutes: i64,
    /// [`SCHED_ONCE`] .. [`SCHED_YEARLY`].
    pub frequency: i64,
    /// Day bits: Sun 1, Mon 2, Tue 4, Wed 8, Thu 16, Fri 32, Sat 64 (127 = every day).
    pub daymask: i64,
    /// Repeat every `rate` periods.
    pub rate: i64,
    /// 0 creates a new entry; a real id modifies that entry.
    pub event_id: i64,
    /// Start date as (day, month, year).
    pub start_date: (i64, i64, i64),
    /// Randomize window in minutes.
    pub randomize: i64,
}

impl Default for ScheduleEntry {
    fn default() -> Self {
        ScheduleEntry {
            description: String::new(),
            enabled: true,
            offset: SCHED_CLOCK,
            offset_minutes: 720,
            frequency: SCHED_DAILY,
            daymask: 127,
            rate: 1,
            event_id: 0,
            start_date: (1, 1, 2030),
            randomize: 0,
        }
    }
}

impl ScheduleEntry {
    /// A default entry with this description.
    pub fn new(description: impl Into<String>) -> ScheduleEntry {
        ScheduleEntry {
            description: description.into(),
            ..ScheduleEntry::default()
        }
    }

    /// The `<entry>` XML for `ADD_ENTRY` / `MODIFY_ENTRY`.
    pub fn to_xml(&self) -> String {
        let (dd, mm, yy) = self.start_date;
        format!(
            "<entry><eventid>{}</eventid><description>{}</description>\
             <category/><enabled>{}</enabled><locked>False</locked>\
             <creatorid>0</creatorid><creatorstate/><hidden>False</hidden><user_hidden>False</user_hidden>\
             <start><offset>{}</offset><offset_minutes>{}</offset_minutes>\
             <start_date><start_day>{dd}</start_day><start_month>{mm}</start_month>\
             <start_year>{yy}</start_year><start_period>0</start_period><start_weekday>0</start_weekday>\
             </start_date><randomize>{}</randomize></start>\
             <repeat><frequency>{}</frequency><rate>{}</rate>\
             <daymask>{}</daymask></repeat></entry>",
            self.event_id,
            esc(&self.description),
            if self.enabled { "True" } else { "False" },
            self.offset,
            self.offset_minutes,
            self.randomize,
            self.frequency,
            self.rate,
            self.daymask,
        )
    }
}

/// Build a Scheduler `<entry>` (same as [`ScheduleEntry::to_xml`]).
pub fn build_schedule_entry(entry: &ScheduleEntry) -> String {
    entry.to_xml()
}

// Standard room end-point connections (captured from a live AddItem for a room).
const ROOM_CONNECTIONS: &str = "<connections>
<connection><id>1</id><connectionname>Video End-Point</connectionname><type>7</type><consumer>True</consumer><linelevel>False</linelevel><classes><class><classname>VIDEO_SELECTION</classname></class></classes></connection>
<connection><id>2</id><connectionname>Audio End-Point 1</connectionname><type>7</type><consumer>True</consumer><linelevel>False</linelevel><classes><class><classname>AUDIO_SELECTION</classname></class></classes></connection>
<connection><id>3</id><connectionname>Video's Audio End-Point 1</connectionname><type>7</type><consumer>True</consumer><linelevel>False</linelevel><classes><class><classname>AUDIO_SELECTION</classname></class></classes></connection>
<connection><id>4</id><connectionname>Video Volume 1</connectionname><type>7</type><consumer>True</consumer><linelevel>False</linelevel><classes><class><classname>AUDIO_VOLUME</classname></class></classes></connection>
<connection><id>5</id><connectionname>Audio Volume 1</connectionname><type>7</type><consumer>True</consumer><linelevel>False</linelevel><classes><class><classname>AUDIO_VOLUME</classname></class></classes></connection>
<connection><id>6</id><connectionname>On-Screen Device</connectionname><type>7</type><consumer>True</consumer><linelevel>False</linelevel><classes><class><classname>ONSCREEN_SELECTION</classname></class></classes></connection>
<connection><id>12</id><connectionname>Temperature</connectionname><type>7</type><consumer>True</consumer><linelevel>False</linelevel><classes><class><autobind>True</autobind><classname>TEMPERATURE</classname></class></classes></connection>
<connection><id>13</id><connectionname>Temperature Control</connectionname><type>7</type><consumer>True</consumer><linelevel>False</linelevel><classes><class><autobind>True</autobind><classname>TEMPERATURE_CONTROL</classname></class></classes></connection>
<connection><id>14</id><connectionname>Security System</connectionname><type>7</type><consumer>True</consumer><linelevel>False</linelevel><classes><class><autobind>True</autobind><classname>SECURITY_SYSTEM</classname></class></classes></connection>
<connection><id>15</id><connectionname>IR Input Control</connectionname><type>1</type><consumer>True</consumer><linelevel>False</linelevel><classes><class><classname>IR_IN</classname></class></classes></connection>
</connections>";

/// A fresh item tag: 32 lowercase hex characters of a random (version 4) UUID, the same
/// form as Python's `uuid.uuid4().hex`. Composer sends a new one for every item it adds.
pub fn new_tag() -> String {
    let mut b = [0u8; 16];
    openssl::rand::rand_bytes(&mut b).expect("the system random source works");
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The `data` template `AddItem` needs to create a room (type 8), captured live.
/// `tag = None` makes a fresh one.
pub fn room_item_data(tag: Option<&str>) -> String {
    let tag = tag.map(str::to_string).unwrap_or_else(new_tag);
    format!(
        "<item><itemdata><config_data_file>roomdevice.c4i</config_data_file>\
         <tag>{tag}</tag></itemdata><devicedata><version>3</version><driver>100000</driver>\
         {ROOM_CONNECTIONS}</devicedata></item>"
    )
}

fn location_item_data(large: &str, small: &str, tag: Option<&str>) -> String {
    let tag = tag.map(str::to_string).unwrap_or_else(new_tag);
    format!(
        "<item><itemdata><large_image>locations_lg\\{large}</large_image>\
         <small_image>locations_sm\\{small}</small_image>\
         <tag>{tag}</tag></itemdata></item>"
    )
}

/// `AddItem` data for a site (type 2).
pub fn site_item_data(tag: Option<&str>) -> String {
    location_item_data("site.gif", "site.gif", tag)
}

/// `AddItem` data for a building (type 3).
pub fn building_item_data(tag: Option<&str>) -> String {
    location_item_data("house.gif", "house.gif", tag)
}

/// `AddItem` data for a floor (type 4).
pub fn floor_item_data(tag: Option<&str>) -> String {
    location_item_data("main_first_floor.gif", "main_first_floor.gif", tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_command_shape() {
        assert_eq!(
            simple_command("GET_ENDPOINT_LIST", ""),
            "<devicecommand owneridtype=\"\" owneriditem=\"-1\"><command>GET_ENDPOINT_LIST</command><params></params></devicecommand>"
        );
        assert_eq!(
            device_command("A&B", "<x/>", "agent", "3"),
            "<devicecommand owneridtype=\"agent\" owneriditem=\"3\"><command>A&amp;B</command><params><x/></params></devicecommand>"
        );
    }

    #[test]
    fn cmd_param_shape() {
        assert_eq!(
            cmd_param("LEVEL", 50, "INTEGER"),
            "<param><name>LEVEL</name><value type=\"INTEGER\"><static>50</static></value></param>"
        );
        assert_eq!(
            cmd_param("ENTRY_XML", "<entry/>", "STRING"),
            "<param><name>ENTRY_XML</name><value type=\"STRING\"><static>&lt;entry/&gt;</static></value></param>"
        );
    }

    #[test]
    fn variable_steps() {
        assert_eq!(
            var_assign(450, 1, "=", "int"),
            "<devicecommand owneridtype=\"variable\" owneriditem=\"450\" name=\"=\"><param name=\"value\" type=\"int\">1</param></devicecommand>"
        );
        assert_eq!(
            var_condition(1001, 1, ">=", "int"),
            "<deviceconditional owneridtype=\"variable\" owneriditem=\"1001\" name=\"&gt;=\"><param name=\"value\" type=\"int\">1</param></deviceconditional>"
        );
    }

    #[test]
    fn scene_activate_shape() {
        assert_eq!(
            scene_activate(7, 3),
            "<devicecommand owneridtype=\"agent\" owneriditem=\"3\"><command>ACTIVATE_SCENE</command><params>\
             <param><name>SCENE_ID</name><value type=\"INTEGER\"><static>7</static></value></param></params></devicecommand>"
        );
    }

    #[test]
    fn agent_command_shape() {
        assert_eq!(
            agent_command("GET_ALL_ENTRIES", &[]),
            "<devicecommand><command>GET_ALL_ENTRIES</command><params></params></devicecommand>"
        );
        assert_eq!(
            agent_command("GET_ENTRY", &[("EVENT_ID", "12")]),
            "<devicecommand><command>GET_ENTRY</command><params><param><name>EVENT_ID</name>\
             <value type=\"STRING\"><static>12</static></value></param></params></devicecommand>"
        );
    }

    #[test]
    fn tags_look_like_uuid4_hex() {
        let t = new_tag();
        assert_eq!(t.len(), 32);
        assert!(t.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_eq!(&t[12..13], "4");
        assert_ne!(t, new_tag());
    }

    #[test]
    fn item_templates_carry_the_tag() {
        assert!(room_item_data(Some("abc")).contains("<tag>abc</tag>"));
        assert!(room_item_data(Some("abc")).contains("<connectionname>IR Input Control</connectionname>"));
        assert_eq!(
            floor_item_data(Some("t1")),
            "<item><itemdata><large_image>locations_lg\\main_first_floor.gif</large_image>\
             <small_image>locations_sm\\main_first_floor.gif</small_image><tag>t1</tag></itemdata></item>"
        );
    }
}
