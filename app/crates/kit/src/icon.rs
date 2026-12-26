//! Icons, asked for by what they mean. They are glyphs of an embedded vector font, so they are
//! sharp at any size and cost nothing to draw.
use crate::theme::{colors, sizes};
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Response, RichText, Sense, Ui, vec2};
use egui_phosphor::regular as p;

macro_rules! icons {
    ($($name:ident $key:literal $glyph:ident $hue:ident;)*) => {
        /// What an icon stands for. The gallery (`--gallery`) shows them all.
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
        pub enum Icon { #[default] None, /// A name nobody knows: drawn as a question mark.
            Unknown, $($name),* }
        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$name),*];
            /// The name used by the ops (`"light"`, `"media-player"`).
            pub fn key(self) -> &'static str { match self { Icon::None => "", Icon::Unknown => "unknown", $(Icon::$name => $key),* } }
            /// From the name an op sent. An unknown name gives [`Icon::Unknown`].
            pub fn named(key: &str) -> Icon { match key { "" => Icon::None, $($key => Icon::$name,)* _ => Icon::Unknown } }
            pub fn glyph(self) -> &'static str { match self { Icon::None => "", Icon::Unknown => p::QUESTION, $(Icon::$name => p::$glyph),* } }
            /// The colour that goes with this kind of thing in trees and lists.
            pub fn hue(self) -> Color32 { let c = colors(); match self { Icon::None | Icon::Unknown => c.grey, $(Icon::$name => c.$hue),* } }
        }
    };
}

