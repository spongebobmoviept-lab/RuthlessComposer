//! The kinds of connections, with one colour for each on every screen that shows some.
use egui::Color32;
use kit::colors;

/// What runs over a connection.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Signal { Video, Audio, Network, Control, Buttons, Lights, Other }
impl Signal {
    pub const ALL: [Signal; 7] = [Signal::Video, Signal::Audio, Signal::Network, Signal::Control, Signal::Buttons, Signal::Lights, Signal::Other];
    pub fn name(self) -> &'static str { match self { Signal::Video => "Video", Signal::Audio => "Audio", Signal::Network => "Network", Signal::Control => "Control", Signal::Buttons => "Button Links", Signal::Lights => "Lights", Signal::Other => "Other" } }
    pub fn color(self) -> Color32 { let c = colors(); match self { Signal::Video => c.sky, Signal::Audio => c.purple, Signal::Network => c.teal, Signal::Control => c.orange, Signal::Buttons => c.green, Signal::Lights => c.amber, Signal::Other => c.grey } }
    pub fn about(self) -> &'static str { match self { Signal::Video => "HDMI and other pictures, from the player to the screen", Signal::Audio => "Sound, from the source to the room", Signal::Network => "What is on the home network and on Zigbee, and whether it answers", Signal::Control => "IR, serial, relays and contacts", Signal::Buttons => "Keypad buttons and what they switch", Signal::Lights => "Lights and the modules that dim them", Signal::Other => "Temperature, security and everything else" } }
    /// The class names come from the drivers: this looks for the words they are made of.
    pub fn of(class: &str, kind: &str) -> Signal {
        const WORDS: &[(Signal, &[&str])] = &[
            (Signal::Buttons, &["BUTTON_LINK", "KEYPAD"]),
            (Signal::Audio, &["RF_AM", "RF_FM", "RF_XM", "RF_SIRIUS", "RF_DAB"]),
            (Signal::Video, &["VIDEO", "HDMI", "COMPONENT", "COMPOSITE", "VGA", "DVI", "DISPLAYPORT", "HDBASET", "SDI", "RF_", "ONSCREEN", "AVSWITCH", "TV"]),
            (Signal::Audio, &["AUDIO", "STEREO", "DIGITAL_", "SPEAKER", "SUBWOOFER", "XLR", "DANTE"]),
            (Signal::Lights, &["LIGHT", "DIMMER", "PANEL_", "DIN_RAIL", "LUX_", "LOAD"]),
            (Signal::Control, &["IR_", "RS_", "RS2", "SERIAL", "485", "RELAY", "CONTACT", "TCP", "UDP"]),
        ];
        let c = class.to_uppercase();
        WORDS.iter().find(|(_, w)| w.iter().any(|w| c.contains(w))).map_or(match kind { "Video" => Signal::Video, "Audio" => Signal::Audio, _ => Signal::Other }, |x| x.0)
    }
    /// Lines of one group go on through a box: picture and sound go the same way through a receiver.
    pub fn group(self) -> u8 { match self { Signal::Video | Signal::Audio => 0, s => s as u8 } }
}
