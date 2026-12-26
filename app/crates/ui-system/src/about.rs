//! What every page of this area is for, in plain words, on the page itself.
use crate::detail::Tab;
use kit::{About, Icon};

const PLACE: About = About { icon: Icon::Network, title: "Project Settings", what: "Where the house is and how it shows times and temperatures.", when: "Right after you made the project, and when the sunset scenes come at a wrong time.", example: "Type the ZIP code. The town, the numbers and the time zone are offered with it.", get: "Sunrise, sunset and the weather fit the house. A new time zone restarts the controller, so that one asks first." };
const INFORMATION: About = About { icon: Icon::Info, title: "Information", what: "Who owns this house, who takes care of it, and your notes.", when: "When you hand the job over, or take over one of somebody else.", example: "Fill in mine puts your own company in every new project.", get: "It is saved in the project. OvrC keeps its own copy: what differs stands beside it." };
const LIGHTING: About = About { icon: Icon::Light, title: "Lighting Defaults", what: "The finish, colors and text size that every new dimmer and keypad starts with.", when: "Before you add the lights of a house.", example: "White keys, black text: set it once here.", get: "Devices that are there already stay as they are. The Engraving tab gives it to those too." };
const NETWORKS: About = About { icon: Icon::Lock, title: "Allowed Networks", what: "Which networks may reach the controller.", when: "Only when somebody must be kept out. Most houses leave it empty.", example: "Add this network puts in the one this computer is on.", get: "A network that is not in the list cannot reach the controller any more, also not with this program." };
const ENGRAVING: About = About { icon: Icon::Edit, title: "Engraving", what: "Every text on every key of the house, in one list.", when: "Before you order the engraved keys from Control4.", example: "Type the first line, press Enter for the next key. A | goes to the lower line.", get: "Order... saves the file that Control4 engraves from." };
const AV: About = About { icon: Icon::AudioOut, title: "Audio Video Devices", what: "What this room can watch and listen to, and what it plays through.", when: "A source is missing in the app, or a room has no sound.", example: "Set the Video End-Point to the TV, then connect the player to one of its inputs.", get: "Everything that reaches the room through the connections is listed by itself." };
const MENUS: About = About { icon: Icon::Menu, title: "Navigator", what: "What the people in this room see on their screens, and in which order.", when: "", example: "", get: "" };
const LIGHTS: About = About { icon: Icon::Light, title: "Lights of the group", what: "The lights that this one switches together.", when: "", example: "", get: "" };
const ZONES: About = About { icon: Icon::Lock, title: "Zones", what: "The doors, windows and sensors that the alarm panel told about.", when: "To give them names that people know, and to hide what nobody needs.", example: "Zone 7 becomes Kitchen Door.", get: "The names show up on touch screens and phones." };
const SCREENS: About = About { icon: Icon::Touchscreen, title: "UI Associations", what: "Which touch screens belong to this alarm partition.", when: "", example: "", get: "" };
const WEEK: About = About { icon: Icon::Clock, title: "Schedule", what: "When the thermostat goes to which temperature, day by day.", when: "", example: "Set Monday, then copy it to the other days.", get: "" };
const SHOWN: About = About { icon: Icon::Room, title: "Room Visibility", what: "In which rooms this device can be picked.", when: "It should not show up in a room, or it is missing in one.", example: "", get: "" };
const ADVANCED: About = About { icon: Icon::Settings, title: "Advanced", what: "The ids, files and code behind this device. For when something has to be looked into.", when: "", example: "", get: "" };
pub const FOUND: About = About { icon: Icon::Search, title: "Discovered", what: "What is on the network and could go into the project.", when: "A device is plugged in and has to be added.", example: "Press Scan, pick the TV, select its room in the tree and press Add.", get: "It is added with the driver that fits, at the address where it was found." };

/// The words for one tab of an item. The settings of a device are its driver's own: they need none.
pub fn of(tab: Tab, project: bool) -> Option<&'static About> {
    Some(match tab {
        Tab::Settings if project => &PLACE, Tab::Information => &INFORMATION, Tab::Lighting => &LIGHTING, Tab::Networks => &NETWORKS, Tab::Engraving => &ENGRAVING,
        Tab::Av => &AV, Tab::Menus => &MENUS, Tab::Group => &LIGHTS, Tab::Zones => &ZONES, Tab::Screens => &SCREENS, Tab::Week => &WEEK, Tab::Shown => &SHOWN, Tab::Advanced => &ADVANCED,
        Tab::First | Tab::Settings | Tab::Control => return None,
    })
}
/// The line on top of a page or a list.
pub fn line(ui: &mut egui::Ui, a: &About) { egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 1)).show(ui, |ui| a.line(ui)); }