icons! {
    // places
    Project "project" CUBE red; Site "site" MAP_PIN orange; Building "building" HOUSE_LINE amber; Floor "floor" STACK teal; Room "room" DOOR green;
    // devices, as the ops name them
    Device "device" PUZZLE_PIECE grey; Proxy "proxy" CIRCLES_THREE grey; Light "light" LIGHTBULB amber; Dimmer "dimmer" SLIDERS_HORIZONTAL amber; Switch "switch" TOGGLE_LEFT amber; Fan "fan" FAN orange;
    Controller "controller" HARD_DRIVES red; Touchscreen "touchscreen" DEVICE_TABLET blue; Remote "remote" GAME_CONTROLLER blue; Keypad "keypad" GRID_NINE blue; Grid "grid" SQUARES_FOUR blue;
    Tv "tv" TELEVISION sky; Projector "projector" PROJECTOR_SCREEN sky; Receiver "receiver" EQUALIZER purple; Amplifier "amplifier" SPEAKER_HIFI purple; Speaker "speaker" SPEAKER_HIGH purple; Mute "mute" SPEAKER_SLASH grey;
    Music "music" MUSIC_NOTES purple; MediaPlayer "media-player" MONITOR_PLAY sky; Disc "disc" DISC sky; Tuner "tuner" RADIO purple; Satellite "satellite" BROADCAST sky; Film "film" FILM_STRIP sky; Playlist "playlist" PLAYLIST purple; Album "album" VINYL_RECORD purple;
    Rewind "rewind" REWIND grey; FastForward "fast-forward" FAST_FORWARD grey;
    Thermostat "thermostat" THERMOMETER orange; Blinds "blinds" ROWS green; Fireplace "fireplace" FIRE orange; Pool "pool" SWIMMING_POOL sky; Water "water" DROP sky; Sprinkler "sprinkler" PLANT sky;
    Camera "camera" SECURITY_CAMERA teal; Doorstation "doorstation" BELL_RINGING teal; Lock "lock" LOCK_SIMPLE teal; Unlock "unlock" LOCK_SIMPLE_OPEN amber; Security "security" SHIELD_CHECK teal; Sensor "sensor" PULSE teal; Motion "motion" PERSON_SIMPLE_WALK teal; Garage "garage" GARAGE teal; Relay "relay" LIGHTNING teal;
    Network "network" SHARE_NETWORK blue; Zigbee "zigbee" GRAPH teal; Wifi "wifi" WIFI_HIGH blue; Agent "agent" ROBOT purple; Driver "driver" PACKAGE blue; Outlet "outlet" PLUG amber; Hub "hub" NETWORK blue;
    DimmerModule "dimmer-module" FADERS amber; Module010v "module-0-10v" WAVE_SINE amber; RelayModule "relay-module" LIGHTNING_A amber; SlotPanel "slot-panel" COLUMNS amber; PowerSupply "power-supply" BATTERY_CHARGING amber; NetworkSwitch "network-switch" TREE_VIEW blue;
    VideoSwitch "video-switch" SHUFFLE sky; AudioSwitch "audio-switch" ARROWS_SPLIT purple; Recorder "recorder" FILM_REEL teal; Screen "screen" PRESENTATION sky; Heater "heater" THERMOMETER_HOT orange; Gate "gate" DOOR_OPEN teal; Computer "computer" DESKTOP grey; Printer "printer" PRINTER grey; Storage "storage" HARD_DRIVE grey; Intercom "intercom" HEADSET teal;
    // the screens
    AreaPlan "area-plan" BLUEPRINT sky; AreaSystem "area-system" TREE_STRUCTURE blue; AreaConnections "area-connections" PLUGS_CONNECTED green; AreaMedia "area-media" PLAY_CIRCLE orange; AreaAgents "area-agents" ROBOT purple; AreaProgramming "area-programming" CODE sky;
    AreaNavigator "area-navigator" DEVICE_MOBILE teal; AreaTools "area-tools" WRENCH amber; AreaDrivers "area-drivers" PACKAGE blue; AreaFind "area-find" BINOCULARS amber; Book "book" BOOK_OPEN_TEXT blue;
    // programming
    Event "event" LIGHTNING amber; Command "command" ARROW_RIGHT green; Conditional "conditional" QUESTION blue; Else "else" ARROW_ELBOW_DOWN_RIGHT orange; Loop "loop" REPEAT red; Break "break" ARROW_LINE_RIGHT red; Halt "halt" STOP_CIRCLE red; Delay "delay" HOURGLASS_MEDIUM teal; Comment "comment" HASH grey;
    Variable "variable" FUNCTION purple; Macro "macro" STACK_SIMPLE purple; Scene "scene" SPARKLE amber; Timer "timer" TIMER teal; Scheduler "scheduler" CALENDAR_DOTS blue; Bool "bool" TOGGLE_RIGHT purple; Text "string" TEXT_T purple; Number "number" HASH_STRAIGHT purple;
    Notification "notification" BELL amber; Email "email" ENVELOPE_SIMPLE blue; Sunrise "sunrise" SUN_HORIZON orange; Sun "sun" SUN amber; Moon "moon" MOON purple; Clock "clock" CLOCK teal; Voice "voice" MICROPHONE purple; Announcement "announcement" MEGAPHONE amber; Color "palette" PALETTE red;
    // connections
    Hdmi "hdmi" MONITOR sky; AudioOut "audio" WAVEFORM purple; Ir "ir" CELL_SIGNAL_HIGH red; Serial "serial" TERMINAL grey; Ethernet "ethernet" NETWORK blue; Contact "contact" PLUGS teal; Power "power" POWER green; Control "control" SLIDERS blue; Bind "bind" LINK green; Unbind "unbind" LINK_BREAK red;
    // things to do
    Add "add" PLUS blue; Remove "remove" MINUS grey; Delete "delete" TRASH red; Edit "edit" PENCIL_SIMPLE grey; Rename "rename" TEXTBOX grey; Copy "copy" COPY grey; Cut "cut" SCISSORS grey; Paste "paste" CLIPBOARD_TEXT grey; Duplicate "duplicate" COPY_SIMPLE grey;
    Undo "undo" ARROW_U_UP_LEFT grey; Redo "redo" ARROW_U_UP_RIGHT grey; Save "save" FLOPPY_DISK blue; Open "open" FOLDER_OPEN amber; Folder "folder" FOLDER amber; File "file" FILE grey; Export "export" EXPORT grey; Download "download" DOWNLOAD_SIMPLE blue; Upload "upload" UPLOAD_SIMPLE blue;
    Refresh "refresh" ARROWS_CLOCKWISE grey; Sync "sync" ARROWS_CLOCKWISE green; Search "search" MAGNIFYING_GLASS grey; Filter "filter" FUNNEL_SIMPLE grey; Sort "sort" ARROWS_DOWN_UP grey; Close "close" X grey; Check "check" CHECK green; More "more" DOTS_THREE_VERTICAL grey; Grip "grip" DOTS_SIX_VERTICAL grey;
    Up "up" ARROW_UP grey; Down "down" ARROW_DOWN grey; Left "left" CARET_LEFT grey; Right "right" CARET_RIGHT grey; Expand "expand" CARET_RIGHT grey; Collapse "collapse" CARET_DOWN grey; Indent "indent" TEXT_INDENT grey; Outdent "outdent" TEXT_OUTDENT grey;
    Play "play" PLAY green; Pause "pause" PAUSE amber; Stop "stop" STOP red; Record "record" RECORD red; Restart "restart" ARROW_CLOCKWISE grey; Previous "previous" SKIP_BACK grey; Next "next" SKIP_FORWARD grey;
    Settings "settings" GEAR_SIX grey; Connect "connect" PLUGS_CONNECTED green; Disconnect "disconnect" PLUGS red; Account "account" USER_CIRCLE blue; Login "login" SIGN_IN blue; Logout "logout" SIGN_OUT grey; Backup "backup" ARCHIVE blue; Restore "restore" CLOCK_COUNTER_CLOCKWISE amber; History "history" CLOCK_COUNTER_CLOCKWISE grey;
    Log "log" LIST_MAGNIFYING_GLASS grey; Bug "bug" BUG red; Github "github" GITHUB_LOGO grey; Ai "ai" SPARKLE purple; Key "key" KEY amber; Lua "lua" BRACKETS_CURLY blue; Xml "xml" CODE_SIMPLE orange; Compare "compare" GIT_DIFF blue; Eye "eye" EYE grey; Hidden "hidden" EYE_SLASH grey; Target "target" CROSSHAIR blue; Jump "jump" ARROW_SQUARE_OUT blue; List "list" LIST_BULLETS grey; Table "table" TABLE grey; Sidebar "sidebar" SIDEBAR_SIMPLE grey; Star "star" STAR amber; Pin "pin" PUSH_PIN grey; Help "help" QUESTION grey; Keyboard "keyboard" KEYBOARD grey; Menu "menu" LIST grey;
    // how things are
    Ok "ok" CHECK_CIRCLE green; Info "info" INFO sky; Warning "warning" WARNING amber; Error "error" WARNING_CIRCLE red; Online "online" CIRCLE green; Offline "offline" CLOUD_SLASH red; Blocked "blocked" PROHIBIT red; Pending "pending" CIRCLE_NOTCH grey; Battery "battery" BATTERY_LOW amber; Cloud "cloud" CLOUD blue; Database "database" DATABASE grey; Phone "phone" DEVICE_MOBILE blue; Users "users" USERS blue; Image "image" IMAGE sky; Gauge "gauge" GAUGE teal; Empty "empty" TRAY grey; Attach "attach" PAPERCLIP grey;
}

