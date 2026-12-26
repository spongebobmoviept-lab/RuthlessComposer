//! What each tab of a plan is for, in the program itself.
use crate::Tab;
use crate::wires::View;
use kit::{About, Icon};

const HOUSE: About = About {
    icon: Icon::Building, title: "House", what: "Every room of the plan with what stands in it. This is on paper: nothing here changes a controller.",
    when: "To add rooms and devices, or to give one its driver and its address.", example: "Press \"Add\", choose a TV, and type the room. Click a device to see everything about it.", get: "The list the project is made from.",
};
const CONNECTIONS: About = About {
    icon: Icon::AreaConnections, title: "Connections of the plan", what: "What is joined to what in this plan, on paper. The page Connections at the left has the same for the live house.",
    when: "Before a house is built, or to plan a change. When the house of this plan is connected, each new line can be made there too: you are asked first.",
    example: "On the Map, drag from the HDMI Out of a player to the HDMI 1 of a TV. In Control/AV, choose the TV and drag the player onto its input.", get: "The connections Load Project makes, and the cable list of the printouts.",
};
const PORTS: About = About {
    icon: Icon::Ethernet, title: "Ports and Outlets", what: "Which cable goes into which port of the switch and which outlet of the WattBox.",
    when: "For the people who pull and label the cables, and for you when something has to be restarted later.", example: "Click port 5 of the switch and type \"living tv\". With OvrC signed in, press \"What is really plugged in...\" and take it over.", get: "Port lists and labels for the printouts. The controller does not need them.",
};
const SCENES: About = About {
    icon: Icon::Scene, title: "Scenes", what: "A scene sets several lights with one button. Click one to change it, or a level to type another one.",
    when: "When one press should do more than one light: Goodnight, Movie, Welcome Home.", example: "Press \"Add a scene\", call it Goodnight, and set every light to 0.", get: "After loading they are in Agents, Advanced Lighting.",
};
const KEYPADS: About = About {
    icon: Icon::Keypad, title: "Keypads", what: "Every keypad as it hangs on the wall. Click a button to change what it does, its name, and what is engraved on it.",
    when: "To decide what each button does and what stands on it, before the engraving is ordered.", example: "Click the button Cans, set its Height to 2, and type \"Kitchen\" as the upper and \"Cans\" as the lower line of its engraving.", get: "Buttons that are programmed on the first day. With the house connected, \"Plan and house\" sends a change there and brings one back.",
};
const SCRIPTS: About = About {
    icon: Icon::AreaProgramming, title: "Programming", what: "What happens by itself in this plan. Say it in your own words and your AI writes it, or add it by hand.",
    when: "When something should happen at a time, when a door opens, or when somebody presses something.", example: "\"When the garage door stays open for ten minutes, send me a message.\"", get: "Schedules and scripts that Load Project puts under Programming and Agents.",
};
const BLUEPRINTS: About = About {
    icon: Icon::AreaPlan, title: "Blueprints", what: "The floor plans of the house, with every light, keypad and TV at its place.",
    when: "When there is a drawing: a PDF from the architect, a scan or a photo.", example: "Press \"Add a blueprint...\" or drop the file on this page. Then drag each device to where it goes.", get: "Drawings with numbers for the installers, and a home guide the customer can tap on.",
};
const RACK: About = About {
    icon: Icon::Controller, title: "Rack", what: "What stands where in the rack. It is for the printouts only.", when: "Before the rack is built, to see what fits.", example: "Press \"Fill it for me\", then drag a device to another space.", get: "A drawing of the rack for the people who build it.",
};
const PAPERS: About = About {
    icon: Icon::File, title: "Printouts", what: "Papers made from this plan: one set for the installers, one guide for the customer.", when: "Before the day on site, and when the house is handed over.", example: "Choose \"For the customer\", switch on what goes in, and press \"Save as a PDF...\".", get: "A PDF to print or to send.",
};
/// The tabs that say themselves what they are are not here.
pub fn of(tab: Tab, view: View) -> Option<&'static About> {
    Some(match tab {
        Tab::House => &HOUSE, Tab::Wires => if view == View::Ports { &PORTS } else { &CONNECTIONS }, Tab::Scenes => &SCENES, Tab::Keypads => &KEYPADS, Tab::Scripts => &SCRIPTS, Tab::Blueprints => &BLUEPRINTS, Tab::Racks => &RACK, Tab::Papers => &PAPERS,
        Tab::Sides | Tab::Points | Tab::Source | Tab::Text => return None,
    })
}