impl Icon {
    /// The icon as text, to put inside a label or a button.
    pub fn text(self) -> RichText { RichText::new(self.glyph()).font(self.font(sizes().icon)) }
    pub fn font(self, size: f32) -> FontId { FontId::new(size, FontFamily::Name("icons".into())) }
    /// Paint it centred at `at`.
    pub fn paint(self, painter: &Painter, at: Pos2, size: f32, color: Color32) {
        if self != Icon::None { painter.text(at, Align2::CENTER_CENTER, self.glyph(), self.font(size), color); }
    }
    /// The filled version, for state (a lit light, a recording dot).
    pub fn paint_filled(self, painter: &Painter, at: Pos2, size: f32, color: Color32) {
        if self != Icon::None { painter.text(at, Align2::CENTER_CENTER, self.glyph(), FontId::new(size, FontFamily::Name("icons-fill".into())), color); }
    }
    /// The picture of an agent, by its driver file or its name. The same on every page.
    pub fn agent(driver: &str, name: &str) -> Icon {
        let t = format!("{driver} {name}").to_lowercase().replace([' ', '-', '_'], "");
        for (word, i) in [("advlighting", Icon::Scene), ("advancedlighting", Icon::Scene), ("scheduler", Icon::Scheduler), ("timer", Icon::Timer), ("variables", Icon::Variable), ("macro", Icon::Macro), ("custombutton", Icon::Keypad),
            ("backup", Icon::Backup), ("history", Icon::History), ("identity", Icon::Users), ("sessions", Icon::Speaker), ("videointercom", Icon::Phone), ("communication", Icon::Phone), ("remote", Icon::Cloud), ("access", Icon::Lock),
            ("announce", Icon::Announcement), ("email", Icon::Email), ("notification", Icon::Notification), ("wake", Icon::Moon), ("services", Icon::Users), ("audioscenes", Icon::Music), ("mediascenes", Icon::Music), ("screensaver", Icon::Image),
            ("uiconfig", Icon::Touchscreen), ("daylight", Icon::Sun), ("color", Icon::Color), ("voice", Icon::Voice), ("navigation", Icon::AreaNavigator), ("zwave", Icon::Wifi), ("update", Icon::Sync), ("diagnostics", Icon::Bug), ("analytics", Icon::Gauge), ("played", Icon::Playlist)] {
            if t.contains(word) { return i }
        }
        Icon::Agent
    }
    /// As a widget, in its own hue.
    pub fn show(self, ui: &mut Ui) -> Response { self.show_with(ui, sizes().icon, self.hue()) }
    pub fn show_with(self, ui: &mut Ui, size: f32, color: Color32) -> Response {
        let (r, resp) = ui.allocate_exact_size(vec2(size + 2.0, size + 2.0), Sense::hover());
        self.paint(ui.painter(), r.center(), size, color);
        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_go_both_ways_and_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for i in Icon::ALL { assert!(seen.insert(i.key()), "{} twice", i.key()); assert_eq!(Icon::named(i.key()), *i); assert!(!i.glyph().is_empty()) }
        assert_eq!(Icon::named("no such thing"), Icon::Unknown);
    }
    #[test]
    fn an_agent_looks_the_same_by_file_and_by_name() {
        for (file, name, i) in [("control4_agent_scheduler.c4i", "Scheduler", Icon::Scheduler), ("control4_agent_emailnotification.c4i", "Email Notification", Icon::Email), ("control4_agent_notification.c4i", "Push Notification", Icon::Notification),
            ("Z-Wave Scenes.c4i", "Z-Wave Scenes", Icon::Wifi), ("Update Manager.c4i", "Update Manager", Icon::Sync), ("control4_agent_remoteaccess.c4i", "Remote Access", Icon::Cloud), ("control4_agent_access.c4i", "Access", Icon::Lock), ("some_other.c4i", "Some Other", Icon::Agent)] {
            assert_eq!((Icon::agent(file, ""), Icon::agent("", name)), (i, i), "{name}");
        }
    }
    #[test]
    fn every_icon_the_ops_send_exists() {
        for k in ["project", "site", "building", "floor", "room", "agent", "light", "controller", "touchscreen", "remote", "tv", "receiver", "amplifier", "music", "media-player", "thermostat", "fan", "blinds", "camera", "doorstation", "lock", "security", "keypad", "sensor", "grid", "zigbee", "network", "device"] {
            assert_ne!(Icon::named(k), Icon::Unknown, "{k}");
        }
    }
}
