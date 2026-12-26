//! What stands on the line: the calls this program knows, the ones it never sends, the sign-in, and
//! OvrC's answers in plain words. `native/OVRC.md`, sections 2 to 4.

use crate::control4::{NewRegistration, Registration};
use crate::takeover::Change;
use c4_core::http::quote_plus;
use c4_ctx::{json, AreaError, AreaResult, Value};
use serde::{Deserialize, Serialize};

/// Where every call goes, and the only place the token and the key are sent to.
pub const API: &str = "api.ovrc.com";
/// Where the public web app lies. Only its own files are read there, without any secret.
pub const APP: &str = "app.ovrc.com";

/// The path of registering. Only `POST` passes [`gate`]; see `Way::register_again` for the one exception.
pub const REGISTRATION: &str = "v2/accounts/automation/registration";

/// A password, a token, a key or a code. It cannot be printed by accident.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);
impl Secret {
    pub fn new(s: impl Into<String>) -> Secret {
        Secret(s.into())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<hidden>")
    }
}

/// A customer, a location or a device: 24 hex characters.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Id(String);

fn is_id(s: &str) -> bool {
    s.len() == 24 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
/// The number of a waiting customer or of a Control4 account. Its real shape is not known: only what is safe inside of a path.
fn is_ext(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `externalId` and `externalAccountId`, for a path.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Ext(String);
impl Ext {
    pub fn new(s: &str) -> AreaResult<Ext> {
        if !is_ext(s) {
            return Err(AreaError::new(502, "strange_answer", "OvrC's number for this one looks different from what the program expects. Nothing was sent."));
        }
        Ok(Ext(s.to_string()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Display for Ext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Id {
    pub fn new(s: &str) -> AreaResult<Id> {
        let s = s.trim();
        if !is_id(s) {
            return Err(AreaError::bad_request("This is not an id of OvrC (24 letters and digits)."));
        }
        Ok(Id(s.to_string()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What to do with an outlet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    On,
    Off,
    Restart,
}

/// Whose network.
#[derive(Clone)]
pub enum Clients {
    Device(Id),
    Location(Id),
    Customer(Id),
}

/// Settings of a router, a hub, a device or a house that OvrC gives and takes in one piece, each over a path of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The addresses the router always gives to the same device.
    Reservations,
    /// The ranges it hands out.
    Ranges,
    Vlans,
    Firewall,
    Forwards,
    /// The line to the internet. Its read can hold the password of the provider.
    Internet,
    AutoRestart,
    /// The own network address of a device.
    Address,
    HubPorts,
    HubVlans,
    /// The two that belong to a house.
    Filter,
    Pro,
    // The rest of a WattBox (`takeover/watt.rs`).
    /// The addresses it pings, and which outlets it restarts when they do not answer.
    Hosts,
    /// How often it pings and how long it waits.
    HostTimes,
    /// Outlets by the clock.
    Timers,
    Battery,
    BatteryAlarm,
    Voltage,
    /// Its own open door in the house (telnet).
    Local,
    Buttons,
    Sensors,
    Alarms,
}
impl Part {
    pub fn path(self) -> &'static str {
        match self {
            Part::Reservations => "v1/router/dhcpreservations",
            Part::Ranges => "v1/router/dhcp",
            Part::Vlans => "v1/router/vlan",
            Part::Firewall => "v1/router/firewall",
            Part::Forwards => "v1/router/portforwarding",
            Part::Internet => "v2/router/wansettings",
            Part::AutoRestart => "v1/router/autorebootschedule",
            Part::Address => "v2/devices/networksettings",
            Part::HubPorts => "v1/hub/portscansettings",
            Part::HubVlans => "v1/hub/vlansettings",
            Part::Filter => "v1/locations/contentfiltering",
            Part::Pro => "v1/locations/prosettings",
            Part::Hosts => "v1/wattbox/websiteconfig",
            Part::HostTimes => "v1/wattbox/timeoutconfig",
            Part::Timers => "v1/wattbox/schedules",
            Part::Battery => "v1/wattbox/upsconfig",
            Part::BatteryAlarm => "v1/wattbox/upsalarmsettings",
            Part::Voltage => "v1/wattbox/voltagerange",
            Part::Local => "v1/wattbox/telnet",
            Part::Buttons => "v1/wattbox/custombuttonconfig",
            Part::Sensors => "v1/wattbox/sensordata",
            Part::Alarms => "v2/wattbox/triggeralarms",
        }
    }
    /// Whose it is: the field that names it.
    pub fn of(self) -> &'static str {
        if matches!(self, Part::Filter | Part::Pro) { "locationId" } else { "deviceId" }
    }
}

/// Everything of a Luma camera, a Luma recorder and a Luma bridge: the path, and the method that changes it. One line for each
/// change, also where two go over one path. What OvrC's page never sends is not in here.
macro_rules! luma {
    ($($name:ident $path:literal $reads:literal $change:literal)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Luma { $($name),* }
        impl Luma {
            #[cfg(test)]
            pub const ALL: &[Luma] = &[$(Luma::$name),*];
            pub fn path(self) -> &'static str {
                match self { $(Luma::$name => $path),* }
            }
            /// It can be asked for without changing anything.
            #[cfg(test)]
            pub fn reads(self) -> bool {
                match self { $(Luma::$name => $reads),* }
            }
            /// The method that changes it. Empty: nothing here changes it.
            pub fn change(self) -> &'static str {
                match self { $(Luma::$name => $change),* }
            }
        }
    };
}
luma! {
    // A recorder.
    Channels "v1/luma/channelsettings" true "PUT"
    OtherChannels "v1/nvrdvr/channelsettings" true "PUT"
    // By house, not by device.
    Cameras "v1/luma/cameralist" true ""
    State "v1/luma/devicestatus" true ""
    Disks "v1/luma/diskmanagement" true ""
    FormatDisk "v1/luma/formatdisk" false "PUT"
    Raid "v1/luma/raid" true "PUT"
    RaidSets "v1/luma/raidarray" true "PUT"
    RaidSetGone "v1/luma/raidarray" false "DELETE"
    RaidDisks "v1/luma/raidphysicaldisk" true ""
    RaidSpace "v1/luma/raiddiskmanagement" true ""
    Recording "v1/luma/recordersettings" true "POST"
    Push "v1/luma/pushnotifications" true "PUT"
    // Both.
    Clock "v1/luma/timesettings" true "PUT"
    // OvrC's page has no form that changes it.
    NetPorts "v1/luma/portconfig" true ""
    Users "v1/luma/activationusers" false "POST"
    UsersAgain "v1/luma/activationusersrecreate" false "POST"
    // A camera.
    Card "v1/luma/sdcardsettings" true "PUT"
    CardTimes "v1/luma/sdcardschedule" true "POST"
    FormatCard "v1/luma/formatsdcard" false "PUT"
    Stream "v1/luma/cameraconfigintchan" true "POST"
    Sound "v1/luma/cameraconfiguration" true "POST"
    Words "v1/luma/imageosdconfig" true "POST"
    Image "v1/luma/imagesettings" true "POST"
    ImageReset "v1/luma/imagesettingsdefault" false "PUT"
    Video "v1/luma/videoquality" true "PUT"
    Masks "v1/luma/videomask" true "PUT"
    // Never by POST: only PUT is proven for the three.
    Motion "v1/luma/activityzone" true "PUT"
    MotionTimes "v1/luma/activityzoneschedule" true "POST"
    Area "v1/luma/intrusionzone" true "PUT"
    AreaTimes "v1/luma/intrusionzoneschedule" true "POST"
    Line "v1/luma/linecrossing" true "PUT"
    LineTimes "v1/luma/linecrossingschedule" true "POST"
    Siren "v1/luma/audioalarm" true "PUT"
    SirenTimes "v1/luma/audioalarmschedule" true "POST"
    SirenTest "v1/luma/audioalarmtest" false "POST"
    SirenStop "v1/luma/audioalarmcancel" false "POST"
    Flash "v1/luma/lightalarm" true "PUT"
    FlashTimes "v1/luma/lightalarmschedule" true "POST"
    Flood "v1/luma/floodlight" true "PUT"
    // Turning.
    Turn "v1/luma/pantilt" false "PUT"
    Zoom "v1/luma/zoomfocus" false "PUT"
    Home "v1/luma/homeposition" true "PUT"
    Follow "v1/luma/smarttracking" true "PUT"
    FollowHome "v1/luma/trackguardinfo" false "PUT"
    Lock "v1/luma/ptzlock" true "PUT"
    Spots "v1/luma/presets" true "POST"
    SpotGone "v1/luma/presets" false "DELETE"
    SpotName "v1/luma/preset/rename" false "PUT"
    SpotHere "v1/luma/presets/position" false "PUT"
    SpotRun "v1/luma/presets/run" false "POST"
    Row "v1/luma/groups" true "PUT"
    RowGone "v1/luma/groups" false "DELETE"
    RowRun "v1/luma/groups/run" false "POST"
    RowStop "v1/luma/groups/stop" false "POST"
    Tours "v1/luma/patrol" true ""
    TourGone "v1/luma/patrol" false "DELETE"
    TourStart "v1/luma/patrol/start" false "POST"
    TourSave "v1/luma/patrol/save" false "POST"
    TourCancel "v1/luma/patrol/cancel" false "POST"
    TourRun "v1/luma/patrol/run" false "POST"
    TourStop "v1/luma/patrol/stop" false "POST"
    Paths "v2/luma/traces" true ""
    PathNew "v2/luma/trace" false "POST"
    PathChange "v2/luma/trace" false "PUT"
    PathGone "v2/luma/trace" false "DELETE"
    PathRun "v2/luma/trace/run" false "POST"
    PathStop "v2/luma/trace/stop" false "POST"
    Tasks "v1/luma/tasks" true "PUT"
    TasksGone "v1/luma/tasks" false "DELETE"
    TasksOn "v1/luma/taskstatus" true "PUT"
    // A bridge.
    BridgeSees "v1/lumabridge/detectionconfig" true "PUT"
    BridgeAreas "v1/lumabridge/regionsofinterest" true ""
    BridgeArea "v1/lumabridge/regionofinterest" true "PUT"
}
impl Luma {
    /// Whose it is: the field that names it.
    pub fn of(self) -> &'static str {
        if self == Luma::Cameras { "locationId" } else { "deviceId" }
    }
}

/// Entertainment, the customer's own app, your people, your company, and the rest (`native/OVRC-FULL.md`, slices 10 to 12):
/// one line for each call, with its method. Which fields go along stands with the pages in `takeover`.
macro_rules! rest {
    ($($name:ident $method:literal $path:literal)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Rest { $($name),* }
        impl Rest {
            #[cfg(test)]
            pub const ALL: &[Rest] = &[$(Rest::$name),*];
            pub fn method(self) -> &'static str {
                match self { $(Rest::$name => $method),* }
            }
            pub fn path(self) -> &'static str {
                match self { $(Rest::$name => $path),* }
            }
        }
    };
}
rest! {
    // The home amplifier.
    AmpStatus "GET" "v1/ryff/{id}/audio/status"
    AmpParts "GET" "v1/ryff/{id}/accessories"
    AmpQuality "GET" "v1/ryff/{id}/settings/audioQuality"
    AmpInputs "GET" "v1/ryff/{id}/settings/inputs"
    AmpOutputs "GET" "v1/ryff/{id}/settings/outputsV2"
    AmpRemote "GET" "v1/ryff/{id}/settings/irState"
    AmpEq "GET" "v1/ryff/{id}/settings/roomEQ"
    AmpSpeakers "GET" "v1/ryff/{id}/settings/speaker"
    AmpSub "GET" "v1/ryff/{id}/settings/sub"
    AmpTone "GET" "v1/ryff/{id}/settings/toneControl"
    AmpTriggers "GET" "v1/ryff/{id}/settings/triggers"
    SetQuality "PUT" "v1/ryff/{id}/settings/audioQuality"
    SetVolume "PUT" "v1/ryff/{id}/settings/outputs/volume"
    SetMost "PUT" "v1/ryff/{id}/settings/outputs/maxVolume"
    SetMuted "PUT" "v1/ryff/{id}/settings/outputs/muted"
    SetStart "PUT" "v2/ryff/{id}/settings/outputs/defaultVolume"
    SetOutDelay "PUT" "v1/ryff/{id}/settings/outputs/delay"
    SetMono "PUT" "v1/ryff/{id}/settings/outputs/monoSum"
    SetToneVolume "PUT" "v1/ryff/{id}/settings/outputs/testToneVolume"
    TestTone "PUT" "v1/ryff/{id}/settings/outputs/testToneEnabled"
    SetRoom "PUT" "v1/ryff/{id}/settings/outputs/room"
    SetPicture "PUT" "v1/ryff/{id}/settings/outputs/videoResolution"
    SetTrigger "PUT" "v1/ryff/{id}/settings/triggers"
    SetInGain "PUT" "v1/ryff/{id}/settings/inputs/gain"
    SetInDelay "PUT" "v1/ryff/{id}/settings/inputs/delay"
    SetInMode "PUT" "v1/ryff/{id}/settings/inputs/mode"
    SetInName "PUT" "v1/ryff/{id}/settings/inputs/name"
    SetArc "PUT" "v1/ryff/{id}/settings/inputs/hdmiarc"
    SetCec "PUT" "v1/ryff/{id}/settings/inputs/hdmicec"
    SetTvSound "PUT" "v1/ryff/{id}/settings/inputs/tvaudio"
    SetSpeakerGain "PUT" "v1/ryff/{id}/settings/speaker/gain"
    SetSpeakerAway "PUT" "v1/ryff/{id}/settings/speaker/distance"
    SetSpeaker "PUT" "v1/ryff/{id}/settings/speaker/currentPresetIndex"
    EqOn "PUT" "v1/ryff/{id}/settings/roomEQ/band/enabled"
    EqFreq "PUT" "v1/ryff/{id}/settings/roomEQ/band/freq"
    EqGain "PUT" "v1/ryff/{id}/settings/roomEQ/band/gain"
    EqQ "PUT" "v1/ryff/{id}/settings/roomEQ/band/q"
    EqPreset "PUT" "v1/ryff/{id}/settings/roomEQ/currentPresetIndex"
    EqInputs "PUT" "v1/ryff/{id}/settings/roomEQ/defaultDolbyMode"
    EqStreams "PUT" "v1/ryff/{id}/settings/roomEQ/defaultRyffDolbyMode"
    SubOn "PUT" "v1/ryff/{id}/settings/sub/enabled"
    SubGain "PUT" "v1/ryff/{id}/settings/sub/gain"
    SubPhase "PUT" "v1/ryff/{id}/settings/sub/phase"
    SubCrossFreq "PUT" "v1/ryff/{id}/settings/sub/crossover/freq"
    SubCrossType "PUT" "v1/ryff/{id}/settings/sub/crossover/type"
    SubBandOn "PUT" "v1/ryff/{id}/settings/sub/band/enabled"
    SubBandFreq "PUT" "v1/ryff/{id}/settings/sub/band/freq"
    SubBandGain "PUT" "v1/ryff/{id}/settings/sub/band/gain"
    SubBandQ "PUT" "v1/ryff/{id}/settings/sub/band/q"
    ToneOn "PUT" "v1/ryff/{id}/settings/toneControl/shelf/enabled"
    ToneFreq "PUT" "v1/ryff/{id}/settings/toneControl/shelf/freq"
    ToneGain "PUT" "v1/ryff/{id}/settings/toneControl/shelf/gain"
    ToneLoud "PUT" "v1/ryff/{id}/settings/toneControl/loudness"
    RemoteLearn "PUT" "v1/ryff/{id}/settings/irLearnArm"
    RemoteStop "PUT" "v1/ryff/{id}/settings/irLearnCancel"
    // The music mixer.
    MixAbout "GET" "v1/ebms/metadata"
    MixInputs "GET" "v1/ebms/inputs"
    MixInput "PUT" "v1/ebms/input"
    MixSensitivity "GET" "v1/ebms/inputsensitivity"
    SetSensitivity "PUT" "v1/ebms/inputsensitivity"
    MixRoute "GET" "v1/ebms/inputoutput"
    SetRoute "PUT" "v1/ebms/inputoutput"
    MixOutputs "GET" "v1/ebms/outputs"
    MixOutput "GET" "v1/ebms/output"
    SetOutput "PUT" "v1/ebms/output"
    MixOutputEq "GET" "v1/ebms/outputbiquad"
    SetOutputEq "PUT" "v1/ebms/outputbiquad"
    MixSources "GET" "v1/ebms/sources"
    MixSource "GET" "v1/ebms/source"
    SetSource "POST" "v1/ebms/source"
    MixSourceEq "GET" "v1/ebms/sourcebiquad"
    SetSourceEq "PUT" "v1/ebms/sourcebiquad"
    MixZones "GET" "v1/ebms/zones"
    SetZone "POST" "v1/ebms/zone"
    MixZoneEq "GET" "v1/ebms/zonebiquad"
    SetZoneEq "PUT" "v1/ebms/zonebiquad"
    MixMixes "GET" "v1/ebms/mixes"
    SetMix "POST" "v1/ebms/mix"
    MixPresets "GET" "v1/ebms/presets"
    MixPreset "GET" "v1/ebms/preset"
    SetPreset "PUT" "v1/ebms/preset"
    MixScenes "GET" "v1/ebms/scenes"
    SetScene "POST" "v1/ebms/scene"
    RunScene "POST" "v1/ebms/runscene"
    MixMessages "GET" "v1/ebms/messages"
    SetMessage "POST" "v1/ebms/messages"
    MessageStart "PUT" "v1/ebms/message/start"
    MessageStop "PUT" "v1/ebms/message/stop"
    MixFiles "GET" "v1/ebms/audiofiles"
    FileGone "DELETE" "v1/ebms/audiofiles"
    FileNew "POST" "v1/ebms/audiofiles"
    MixPriorities "GET" "v1/ebms/priorities"
    SetPriorities "POST" "v1/ebms/priorities"
    PriorityGone "DELETE" "v1/ebms/priority"
    MixRemote "GET" "v1/ebms/remote"
    SetRemote "POST" "v1/ebms/remote"
    MixBluetooth "GET" "v1/ebms/bluetooth"
    SetBluetooth "POST" "v1/ebms/bluetooth"
    MixRca "GET" "v1/ebms/rca"
    MixXlr "GET" "v1/ebms/xlr"
    SetXlr "POST" "v1/ebms/xlr"
    MixNoise "GET" "v1/ebms/spldatareadrate"
    SetNoise "POST" "v1/ebms/spldatareadrate"
    MixNoiseData "GET" "v1/ebms/spldata"
    MixNoiseMap "GET" "v1/ebms/splmaptozone"
    MixNoiseMeters "GET" "v1/ebms/spl"
    MixMoip "GET" "v1/ebms/moiprx"
    SetMixMoip "PUT" "v1/ebms/moiprx"
    MixMoipFrom "GET" "v1/ebms/moipsources"
    MixMoipTo "GET" "v1/ebms/moiptxs"
    MixSignIn "GET" "v1/ebms/credentials"
    SetMixSignIn "POST" "v1/ebms/credentials"
    MixKey "GET" "v1/ebms/networkkey"
    SetMixKey "PUT" "v1/ebms/networkkey"
    // Pictures over the network (MoIP).
    MoipSystem "GET" "v1/moip/system"
    MoipUnits "GET" "v1/moip/units"
    MoipUnit "GET" "v1/moip/unit"
    SetMoipUnit "PUT" "v1/moip/unit"
    MoipTvs "GET" "v1/moip/receivers"
    MoipSources "GET" "v1/moip/transmitters"
    MoipTv "GET" "v1/moip/group_rx"
    SetMoipTv "PUT" "v1/moip/group_rx"
    SetMoipSource "PUT" "v1/moip/group_tx"
    MoipWalls "GET" "v1/moip/vidwall"
    MoipWall "GET" "v1/moip/vidwalldetails"
    WallNew "POST" "v1/moip/vidwall"
    SetWall "PUT" "v1/moip/vidwall"
    WallGone "DELETE" "v1/moip/vidwall"
    MoipSound "GET" "v1/moip/audio_rx"
    SetMoipSound "PUT" "v1/moip/audio_rx"
    MoipChannel "GET" "v1/moip/audio_rx/channel"
    SetMoipChannel "PUT" "v1/moip/audio_rx/channel"
    MoipEq "GET" "v1/moip/audio_rx/mainbiquad"
    SetMoipEq "PUT" "v1/moip/audio_rx/mainbiquad"
    MoipSpeaker "GET" "v1/moip/speakerpreset"
    SetMoipSpeaker "PUT" "v1/moip/speakerpreset"
    MoipProfiles "GET" "v1/moip/audio_profiles_detail"
    ProfileNew "POST" "v1/moip/audio_profile"
    SetProfile "PUT" "v1/moip/audio_profile"
    MoipPicture "GET" "v1/moip/video_tx/preview"
    SpeakerList "GET" "v1/audio/speakers"
    SoundWords "GET" "v1/audio/metadata"
    MoipRule "GET" "v1/switch/getmoipacl"
    // A SunBrite TV.
    Tv "GET" "v1/sunbrite/status"
    TvInputs "GET" "v1/sunbrite/inputs"
    TvOutput "GET" "v1/sunbrite/output"
    TvPicture "GET" "v1/sunbrite/picturesettings"
    TvMute "POST" "v1/sunbrite/mute"
    TvMode "POST" "v1/sunbrite/picturemode"
    // The customer's own app.
    AppActs "GET" "v1/connect/activities"
    AppGear "GET" "v1/connect/devices"
    AppPeople "GET" "v1/connect/ovrcconnectusers"
    AppPerson "PUT" "v1/connect/ovrcconnectusers"
    AppAdd "POST" "v1/connect/adduser"
    AppAgain "POST" "v1/connect/inviteresend"
    AppGone "DELETE" "v1/connect/users"
    AppSignIn "GET" "v1/connect/users"
    SetAppSignIn "PUT" "v1/connect/users"
    Buttons "GET" "v1/connect/commands"
    ButtonNew "POST" "v1/connect/commands"
    ButtonSet "PUT" "v1/connect/commands"
    ButtonGone "DELETE" "v1/connect/commands"
    ButtonPlace "PUT" "v1/connect/commands/reorder"
    ButtonRun "POST" "v1/connect/commands/run"
    ButtonsOn "PUT" "v1/customers"
    // His plan.
    Plans "GET" "v1/systemsubscriptions"
    PlanNow "GET" "v1/systemsubscriptions/subscriptionPlan/{id}"
    PlanOld "GET" "v1/locations/{id}/legacy-subscriptions"
    PlanUp "GET" "v1/accounts/automation/legacy-upgrades/{id}"
    PlanUpSend "POST" "v1/accounts/automation/legacy-upgrades"
    PlanUpAgain "PATCH" "v1/accounts/automation/legacy-upgrades/{id}"
    PlanFour "POST" "v1/accounts/automation/x4-upgrades"
    HisData "POST" "v1/customers/data-requests"
    // Your people.
    People "GET" "v1/users"
    Groups "GET" "v1/groups"
    GroupReach "POST" "v1/customers/locationaccessread"
    GroupNew "POST" "v2/groups"
    GroupSet "PUT" "v2/groups"
    GroupGone "DELETE" "v1/groups"
    PersonFree "POST" "v1/users/addusercheck"
    PersonAgain "POST" "v1/users/resendinvite"
    PersonLink "GET" "v1/users/generateactivationlink"
    PersonSet "PUT" "v1/users"
    PersonGone "DELETE" "v1/users"
    OwnerNew "POST" "v1/users/transferownership"
    DealerLink "POST" "v1/accounts/dealermapping"
    DealerUnlink "DELETE" "v1/accounts/dealermapping"
    // You.
    MyChoices "GET" "v1/users/preferences"
    SetMyChoices "POST" "v1/users/preferences"
    Banners "GET" "v1/users/banners"
    BannerSeen "POST" "v1/users/banners"
    PasswordIs "POST" "v1/users/validatepassword"
    PasswordSet "POST" "v1/users/changepassword"
    PasswordLost "POST" "v1/users/forgotpassword"
    PasswordNew "POST" "v1/users/forgotpasswordcomplete"
    CodeSure "POST" "v1/users/mfaconfirmsettings"
    Terms "GET" "v1/termsofservice"
    Privacy "GET" "v1/privacypolicy"
    TermsYes "POST" "v1/users/accepttermsofservice"
    SignOut "POST" "v1/users/logout"
    // Your company.
    CompanySet "PUT" "v1/companies"
    CompanyHelp "GET" "v1/companies/supportprofiles"
    LogoSet "PUT" "v1/companies/logo"
    LogoGone "DELETE" "v1/companies/logo"
    Report "GET" "v1/reports/customers"
    ReportAge "GET" "v1/reports/customers/updateinfo"
    ReportFile "GET" "v1/reports/customers/download"
    // The rest of a house.
    Sites "GET" "v1/locations/linkedresources"
    SiteNew "POST" "v1/locations/linkedresources"
    SiteSet "PUT" "v1/locations/linkedresources"
    SiteGone "DELETE" "v1/locations/linkedresources"
    BulbsReady "GET" "v1/bulbs/prerequisites"
    BulbGroups "GET" "v1/bulbs/groups"
    BulbFlash "POST" "v1/bulbs/devices/flash"
    Lynk "GET" "v1/lynk/details"
    LynkNet "GET" "v1/lynk/network"
    LynkServices "GET" "v1/lynk/services"
    SetLynkNet "PUT" "v1/lynk/network"
    LutronPaired "GET" "v1/lutron/pairingstatus"
    LutronAway "POST" "v1/lutron/remoteaccess"
}
impl Rest {
    /// Everything but a look. Three only read although they are sent like a change.
    #[cfg(test)]
    pub fn changes(self) -> bool {
        self.method() != "GET" && !matches!(self, Rest::GroupReach | Rest::PersonFree | Rest::PasswordIs)
    }
    /// The path with what belongs into it. Whatever is not a number of OvrC does not pass [`gate`].
    fn target(self, on: &[String]) -> String {
        let mut on = on.iter();
        self.path().split('/').map(|p| if p.starts_with('{') { on.next().map_or("?", String::as_str) } else { p }).collect::<Vec<_>>().join("/")
    }
    pub fn line(self, on: &[String], ask: &[(&'static str, String)], body: Option<Value>) -> Line {
        let query: Vec<String> = ask.iter().map(|(k, v)| format!("{k}={}", quote_plus(v))).collect();
        let target = self.target(on);
        Line { method: self.method(), target: if query.is_empty() { target } else { format!("{target}?{}", query.join("&")) }, body }
    }
}

/// Everything this program can ask of OvrC. There is no call with a free path.
#[derive(Clone)]
pub enum Call {
    Me,
    Customers { offset: usize },
    LocationHeader(Id),
    Rooms(Id),
    Devices(Id),
    Device(Id),
    Notifications { offset: usize },
    OutletStatus(Id),
    OutletNames(Id),
    Controllers(Id),
    Director(Id),
    RegistrationInfo(Id),
    Account(Id),
    /// The dealer's Control4 accounts, by his dealer code.
    Accounts(Secret),
    /// OvrC's Reboot button. The name `reset` misleads: it is a restart, not a factory reset.
    Restart(Id),
    Outlet { device: Id, outlet: u32, to: Switch },
    /// Only `control4.rs` can make a [`Registration`], from a yes that was checked.
    Register(Registration),
    /// Registering without an account, which makes a new one. Another call on purpose, never one with a hole in it.
    RegisterNew(NewRegistration),
    // Taking a system over: the reads. `native/OVRC-TAKEOVER.md`, 4.1.
    DealerMappings,
    TakeoverStatus(Id),
    /// `origin`: a location, or nothing for the inventory. The MAC address stands in the address, so it is never logged.
    Find { mac: String, origin: Option<Id> },
    ConfirmStatus { mac: String, attempt: String },
    Inventory,
    /// The person's own record as a dealer. OvrC's page takes the dealer code out of what it reads about him, and the
    /// other reads of it do not have one.
    Dealer,
    /// The company. Its `accountNum` is what the page itself calls the dealer code when it counts its visitors.
    Companies,
    TimeZones,
    Providers,
    LocationOf { customer: Id, location: Id },
    /// The whole record of a location, as the form of OvrC's page reads it before it sends it back.
    Record { customer: Id, location: Id },
    Pending,
    Control4Customers,
    Needs(Id),
    AccountState(Id),
    HandoffState(Id),
    Discovered(Id),
    // The gear itself: the reads.
    /// The ports of a switch or router with their names, and the power they give.
    Ports(Id),
    PortPower(Id),
    /// OvrC's map of a house: what is plugged in where.
    Links(Id),
    DeviceActivities(Id),
    HouseActivities { location: Id, power: bool },
    Clients(Clients),
    /// From a device of the house to `host`.
    Ping { device: Id, host: String },
    Trace { device: Id, host: String },
    Dashboard(Id),
    CustomerCounts,
    NoticeCount,
    // Updates: the reads.
    /// The version a device has and the one it could get.
    Firmware(Id),
    /// The Control4 gear that goes along with an update of this controller.
    OsDevices(Id),
    /// What stands in the way of an update to this version.
    OsLimits { device: Id, version: String, url: String },
    /// How far an update of the Control4 OS is.
    OsRun(Id),
    /// Is there still room for one more cloud backup.
    CloudRoom(Id),
    // The network of a house: the reads.
    Part(Part, Id),
    Clock(Id),
    HubStatus(Id),
    // The rest of a WattBox.
    /// The WattBox pings these from inside the house: address and TCP or UDP.
    PingHosts { device: Id, hosts: Vec<(String, String)> },
    // The Wi-Fi of a house: the reads. `takeover/wifi.rs`.
    Radios(Id),
    /// The networks. `guest`: the other list, of which nobody knows yet whether a password stands in it.
    Nets { location: Id, guest: bool },
    /// One network with everything, its password too: for a person only, never logged and never kept in a file.
    NetOpen(Ext),
    WifiJob(Id),
    /// Groups of phones and tablets that can be paused. They belong to a customer.
    Profiles(Id),
    // Control of a house: the reads. `takeover/control.rs`.
    Routines(Id),
    RoutineGallery(Id),
    Routine { device: Id, routine: Ext },
    RoutineHistory(Id),
    Programs(Id),
    /// The log of one program of the controller.
    ProgramLog { device: Id, program: String },
    DirectorInfo(Id),
    /// Zigbee, Z-Wave and the state of the Director.
    ControlInfo(Id),
    BackupLast(Id),
    BackupClock(Id),
    HouseBackups(Id),
    HouseBackupClock(Id),
    /// What a command that goes on has said since the last time.
    CommandSays { device: Id, run: Ext },
    // Cameras: the reads. `takeover/luma.rs`.
    /// `more`: which channel, or which stream and which area.
    Luma { what: Luma, of: Id, more: Vec<(&'static str, i64)> },
    /// A picture of now. A look into somebody's home: only for a person who asked for it, and it is not kept.
    Picture { device: Id, channel: Option<i64> },
    BridgePicture { device: Id, stream: i64 },
    /// The sign-in of a recorder in clear. For a person only, never logged, never kept.
    RecorderSignIn { device: Id, location: Id, customer: Id },
    /// A look of the last three slices. `on`: what stands in the path; `ask`: what goes along; `body`: only for a POST that reads.
    Rest { what: Rest, on: Vec<String>, ask: Vec<(&'static str, String)>, body: Option<Value> },
    /// Everything of a takeover that changes something. Only [`crate::takeover`] can make one.
    Change(Change),
    Login { email: String, password: Secret },
    SendCode { action: Secret },
    VerifyCode { action: Secret, code: Secret },
}

/// Rows in one page of customers, and of notifications.
pub const CUSTOMERS: usize = 1000;
pub const NOTICES: usize = 200;

/// A call as it is sent.
pub struct Line {
    pub method: &'static str,
    /// Path and query, without the `/` in front.
    pub target: String,
    pub body: Option<Value>,
}
impl Line {
    pub fn post(path: impl Into<String>, body: Value) -> Line {
        Line { method: "POST", target: path.into(), body: Some(body) }
    }
    pub fn put(path: impl Into<String>, body: Value) -> Line {
        Line { method: "PUT", target: path.into(), body: Some(body) }
    }
    pub fn delete(target: impl Into<String>, body: Option<Value>) -> Line {
        Line { method: "DELETE", target: target.into(), body }
    }
    /// Method and path with `{id}` for every id, and the names of what goes along. Never a value.
    pub fn named(&self) -> (String, Vec<String>) {
        let shape = shape(self.method, &self.target).map_or("?", |k| k.1);
        let query = self.target.split_once('?').map_or("", |q| q.1);
        let mut names: Vec<String> = query.split('&').filter_map(|p| p.split('=').next()).filter(|n| !n.is_empty()).map(str::to_string).collect();
        names.extend(self.body.as_ref().map(field_names).unwrap_or_default());
        (format!("{} {shape}", self.method), names)
    }
}

/// A MAC address as OvrC's page writes it in every call: `AA:BB:CC:DD:EE:FF`. The bare form is only for comparing.
pub fn colons(mac: &str) -> String {
    mac.as_bytes().chunks(2).map(String::from_utf8_lossy).collect::<Vec<_>>().join(":")
}

/// The names of the fields in an answer or a body, never a value: `found.locations[].locationName`. A name that looks like
/// a value (an address, an id) is left out too.
pub fn field_names(v: &Value) -> Vec<String> {
    fn into(v: &Value, at: &str, depth: u8, out: &mut Vec<String>) {
        match v {
            Value::Object(m) if depth < 6 => {
                for (k, v) in m {
                    let plain = k.len() <= 40 && k.starts_with(|c: char| c.is_ascii_alphabetic()) && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                    let k = if plain && !(k.len() >= 12 && k.bytes().all(|b| b.is_ascii_hexdigit())) { k.as_str() } else { "(a name that looks like a value)" };
                    let name = if at.is_empty() { k.to_string() } else { format!("{at}.{k}") };
                    let before = out.len();
                    into(v, &name, depth + 1, out);
                    if out.len() == before && !out.contains(&name) && out.len() < 120 {
                        out.push(name);
                    }
                }
            }
            Value::Array(a) => a.iter().take(20).for_each(|v| into(v, &format!("{at}[]"), depth + 1, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    into(v, "", 0, &mut out);
    let mut seen = std::collections::HashSet::new();
    out.retain(|n| seen.insert(n.clone()));
    out
}

impl Call {
    pub fn line(&self) -> Line {
        let get = |target: String| Line { method: "GET", target, body: None };
        let post = |path: &str, body: Value| Line::post(path, body);
        match self {
            Call::Me => get("v1/users/me".into()),
            Call::Customers { offset } => get(format!("v2/customers?limit={CUSTOMERS}&includeDeviceCount=false&offset={offset}")),
            Call::LocationHeader(l) => get(format!("v1/locations/header?locationId={l}")),
            Call::Rooms(l) => get(format!("v1/locations/rooms?locationId={l}")),
            // `?locationId=` answers 200 without any row. Only the filter works.
            Call::Devices(l) => get(format!("v1/devices?filter={}&limit=5000&offset=0", quote_plus(&format!("locationId:{l}")))),
            Call::Device(d) => get(format!("v1/devices/details?deviceId={d}")),
            Call::Notifications { offset } => {
                get(format!("v2/users/notifications?sort={}&search=&limit={NOTICES}&offset={offset}&notifications_per_reference=true", quote_plus("time:desc")))
            }
            Call::OutletStatus(d) => get(format!("v1/wattbox/status?deviceId={d}")),
            Call::OutletNames(d) => get(format!("v1/wattbox/alloutletsconfig?deviceId={d}")),
            Call::Controllers(l) => get(format!("v1/automation/controllers?locationId={l}")),
            Call::Director(d) => get(format!("v1/control4/status?deviceId={d}")),
            Call::RegistrationInfo(d) => get(format!("v1/control4/registrationinfo?deviceId={d}")),
            Call::Account(l) => get(format!("v2/accounts/automation?locationId={l}")),
            Call::Accounts(code) => get(format!("v1/accounts?dCode={}", quote_plus(code.as_str()))),
            Call::Restart(d) => post("v1/devices/reset", json!({ "deviceId": d.as_str() })),
            Call::Outlet { device, outlet, to } => {
                let path = match to {
                    Switch::On => "v1/wattbox/outlet/on",
                    Switch::Off => "v1/wattbox/outlet/off",
                    Switch::Restart => "v1/wattbox/outlet/reset",
                };
                post(path, json!({ "deviceId": device.as_str(), "outlet": outlet }))
            }
            Call::Register(r) => post(REGISTRATION, r.body()),
            Call::RegisterNew(r) => post(REGISTRATION, r.body()),
            Call::DealerMappings => get("v1/accounts/dealermappings".into()),
            Call::TakeoverStatus(l) => get(format!("v1/locations/takeoverstatus?locationId={l}")),
            Call::Find { mac, origin } => get(format!("v3/devices/find?macAddress={}&searchOrigin={}", quote_plus(&colons(mac)), origin.as_ref().map_or("INVENTORY", Id::as_str))),
            Call::ConfirmStatus { mac, attempt } => get(format!("v1/devices/confirm/status?macAddress={}&attemptId={}", quote_plus(&colons(mac)), quote_plus(attempt))),
            // As OvrC's page asks for it, only more at once.
            Call::Inventory => get(format!("v1/devices/inventory?offset=0&limit={CUSTOMERS}&sort=name")),
            Call::Dealer => get("v1/users/me/dealer".into()),
            Call::Companies => get("v1/companies".into()),
            Call::TimeZones => get("v1/timezones".into()),
            // As OvrC's page asks for it, only more at once.
            Call::Providers => get(format!("v1/isp?offset=0&limit={CUSTOMERS}")),
            Call::LocationOf { customer, location } => get(format!("v2/locations?customerId={customer}&locationId={location}")),
            Call::Record { customer, location } => get(format!("v3/locations?includeCounts=false&customerId={customer}&locationId={location}")),
            Call::Pending => get(format!("v1/pending-customers?limit={CUSTOMERS}")),
            Call::Control4Customers => get("v1/control4/customers?includeRequiredAction=true&includeSubscriptions=true".into()),
            Call::Needs(l) => get(format!("v1/locations/{l}/account/required-action")),
            Call::AccountState(l) => get(format!("v1/locations/{l}/account-mappings/state")),
            Call::HandoffState(l) => get(format!("v1/accounts/automation/{l}/handoff-status")),
            Call::Discovered(l) => get(format!("v1/locations/{l}/discovered-devices")),
            Call::Ports(d) => get(format!("v1/networking/portconfig?deviceId={d}")),
            Call::PortPower(d) => get(format!("v1/switch/poesettings?deviceId={d}")),
            Call::Links(l) => get(format!("v1/locations/{l}/device-relationships")),
            // As for the devices: only the filter.
            Call::DeviceActivities(d) => get(format!("v1/devices/activities?filter={}&limit=100&offset=0", quote_plus(&format!("deviceId:{d}")))),
            Call::HouseActivities { location, power } => get(format!("v1/{}/activities?locationId={location}&maxActivities=250&activitiesTimeFrameInHours=48", if *power { "power" } else { "networking" })),
            Call::Clients(Clients::Device(d)) => post("v1/devices/networkclientlists", json!({ "deviceId": d.as_str() })),
            Call::Clients(Clients::Location(l)) => post("v1/locations/networkclientlists", json!({ "locationId": l.as_str() })),
            Call::Clients(Clients::Customer(c)) => post("v1/customers/networkclientlists", json!({ "customerId": c.as_str() })),
            Call::Ping { device, host } => post("v1/devices/pinghost", json!({ "deviceId": device.as_str(), "host": host })),
            Call::Trace { device, host } => post("v1/devices/traceroutehost", json!({ "deviceId": device.as_str(), "host": host, "resolve": false })),
            Call::Dashboard(l) => get(format!("v1/locations/dashboard?locationId={l}")),
            Call::CustomerCounts => get("v1/customers/counts".into()),
            Call::NoticeCount => get("v2/users/notifications/count".into()),
            Call::Firmware(d) => get(format!("v1/firmware?deviceId={d}")),
            Call::OsDevices(d) => get(format!("v1/control4/updatedevices?deviceId={d}")),
            Call::OsLimits { device, version, url } => get(format!("v2/control4/updaterestrictions?deviceId={device}&version={}&versionUrl={}", quote_plus(version), quote_plus(url))),
            Call::OsRun(d) => get(format!("v1/control4/{d}/osupdates/current")),
            Call::CloudRoom(d) => get(format!("v1/control4/backupavailable?deviceId={d}")),
            Call::Part(p, id) => get(format!("{}?{}={id}{}", p.path(), p.of(), if *p == Part::HubPorts { "&selection=CURRENT" } else { "" })),
            Call::Clock(d) => get(format!("v1/devices/timesettings?deviceId={d}")),
            Call::HubStatus(d) => get(format!("v1/hub/status?deviceId={d}")),
            Call::PingHosts { device, hosts } => {
                let all: Vec<Value> = hosts.iter().map(|(host, protocol)| json!({ "host": host, "protocol": protocol })).collect();
                post("v1/wattbox/pinghosts", json!({ "deviceId": device.as_str(), "timeout": 10, "addresses": all }))
            }
            Call::Radios(l) => get(format!("v1/cloudsettings/radios?locationId={l}")),
            Call::Nets { location, guest } => get(format!("v1/cloudsettings/{}?locationId={location}", if *guest { "guestssid" } else { "ssid" })),
            Call::NetOpen(n) => get(format!("v1/cloudsettings/ssid/details?cloudSsidTemplateId={n}")),
            Call::WifiJob(l) => get(format!("v1/wap/job/status?locationId={l}")),
            // Both spellings, as the page has them.
            Call::Profiles(c) => get(format!("v1/wirelessprofiles?customerID={c}&customerId={c}&limit=100")),
            Call::Routines(d) => get(format!("v1/control4/routines/{d}")),
            Call::RoutineGallery(d) => get(format!("v1/control4/routines/{d}/gallery")),
            Call::Routine { device, routine } => get(format!("v1/control4/routines/{device}/{routine}")),
            Call::RoutineHistory(d) => get(format!("v1/control4/{d}/history?filter={}&offset=0&limit=50", quote_plus("type:Routines Setup Changed,category:Routines"))),
            Call::Programs(d) => get(format!("v1/control4/services?deviceId={d}")),
            Call::ProgramLog { device, program } => get(format!("v1/control4/servicelog?deviceId={device}&serviceName={}", quote_plus(program))),
            Call::DirectorInfo(d) => get(format!("v1/control4/directorinfo?deviceId={d}")),
            Call::ControlInfo(d) => get(format!("v1/control4/info?deviceId={d}")),
            Call::BackupLast(d) => get(format!("v1/control4/backupinfo?deviceId={d}")),
            Call::BackupClock(d) => get(format!("v1/control4/backupschedule?deviceId={d}")),
            Call::HouseBackups(l) => get(format!("v1/control4/location-backup?locationId={l}")),
            Call::HouseBackupClock(l) => get(format!("v1/control4/location-backup/scheduled?locationId={l}")),
            Call::CommandSays { device, run } => get(format!("v1/control4/terminalcommand/subscription/poll?subscriptionId={run}&deviceId={device}")),
            Call::Luma { what, of, more } => get(format!("{}?{}={of}{}", what.path(), what.of(), more.iter().map(|(k, n)| format!("&{k}={n}")).collect::<String>())),
            // `channelId`: with another name OvrC gives the picture of the first camera, without an error.
            Call::Picture { device, channel } => get(format!("v1/luma/snapshot?deviceId={device}{}", channel.map(|c| format!("&channelId={c}")).unwrap_or_default())),
            Call::BridgePicture { device, stream } => get(format!("v1/lumabridge/snapshot?deviceId={device}&streamId={stream}")),
            Call::RecorderSignIn { device, location, customer } => get(format!("v1/luma/exposecredentials?deviceId={device}&locationId={location}&customerId={customer}")),
            Call::Rest { what, on, ask, body } => what.line(on, ask, body.clone()),
            Call::Change(c) => c.line(),
            Call::Login { email, password } => post("v1/users/login", json!({ "username": email, "password": password.as_str() })),
            // Nothing else: choosing how the code comes can need a check that is for browsers.
            Call::SendCode { action } => post("v1/users/mfasendtoken", json!({ "nextActionId": action.as_str() })),
            Call::VerifyCode { action, code } => post("v1/users/mfaverifytoken", json!({ "nextActionId": action.as_str(), "mfaCode": code.as_str(), "rememberDevice": true })),
        }
    }

    /// It changes something in a house. (The sign-in does not, but it is never repeated either.)
    pub fn changes(&self) -> bool {
        matches!(self, Call::Restart(_) | Call::Outlet { .. } | Call::Register(_) | Call::RegisterNew(_) | Call::Change(_))
    }
}

/// The second lock: method and path of every call in [`Call`], and nothing else.
pub const KNOWN: &[(&str, &str)] = &[
    ("GET", "v1/users/me"),
    ("GET", "v2/customers"),
    ("GET", "v1/locations/header"),
    ("GET", "v1/locations/rooms"),
    ("GET", "v1/devices"),
    ("GET", "v1/devices/details"),
    ("GET", "v2/users/notifications"),
    ("GET", "v1/wattbox/status"),
    ("GET", "v1/wattbox/alloutletsconfig"),
    ("GET", "v1/automation/controllers"),
    ("GET", "v1/control4/status"),
    ("GET", "v1/control4/registrationinfo"),
    ("GET", "v2/accounts/automation"),
    ("GET", "v1/accounts"),
    ("POST", "v1/devices/reset"),
    ("POST", "v1/wattbox/outlet/on"),
    ("POST", "v1/wattbox/outlet/off"),
    ("POST", "v1/wattbox/outlet/reset"),
    ("POST", "v1/users/login"),
    ("POST", "v1/users/mfasendtoken"),
    ("POST", "v1/users/mfaverifytoken"),
    // Taking a system over. Their first use is written into the log: see [`first_use`].
    ("GET", "v1/accounts/dealermappings"),
    ("POST", "v2/accounts/automation/registration"),
    ("GET", "v1/timezones"),
    ("GET", "v1/isp"),
    ("GET", "v1/locations/takeoverstatus"),
    ("GET", "v3/devices/find"),
    ("GET", "v1/devices/confirm/status"),
    ("GET", "v1/devices/inventory"),
    ("GET", "v2/locations"),
    ("GET", "v3/locations"),
    ("GET", "v1/users/me/dealer"),
    ("GET", "v1/companies"),
    ("GET", "v1/pending-customers"),
    ("GET", "v1/control4/customers"),
    ("GET", "v1/locations/{id}/account/required-action"),
    ("GET", "v1/locations/{id}/account-mappings/state"),
    ("GET", "v1/accounts/automation/{id}/handoff-status"),
    ("GET", "v1/locations/{id}/discovered-devices"),
    ("PUT", "v1/devices/takeover"),
    ("PUT", "v1/locations/takeoverfinish"),
    ("POST", "v3/customers"),
    ("POST", "v3/locations"),
    ("POST", "v1/pending-customers"),
    ("DELETE", "v1/pending-customers/{ext}"),
    ("DELETE", "v2/locations"),
    ("DELETE", "v2/customers"),
    ("DELETE", "v2/accounts/automation/registration"),
    ("POST", "v1/devices/confirm"),
    ("POST", "v1/devices/claim"),
    ("POST", "v1/devices/transfer"),
    ("POST", "v1/locations/scan"),
    ("POST", "v1/locations/{id}/account/required-action"),
    ("POST", "v1/control4/customers/{ext}/required-action"),
    ("POST", "v1/accounts/automation/handoff"),
    ("DELETE", "v2/accounts/automation/handoff"),
    // A new job from nothing.
    ("PUT", "v3/customers"),
    ("PUT", "v2/locations"),
    ("POST", "v1/control4/enabledirector"),
    // The gear itself: names, ports, what happened, who is on the network.
    ("GET", "v1/networking/portconfig"),
    ("GET", "v1/switch/poesettings"),
    ("GET", "v1/locations/{id}/device-relationships"),
    ("GET", "v1/devices/activities"),
    ("GET", "v1/networking/activities"),
    ("GET", "v1/power/activities"),
    ("GET", "v1/locations/dashboard"),
    ("GET", "v1/customers/counts"),
    ("GET", "v2/users/notifications/count"),
    // POSTs that only read.
    ("POST", "v1/devices/networkclientlists"),
    ("POST", "v1/locations/networkclientlists"),
    ("POST", "v1/customers/networkclientlists"),
    ("POST", "v1/devices/pinghost"),
    ("POST", "v1/devices/traceroutehost"),
    // The gear itself.
    ("PUT", "v1/devices"),
    ("PUT", "v1/devices/room"),
    ("PUT", "v2/devices/notifications"),
    ("PUT", "v1/locations/notifications"),
    ("PUT", "v1/customers/notifications"),
    ("POST", "v1/devices/webconnect"),
    ("PUT", "v1/wattbox/alloutletsconfig"),
    ("PUT", "v1/networking/portconfig"),
    ("POST", "v1/networking/cycleportpower"),
    ("POST", "v1/moip/rebootdevice"),
    ("POST", "v1/locations/speedtest"),
    ("POST", "v1/locations/pingtest"),
    ("POST", "v1/hub/forgetdevice"),
    ("GET", "v1/hub/getlogs"),
    ("POST", "v1/locations/{id}/relationship-sync"),
    ("PUT", "v2/users/notifications/ack"),
    // Updates.
    ("GET", "v1/firmware"),
    ("GET", "v1/control4/updatedevices"),
    ("GET", "v2/control4/updaterestrictions"),
    ("GET", "v1/control4/{id}/osupdates/current"),
    ("GET", "v1/control4/backupavailable"),
    ("POST", "v1/devices/firmwareupdate"),
    ("DELETE", "v1/devices/firmwareupdate"),
    ("POST", "v1/control4/{id}/osupdates"),
    ("POST", "v1/control4/{id}/osupdates/{ext}/cancel"),
    ("POST", "v1/control4/update"),
    ("DELETE", "v1/control4/update"),
    // The network of a house.
    ("GET", "v1/router/dhcpreservations"),
    ("GET", "v1/router/dhcp"),
    ("GET", "v1/router/vlan"),
    ("GET", "v1/router/firewall"),
    ("GET", "v1/router/portforwarding"),
    ("GET", "v2/router/wansettings"),
    ("GET", "v1/router/autorebootschedule"),
    ("GET", "v2/devices/networksettings"),
    ("GET", "v1/devices/timesettings"),
    ("GET", "v1/hub/status"),
    ("GET", "v1/hub/portscansettings"),
    ("GET", "v1/hub/vlansettings"),
    ("GET", "v1/locations/contentfiltering"),
    ("GET", "v1/locations/prosettings"),
    ("PUT", "v1/router/dhcpreservations"),
    ("PUT", "v1/router/dhcp"),
    ("PUT", "v1/router/vlan"),
    ("PUT", "v1/router/firewall"),
    ("PUT", "v1/router/portforwarding"),
    ("PUT", "v2/router/wansettings"),
    ("PUT", "v1/router/autorebootschedule"),
    ("PUT", "v2/devices/networksettings"),
    ("PUT", "v1/hub/portscansettings"),
    ("PUT", "v1/hub/vlansettings"),
    ("PUT", "v1/locations/contentfiltering"),
    ("PUT", "v1/locations/prosettings"),
    ("PUT", "v1/locations/{id}/disable-auto-claim"),
    ("PUT", "v1/switch/poesettings"),
    // The rest of a WattBox.
    ("GET", "v1/wattbox/websiteconfig"),
    ("GET", "v1/wattbox/timeoutconfig"),
    ("GET", "v1/wattbox/schedules"),
    ("GET", "v1/wattbox/upsconfig"),
    ("GET", "v1/wattbox/upsalarmsettings"),
    ("GET", "v1/wattbox/voltagerange"),
    ("GET", "v1/wattbox/telnet"),
    ("GET", "v1/wattbox/custombuttonconfig"),
    ("GET", "v1/wattbox/sensordata"),
    ("GET", "v2/wattbox/triggeralarms"),
    ("POST", "v1/wattbox/pinghosts"),
    ("PUT", "v1/wattbox/websiteconfig"),
    ("PUT", "v1/wattbox/timeoutconfig"),
    ("PUT", "v1/wattbox/schedules"),
    ("PUT", "v1/wattbox/upsconfig"),
    ("PUT", "v1/wattbox/upsalarmsettings"),
    ("PUT", "v1/wattbox/voltagerange"),
    ("PUT", "v1/wattbox/telnet"),
    ("PUT", "v1/wattbox/custombuttonconfig"),
    ("PUT", "v1/wattbox/sensordata"),
    ("PUT", "v2/wattbox/triggeralarms"),
    ("POST", "v1/wattbox/autoreboot/enable"),
    ("POST", "v1/wattbox/autoreboot/disable"),
    ("PUT", "v1/wattbox/executebutton"),
    ("PUT", "v1/wattbox/webserver"),
    // The Wi-Fi of a house.
    ("GET", "v1/cloudsettings/radios"),
    ("GET", "v1/cloudsettings/ssid"),
    ("GET", "v1/cloudsettings/guestssid"),
    ("GET", "v1/cloudsettings/ssid/details"),
    ("GET", "v1/wap/job/status"),
    ("GET", "v1/wirelessprofiles"),
    ("PUT", "v2/cloudsettings/radios/ax"),
    ("PUT", "v2/cloudsettings/ssid/ax"),
    ("POST", "v2/cloudsettings/ssid/ax"),
    ("DELETE", "v1/cloudsettings/ssid"),
    ("POST", "v1/cloudsettings/ssid/push"),
    ("PUT", "v1/cloudsettings/c4shared"),
    ("POST", "v1/wap/channeloptimization"),
    ("POST", "v1/wirelessprofiles/runaction"),
    // Control of a house. The gallery stands before the routine with a number, or it would pass for one.
    ("GET", "v1/control4/routines/{id}"),
    ("GET", "v1/control4/routines/{id}/gallery"),
    ("GET", "v1/control4/routines/{id}/{ext}"),
    ("GET", "v1/control4/{id}/history"),
    ("GET", "v1/control4/services"),
    ("GET", "v1/control4/servicelog"),
    ("GET", "v1/control4/directorinfo"),
    ("GET", "v1/control4/info"),
    ("GET", "v1/control4/backupinfo"),
    ("GET", "v1/control4/backupschedule"),
    ("GET", "v1/control4/location-backup"),
    ("GET", "v1/control4/location-backup/scheduled"),
    ("GET", "v1/control4/terminalcommand/subscription/poll"),
    ("GET", "v1/control4/checkin"),
    ("GET", "v1/control4/refresh"),
    ("GET", "v1/control4/snapshot"),
    ("POST", "v1/control4/routines/{id}"),
    ("PATCH", "v1/control4/routines/{id}/{ext}"),
    ("POST", "v1/control4/routines/{id}/{ext}"),
    ("DELETE", "v1/control4/routines/{id}/{ext}"),
    ("PUT", "v1/control4/{id}/cec-enable"),
    ("POST", "v1/control4/services"),
    ("POST", "v1/control4/servicelog"),
    ("POST", "v1/control4/terminalcommand"),
    ("POST", "v1/control4/terminalcommand/subscription/start"),
    ("DELETE", "v1/control4/terminalcommand/subscription/cancel"),
    ("POST", "v1/control4/backupschedule"),
    ("POST", "v1/control4/location-backup"),
    ("POST", "v1/control4/location-backup/scheduled"),
    ("POST", "v1/control4/location-backup/restore"),
    ("POST", "v1/locations/rooms"),
    ("PUT", "v1/locations/rooms"),
    ("DELETE", "v1/locations/rooms"),
    // Cameras and recorders.
    ("GET", "v1/luma/channelsettings"),
    ("GET", "v1/nvrdvr/channelsettings"),
    ("GET", "v1/luma/cameralist"),
    ("GET", "v1/luma/devicestatus"),
    ("GET", "v1/luma/diskmanagement"),
    ("GET", "v1/luma/raid"),
    ("GET", "v1/luma/raidarray"),
    ("GET", "v1/luma/raidphysicaldisk"),
    ("GET", "v1/luma/raiddiskmanagement"),
    ("GET", "v1/luma/recordersettings"),
    ("GET", "v1/luma/pushnotifications"),
    ("GET", "v1/luma/timesettings"),
    ("GET", "v1/luma/portconfig"),
    ("GET", "v1/luma/sdcardsettings"),
    ("GET", "v1/luma/sdcardschedule"),
    ("GET", "v1/luma/cameraconfigintchan"),
    ("GET", "v1/luma/cameraconfiguration"),
    ("GET", "v1/luma/imageosdconfig"),
    ("GET", "v1/luma/imagesettings"),
    ("GET", "v1/luma/videoquality"),
    ("GET", "v1/luma/videomask"),
    ("GET", "v1/luma/activityzone"),
    ("GET", "v1/luma/activityzoneschedule"),
    ("GET", "v1/luma/intrusionzone"),
    ("GET", "v1/luma/intrusionzoneschedule"),
    ("GET", "v1/luma/linecrossing"),
    ("GET", "v1/luma/linecrossingschedule"),
    ("GET", "v1/luma/audioalarm"),
    ("GET", "v1/luma/audioalarmschedule"),
    ("GET", "v1/luma/lightalarm"),
    ("GET", "v1/luma/lightalarmschedule"),
    ("GET", "v1/luma/floodlight"),
    ("GET", "v1/luma/homeposition"),
    ("GET", "v1/luma/smarttracking"),
    ("GET", "v1/luma/ptzlock"),
    ("GET", "v1/luma/presets"),
    ("GET", "v1/luma/groups"),
    ("GET", "v1/luma/patrol"),
    ("GET", "v2/luma/traces"),
    ("GET", "v1/luma/tasks"),
    ("GET", "v1/luma/taskstatus"),
    ("GET", "v1/lumabridge/detectionconfig"),
    ("GET", "v1/lumabridge/regionsofinterest"),
    ("GET", "v1/lumabridge/regionofinterest"),
    ("GET", "v1/luma/snapshot"),
    ("GET", "v1/lumabridge/snapshot"),
    ("GET", "v1/luma/exposecredentials"),
    ("PUT", "v1/luma/channelsettings"),
    ("PUT", "v1/nvrdvr/channelsettings"),
    ("PUT", "v1/luma/formatdisk"),
    ("PUT", "v1/luma/raid"),
    ("PUT", "v1/luma/raidarray"),
    ("DELETE", "v1/luma/raidarray"),
    ("POST", "v1/luma/recordersettings"),
    ("PUT", "v1/luma/pushnotifications"),
    ("PUT", "v1/luma/timesettings"),
    ("POST", "v1/luma/activationusers"),
    ("POST", "v1/luma/activationusersrecreate"),
    ("PUT", "v1/luma/sdcardsettings"),
    ("POST", "v1/luma/sdcardschedule"),
    ("PUT", "v1/luma/formatsdcard"),
    ("POST", "v1/luma/cameraconfigintchan"),
    ("POST", "v1/luma/cameraconfiguration"),
    ("POST", "v1/luma/imageosdconfig"),
    ("POST", "v1/luma/imagesettings"),
    ("PUT", "v1/luma/imagesettingsdefault"),
    ("PUT", "v1/luma/videoquality"),
    ("PUT", "v1/luma/videomask"),
    ("PUT", "v1/luma/activityzone"),
    ("POST", "v1/luma/activityzoneschedule"),
    ("PUT", "v1/luma/intrusionzone"),
    ("POST", "v1/luma/intrusionzoneschedule"),
    ("PUT", "v1/luma/linecrossing"),
    ("POST", "v1/luma/linecrossingschedule"),
    ("PUT", "v1/luma/audioalarm"),
    ("POST", "v1/luma/audioalarmschedule"),
    ("POST", "v1/luma/audioalarmtest"),
    ("POST", "v1/luma/audioalarmcancel"),
    ("PUT", "v1/luma/lightalarm"),
    ("POST", "v1/luma/lightalarmschedule"),
    ("PUT", "v1/luma/floodlight"),
    ("PUT", "v1/luma/pantilt"),
    ("PUT", "v1/luma/zoomfocus"),
    ("PUT", "v1/luma/homeposition"),
    ("PUT", "v1/luma/smarttracking"),
    ("PUT", "v1/luma/trackguardinfo"),
    ("PUT", "v1/luma/ptzlock"),
    ("POST", "v1/luma/presets"),
    ("DELETE", "v1/luma/presets"),
    ("PUT", "v1/luma/preset/rename"),
    ("PUT", "v1/luma/presets/position"),
    ("POST", "v1/luma/presets/run"),
    ("PUT", "v1/luma/groups"),
    ("DELETE", "v1/luma/groups"),
    ("POST", "v1/luma/groups/run"),
    ("POST", "v1/luma/groups/stop"),
    ("DELETE", "v1/luma/patrol"),
    ("POST", "v1/luma/patrol/start"),
    ("POST", "v1/luma/patrol/save"),
    ("POST", "v1/luma/patrol/cancel"),
    ("POST", "v1/luma/patrol/run"),
    ("POST", "v1/luma/patrol/stop"),
    ("POST", "v2/luma/trace"),
    ("PUT", "v2/luma/trace"),
    ("DELETE", "v2/luma/trace"),
    ("POST", "v2/luma/trace/run"),
    ("POST", "v2/luma/trace/stop"),
    ("PUT", "v1/luma/tasks"),
    ("DELETE", "v1/luma/tasks"),
    ("PUT", "v1/luma/taskstatus"),
    ("PUT", "v1/lumabridge/detectionconfig"),
    ("PUT", "v1/lumabridge/regionofinterest"),
    ("PUT", "v1/luma/handoff"),
    ("PUT", "v1/luma/reversehandoff"),
    // The home amplifier.
    ("GET", "v1/ryff/{id}/audio/status"),
    ("GET", "v1/ryff/{id}/accessories"),
    ("GET", "v1/ryff/{id}/settings/audioQuality"),
    ("GET", "v1/ryff/{id}/settings/inputs"),
    ("GET", "v1/ryff/{id}/settings/outputsV2"),
    ("GET", "v1/ryff/{id}/settings/irState"),
    ("GET", "v1/ryff/{id}/settings/roomEQ"),
    ("GET", "v1/ryff/{id}/settings/speaker"),
    ("GET", "v1/ryff/{id}/settings/sub"),
    ("GET", "v1/ryff/{id}/settings/toneControl"),
    ("GET", "v1/ryff/{id}/settings/triggers"),
    ("PUT", "v1/ryff/{id}/settings/audioQuality"),
    ("PUT", "v1/ryff/{id}/settings/outputs/volume"),
    ("PUT", "v1/ryff/{id}/settings/outputs/maxVolume"),
    ("PUT", "v1/ryff/{id}/settings/outputs/muted"),
    ("PUT", "v2/ryff/{id}/settings/outputs/defaultVolume"),
    ("PUT", "v1/ryff/{id}/settings/outputs/delay"),
    ("PUT", "v1/ryff/{id}/settings/outputs/monoSum"),
    ("PUT", "v1/ryff/{id}/settings/outputs/testToneVolume"),
    ("PUT", "v1/ryff/{id}/settings/outputs/testToneEnabled"),
    ("PUT", "v1/ryff/{id}/settings/outputs/room"),
    ("PUT", "v1/ryff/{id}/settings/outputs/videoResolution"),
    ("PUT", "v1/ryff/{id}/settings/triggers"),
    ("PUT", "v1/ryff/{id}/settings/inputs/gain"),
    ("PUT", "v1/ryff/{id}/settings/inputs/delay"),
    ("PUT", "v1/ryff/{id}/settings/inputs/mode"),
    ("PUT", "v1/ryff/{id}/settings/inputs/name"),
    ("PUT", "v1/ryff/{id}/settings/inputs/hdmiarc"),
    ("PUT", "v1/ryff/{id}/settings/inputs/hdmicec"),
    ("PUT", "v1/ryff/{id}/settings/inputs/tvaudio"),
    ("PUT", "v1/ryff/{id}/settings/speaker/gain"),
    ("PUT", "v1/ryff/{id}/settings/speaker/distance"),
    ("PUT", "v1/ryff/{id}/settings/speaker/currentPresetIndex"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/band/enabled"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/band/freq"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/band/gain"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/band/q"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/currentPresetIndex"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/defaultDolbyMode"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/defaultRyffDolbyMode"),
    ("PUT", "v1/ryff/{id}/settings/sub/enabled"),
    ("PUT", "v1/ryff/{id}/settings/sub/gain"),
    ("PUT", "v1/ryff/{id}/settings/sub/phase"),
    ("PUT", "v1/ryff/{id}/settings/sub/crossover/freq"),
    ("PUT", "v1/ryff/{id}/settings/sub/crossover/type"),
    ("PUT", "v1/ryff/{id}/settings/sub/band/enabled"),
    ("PUT", "v1/ryff/{id}/settings/sub/band/freq"),
    ("PUT", "v1/ryff/{id}/settings/sub/band/gain"),
    ("PUT", "v1/ryff/{id}/settings/sub/band/q"),
    ("PUT", "v1/ryff/{id}/settings/toneControl/shelf/enabled"),
    ("PUT", "v1/ryff/{id}/settings/toneControl/shelf/freq"),
    ("PUT", "v1/ryff/{id}/settings/toneControl/shelf/gain"),
    ("PUT", "v1/ryff/{id}/settings/toneControl/loudness"),
    ("PUT", "v1/ryff/{id}/settings/irLearnArm"),
    ("PUT", "v1/ryff/{id}/settings/irLearnCancel"),
    // The music mixer.
    ("GET", "v1/ebms/metadata"),
    ("GET", "v1/ebms/inputs"),
    ("PUT", "v1/ebms/input"),
    ("GET", "v1/ebms/inputsensitivity"),
    ("PUT", "v1/ebms/inputsensitivity"),
    ("GET", "v1/ebms/inputoutput"),
    ("PUT", "v1/ebms/inputoutput"),
    ("GET", "v1/ebms/outputs"),
    ("GET", "v1/ebms/output"),
    ("PUT", "v1/ebms/output"),
    ("GET", "v1/ebms/outputbiquad"),
    ("PUT", "v1/ebms/outputbiquad"),
    ("GET", "v1/ebms/sources"),
    ("GET", "v1/ebms/source"),
    ("POST", "v1/ebms/source"),
    ("GET", "v1/ebms/sourcebiquad"),
    ("PUT", "v1/ebms/sourcebiquad"),
    ("GET", "v1/ebms/zones"),
    ("POST", "v1/ebms/zone"),
    ("GET", "v1/ebms/zonebiquad"),
    ("PUT", "v1/ebms/zonebiquad"),
    ("GET", "v1/ebms/mixes"),
    ("POST", "v1/ebms/mix"),
    ("GET", "v1/ebms/presets"),
    ("GET", "v1/ebms/preset"),
    ("PUT", "v1/ebms/preset"),
    ("GET", "v1/ebms/scenes"),
    ("POST", "v1/ebms/scene"),
    ("POST", "v1/ebms/runscene"),
    ("GET", "v1/ebms/messages"),
    ("POST", "v1/ebms/messages"),
    ("PUT", "v1/ebms/message/start"),
    ("PUT", "v1/ebms/message/stop"),
    ("GET", "v1/ebms/audiofiles"),
    ("POST", "v1/ebms/audiofiles"),
    ("DELETE", "v1/ebms/audiofiles"),
    ("GET", "v1/ebms/priorities"),
    ("POST", "v1/ebms/priorities"),
    ("DELETE", "v1/ebms/priority"),
    ("GET", "v1/ebms/remote"),
    ("POST", "v1/ebms/remote"),
    ("GET", "v1/ebms/bluetooth"),
    ("POST", "v1/ebms/bluetooth"),
    ("GET", "v1/ebms/rca"),
    ("GET", "v1/ebms/xlr"),
    ("POST", "v1/ebms/xlr"),
    ("GET", "v1/ebms/spldatareadrate"),
    ("POST", "v1/ebms/spldatareadrate"),
    ("GET", "v1/ebms/spldata"),
    ("GET", "v1/ebms/splmaptozone"),
    ("GET", "v1/ebms/spl"),
    ("GET", "v1/ebms/moiprx"),
    ("PUT", "v1/ebms/moiprx"),
    ("GET", "v1/ebms/moipsources"),
    ("GET", "v1/ebms/moiptxs"),
    ("GET", "v1/ebms/credentials"),
    ("POST", "v1/ebms/credentials"),
    ("GET", "v1/ebms/networkkey"),
    ("PUT", "v1/ebms/networkkey"),
    // Pictures over the network (MoIP).
    ("GET", "v1/moip/system"),
    ("GET", "v1/moip/units"),
    ("GET", "v1/moip/unit"),
    ("PUT", "v1/moip/unit"),
    ("GET", "v1/moip/receivers"),
    ("GET", "v1/moip/transmitters"),
    ("GET", "v1/moip/group_rx"),
    ("PUT", "v1/moip/group_rx"),
    ("PUT", "v1/moip/group_tx"),
    ("GET", "v1/moip/vidwall"),
    ("GET", "v1/moip/vidwalldetails"),
    ("POST", "v1/moip/vidwall"),
    ("PUT", "v1/moip/vidwall"),
    ("DELETE", "v1/moip/vidwall"),
    ("GET", "v1/moip/audio_rx"),
    ("PUT", "v1/moip/audio_rx"),
    ("GET", "v1/moip/audio_rx/channel"),
    ("PUT", "v1/moip/audio_rx/channel"),
    ("GET", "v1/moip/audio_rx/mainbiquad"),
    ("PUT", "v1/moip/audio_rx/mainbiquad"),
    ("GET", "v1/moip/speakerpreset"),
    ("PUT", "v1/moip/speakerpreset"),
    ("GET", "v1/moip/audio_profiles_detail"),
    ("POST", "v1/moip/audio_profile"),
    ("PUT", "v1/moip/audio_profile"),
    ("GET", "v1/moip/video_tx/preview"),
    ("GET", "v1/audio/speakers"),
    ("GET", "v1/audio/metadata"),
    ("GET", "v1/switch/getmoipacl"),
    // A SunBrite TV.
    ("GET", "v1/sunbrite/status"),
    ("GET", "v1/sunbrite/inputs"),
    ("GET", "v1/sunbrite/output"),
    ("GET", "v1/sunbrite/picturesettings"),
    ("POST", "v1/sunbrite/mute"),
    ("POST", "v1/sunbrite/picturemode"),
    // The customer's own app.
    ("GET", "v1/connect/activities"),
    ("GET", "v1/connect/devices"),
    ("GET", "v1/connect/ovrcconnectusers"),
    ("PUT", "v1/connect/ovrcconnectusers"),
    ("POST", "v1/connect/adduser"),
    ("POST", "v1/connect/inviteresend"),
    ("DELETE", "v1/connect/users"),
    ("GET", "v1/connect/users"),
    ("PUT", "v1/connect/users"),
    ("GET", "v1/connect/commands"),
    ("POST", "v1/connect/commands"),
    ("PUT", "v1/connect/commands"),
    ("DELETE", "v1/connect/commands"),
    ("PUT", "v1/connect/commands/reorder"),
    ("POST", "v1/connect/commands/run"),
    ("PUT", "v1/customers"),
    // His plan.
    ("GET", "v1/systemsubscriptions"),
    ("GET", "v1/systemsubscriptions/subscriptionPlan/{id}"),
    ("GET", "v1/locations/{id}/legacy-subscriptions"),
    ("GET", "v1/accounts/automation/legacy-upgrades/{id}"),
    ("POST", "v1/accounts/automation/legacy-upgrades"),
    ("PATCH", "v1/accounts/automation/legacy-upgrades/{id}"),
    ("POST", "v1/accounts/automation/x4-upgrades"),
    ("POST", "v1/customers/data-requests"),
    // Your people.
    ("GET", "v1/users"),
    ("GET", "v1/groups"),
    ("POST", "v1/customers/locationaccessread"),
    ("POST", "v2/groups"),
    ("PUT", "v2/groups"),
    ("DELETE", "v1/groups"),
    ("POST", "v1/users/addusercheck"),
    ("POST", "v1/users/resendinvite"),
    ("GET", "v1/users/generateactivationlink"),
    ("PUT", "v1/users"),
    ("DELETE", "v1/users"),
    ("POST", "v1/users/transferownership"),
    ("POST", "v1/accounts/dealermapping"),
    ("DELETE", "v1/accounts/dealermapping"),
    // You.
    ("GET", "v1/users/preferences"),
    ("POST", "v1/users/preferences"),
    ("GET", "v1/users/banners"),
    ("POST", "v1/users/banners"),
    ("POST", "v1/users/validatepassword"),
    ("POST", "v1/users/changepassword"),
    ("POST", "v1/users/forgotpassword"),
    ("POST", "v1/users/forgotpasswordcomplete"),
    ("POST", "v1/users/mfaconfirmsettings"),
    ("GET", "v1/termsofservice"),
    ("GET", "v1/privacypolicy"),
    ("POST", "v1/users/accepttermsofservice"),
    ("POST", "v1/users/logout"),
    // Your company.
    ("PUT", "v1/companies"),
    ("GET", "v1/companies/supportprofiles"),
    ("PUT", "v1/companies/logo"),
    ("DELETE", "v1/companies/logo"),
    ("GET", "v1/reports/customers"),
    ("GET", "v1/reports/customers/updateinfo"),
    ("GET", "v1/reports/customers/download"),
    // The rest of a house.
    ("GET", "v1/locations/linkedresources"),
    ("POST", "v1/locations/linkedresources"),
    ("PUT", "v1/locations/linkedresources"),
    ("DELETE", "v1/locations/linkedresources"),
    ("GET", "v1/bulbs/prerequisites"),
    ("GET", "v1/bulbs/groups"),
    ("POST", "v1/bulbs/devices/flash"),
    ("GET", "v1/lynk/details"),
    ("GET", "v1/lynk/network"),
    ("GET", "v1/lynk/services"),
    ("PUT", "v1/lynk/network"),
    ("GET", "v1/lutron/pairingstatus"),
    ("POST", "v1/lutron/remoteaccess"),
];

/// The changes of a takeover and of a new job: exactly this method and exactly this path pass the first lock, spelled plainly, with nothing
/// below them. Any other method, any longer path and any other spelling still meets [`NEVER`].
pub const EXACT: &[(&str, &str)] = &[
    ("PUT", "v1/devices/takeover"),
    ("PUT", "v1/locations/takeoverfinish"),
    ("POST", "v3/customers"),
    ("POST", "v3/locations"),
    ("POST", "v1/pending-customers"),
    ("DELETE", "v1/pending-customers/{ext}"),
    ("DELETE", "v2/locations"),
    ("DELETE", "v2/customers"),
    ("DELETE", REGISTRATION),
    ("POST", "v1/devices/confirm"),
    ("POST", "v1/devices/claim"),
    ("POST", "v1/devices/transfer"),
    ("POST", "v1/locations/scan"),
    ("POST", "v1/locations/{id}/account/required-action"),
    ("POST", "v1/control4/customers/{ext}/required-action"),
    ("POST", "v1/accounts/automation/handoff"),
    ("DELETE", "v2/accounts/automation/handoff"),
    ("PUT", "v3/customers"),
    ("PUT", "v2/locations"),
    ("POST", "v1/control4/enabledirector"),
    // POSTs that only read.
    ("POST", "v1/devices/networkclientlists"),
    ("POST", "v1/locations/networkclientlists"),
    ("POST", "v1/customers/networkclientlists"),
    ("POST", "v1/devices/pinghost"),
    ("POST", "v1/devices/traceroutehost"),
    // The gear itself.
    ("PUT", "v1/devices"),
    ("PUT", "v1/devices/room"),
    ("PUT", "v2/devices/notifications"),
    ("PUT", "v1/locations/notifications"),
    ("PUT", "v1/customers/notifications"),
    ("POST", "v1/devices/webconnect"),
    ("PUT", "v1/wattbox/alloutletsconfig"),
    ("PUT", "v1/networking/portconfig"),
    ("POST", "v1/networking/cycleportpower"),
    ("POST", "v1/moip/rebootdevice"),
    ("POST", "v1/locations/speedtest"),
    ("POST", "v1/locations/pingtest"),
    ("POST", "v1/hub/forgetdevice"),
    ("GET", "v1/hub/getlogs"),
    ("POST", "v1/locations/{id}/relationship-sync"),
    ("PUT", "v2/users/notifications/ack"),
    // Updates. The read stands here because everything else at this path stays refused.
    ("GET", "v1/control4/{id}/osupdates/current"),
    ("POST", "v1/devices/firmwareupdate"),
    ("DELETE", "v1/devices/firmwareupdate"),
    ("POST", "v1/control4/{id}/osupdates"),
    ("POST", "v1/control4/{id}/osupdates/{ext}/cancel"),
    ("POST", "v1/control4/update"),
    ("DELETE", "v1/control4/update"),
    // The network of a house.
    ("PUT", "v1/router/dhcpreservations"),
    ("PUT", "v1/router/dhcp"),
    ("PUT", "v1/router/vlan"),
    ("PUT", "v1/router/firewall"),
    ("PUT", "v1/router/portforwarding"),
    ("PUT", "v2/router/wansettings"),
    ("PUT", "v1/router/autorebootschedule"),
    ("PUT", "v2/devices/networksettings"),
    ("PUT", "v1/hub/portscansettings"),
    ("PUT", "v1/hub/vlansettings"),
    ("PUT", "v1/locations/contentfiltering"),
    ("PUT", "v1/locations/prosettings"),
    ("PUT", "v1/locations/{id}/disable-auto-claim"),
    ("PUT", "v1/switch/poesettings"),
    // The rest of a WattBox. The first one only reads.
    ("POST", "v1/wattbox/pinghosts"),
    ("PUT", "v1/wattbox/websiteconfig"),
    ("PUT", "v1/wattbox/timeoutconfig"),
    ("PUT", "v1/wattbox/schedules"),
    ("PUT", "v1/wattbox/upsconfig"),
    ("PUT", "v1/wattbox/upsalarmsettings"),
    ("PUT", "v1/wattbox/voltagerange"),
    ("PUT", "v1/wattbox/telnet"),
    ("PUT", "v1/wattbox/custombuttonconfig"),
    ("PUT", "v1/wattbox/sensordata"),
    ("PUT", "v2/wattbox/triggeralarms"),
    ("POST", "v1/wattbox/autoreboot/enable"),
    ("POST", "v1/wattbox/autoreboot/disable"),
    ("PUT", "v1/wattbox/executebutton"),
    ("PUT", "v1/wattbox/webserver"),
    // The Wi-Fi of a house. Never the third way of a network's settings: after it OvrC's Apply does not work any more.
    ("PUT", "v2/cloudsettings/radios/ax"),
    ("PUT", "v2/cloudsettings/ssid/ax"),
    ("POST", "v2/cloudsettings/ssid/ax"),
    ("DELETE", "v1/cloudsettings/ssid"),
    ("POST", "v1/cloudsettings/ssid/push"),
    ("PUT", "v1/cloudsettings/c4shared"),
    ("POST", "v1/wap/channeloptimization"),
    ("POST", "v1/wirelessprofiles/runaction"),
    // Control of a house. The first four are GETs that make the controller work.
    ("GET", "v1/control4/terminalcommand/subscription/poll"),
    ("GET", "v1/control4/checkin"),
    ("GET", "v1/control4/refresh"),
    ("GET", "v1/control4/snapshot"),
    ("POST", "v1/control4/routines/{id}"),
    ("PATCH", "v1/control4/routines/{id}/{ext}"),
    ("POST", "v1/control4/routines/{id}/{ext}"),
    ("DELETE", "v1/control4/routines/{id}/{ext}"),
    ("PUT", "v1/control4/{id}/cec-enable"),
    ("POST", "v1/control4/services"),
    ("POST", "v1/control4/servicelog"),
    ("POST", "v1/control4/terminalcommand"),
    ("POST", "v1/control4/terminalcommand/subscription/start"),
    ("DELETE", "v1/control4/terminalcommand/subscription/cancel"),
    ("POST", "v1/control4/backupschedule"),
    ("POST", "v1/control4/location-backup"),
    ("POST", "v1/control4/location-backup/scheduled"),
    ("POST", "v1/control4/location-backup/restore"),
    ("POST", "v1/locations/rooms"),
    ("PUT", "v1/locations/rooms"),
    ("DELETE", "v1/locations/rooms"),
    // Cameras and recorders. The first one shows a sign-in. The zones only by PUT: nobody has proven their POST.
    ("GET", "v1/luma/exposecredentials"),
    ("PUT", "v1/luma/channelsettings"),
    ("PUT", "v1/nvrdvr/channelsettings"),
    ("PUT", "v1/luma/formatdisk"),
    ("PUT", "v1/luma/raid"),
    ("PUT", "v1/luma/raidarray"),
    ("DELETE", "v1/luma/raidarray"),
    ("POST", "v1/luma/recordersettings"),
    ("PUT", "v1/luma/pushnotifications"),
    ("PUT", "v1/luma/timesettings"),
    ("POST", "v1/luma/activationusers"),
    ("POST", "v1/luma/activationusersrecreate"),
    ("PUT", "v1/luma/sdcardsettings"),
    ("POST", "v1/luma/sdcardschedule"),
    ("PUT", "v1/luma/formatsdcard"),
    ("POST", "v1/luma/cameraconfigintchan"),
    ("POST", "v1/luma/cameraconfiguration"),
    ("POST", "v1/luma/imageosdconfig"),
    ("POST", "v1/luma/imagesettings"),
    ("PUT", "v1/luma/imagesettingsdefault"),
    ("PUT", "v1/luma/videoquality"),
    ("PUT", "v1/luma/videomask"),
    ("PUT", "v1/luma/activityzone"),
    ("POST", "v1/luma/activityzoneschedule"),
    ("PUT", "v1/luma/intrusionzone"),
    ("POST", "v1/luma/intrusionzoneschedule"),
    ("PUT", "v1/luma/linecrossing"),
    ("POST", "v1/luma/linecrossingschedule"),
    ("PUT", "v1/luma/audioalarm"),
    ("POST", "v1/luma/audioalarmschedule"),
    ("POST", "v1/luma/audioalarmtest"),
    ("POST", "v1/luma/audioalarmcancel"),
    ("PUT", "v1/luma/lightalarm"),
    ("POST", "v1/luma/lightalarmschedule"),
    ("PUT", "v1/luma/floodlight"),
    ("PUT", "v1/luma/pantilt"),
    ("PUT", "v1/luma/zoomfocus"),
    ("PUT", "v1/luma/homeposition"),
    ("PUT", "v1/luma/smarttracking"),
    ("PUT", "v1/luma/trackguardinfo"),
    ("PUT", "v1/luma/ptzlock"),
    ("POST", "v1/luma/presets"),
    ("DELETE", "v1/luma/presets"),
    ("PUT", "v1/luma/preset/rename"),
    ("PUT", "v1/luma/presets/position"),
    ("POST", "v1/luma/presets/run"),
    ("PUT", "v1/luma/groups"),
    ("DELETE", "v1/luma/groups"),
    ("POST", "v1/luma/groups/run"),
    ("POST", "v1/luma/groups/stop"),
    ("DELETE", "v1/luma/patrol"),
    ("POST", "v1/luma/patrol/start"),
    ("POST", "v1/luma/patrol/save"),
    ("POST", "v1/luma/patrol/cancel"),
    ("POST", "v1/luma/patrol/run"),
    ("POST", "v1/luma/patrol/stop"),
    ("POST", "v2/luma/trace"),
    ("PUT", "v2/luma/trace"),
    ("DELETE", "v2/luma/trace"),
    ("POST", "v2/luma/trace/run"),
    ("POST", "v2/luma/trace/stop"),
    ("PUT", "v1/luma/tasks"),
    ("DELETE", "v1/luma/tasks"),
    ("PUT", "v1/luma/taskstatus"),
    ("PUT", "v1/lumabridge/detectionconfig"),
    ("PUT", "v1/lumabridge/regionofinterest"),
    ("PUT", "v1/luma/handoff"),
    ("PUT", "v1/luma/reversehandoff"),
    // The home amplifier.
    ("PUT", "v1/ryff/{id}/settings/audioQuality"),
    ("PUT", "v1/ryff/{id}/settings/outputs/volume"),
    ("PUT", "v1/ryff/{id}/settings/outputs/maxVolume"),
    ("PUT", "v1/ryff/{id}/settings/outputs/muted"),
    ("PUT", "v2/ryff/{id}/settings/outputs/defaultVolume"),
    ("PUT", "v1/ryff/{id}/settings/outputs/delay"),
    ("PUT", "v1/ryff/{id}/settings/outputs/monoSum"),
    ("PUT", "v1/ryff/{id}/settings/outputs/testToneVolume"),
    ("PUT", "v1/ryff/{id}/settings/outputs/testToneEnabled"),
    ("PUT", "v1/ryff/{id}/settings/outputs/room"),
    ("PUT", "v1/ryff/{id}/settings/outputs/videoResolution"),
    ("PUT", "v1/ryff/{id}/settings/triggers"),
    ("PUT", "v1/ryff/{id}/settings/inputs/gain"),
    ("PUT", "v1/ryff/{id}/settings/inputs/delay"),
    ("PUT", "v1/ryff/{id}/settings/inputs/mode"),
    ("PUT", "v1/ryff/{id}/settings/inputs/name"),
    ("PUT", "v1/ryff/{id}/settings/inputs/hdmiarc"),
    ("PUT", "v1/ryff/{id}/settings/inputs/hdmicec"),
    ("PUT", "v1/ryff/{id}/settings/inputs/tvaudio"),
    ("PUT", "v1/ryff/{id}/settings/speaker/gain"),
    ("PUT", "v1/ryff/{id}/settings/speaker/distance"),
    ("PUT", "v1/ryff/{id}/settings/speaker/currentPresetIndex"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/band/enabled"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/band/freq"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/band/gain"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/band/q"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/currentPresetIndex"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/defaultDolbyMode"),
    ("PUT", "v1/ryff/{id}/settings/roomEQ/defaultRyffDolbyMode"),
    ("PUT", "v1/ryff/{id}/settings/sub/enabled"),
    ("PUT", "v1/ryff/{id}/settings/sub/gain"),
    ("PUT", "v1/ryff/{id}/settings/sub/phase"),
    ("PUT", "v1/ryff/{id}/settings/sub/crossover/freq"),
    ("PUT", "v1/ryff/{id}/settings/sub/crossover/type"),
    ("PUT", "v1/ryff/{id}/settings/sub/band/enabled"),
    ("PUT", "v1/ryff/{id}/settings/sub/band/freq"),
    ("PUT", "v1/ryff/{id}/settings/sub/band/gain"),
    ("PUT", "v1/ryff/{id}/settings/sub/band/q"),
    ("PUT", "v1/ryff/{id}/settings/toneControl/shelf/enabled"),
    ("PUT", "v1/ryff/{id}/settings/toneControl/shelf/freq"),
    ("PUT", "v1/ryff/{id}/settings/toneControl/shelf/gain"),
    ("PUT", "v1/ryff/{id}/settings/toneControl/loudness"),
    ("PUT", "v1/ryff/{id}/settings/irLearnArm"),
    ("PUT", "v1/ryff/{id}/settings/irLearnCancel"),
    // The music mixer.
    ("PUT", "v1/ebms/input"),
    ("PUT", "v1/ebms/inputsensitivity"),
    ("PUT", "v1/ebms/inputoutput"),
    ("PUT", "v1/ebms/output"),
    ("PUT", "v1/ebms/outputbiquad"),
    ("POST", "v1/ebms/source"),
    ("PUT", "v1/ebms/sourcebiquad"),
    ("POST", "v1/ebms/zone"),
    ("PUT", "v1/ebms/zonebiquad"),
    ("POST", "v1/ebms/mix"),
    ("PUT", "v1/ebms/preset"),
    ("POST", "v1/ebms/scene"),
    ("POST", "v1/ebms/runscene"),
    ("POST", "v1/ebms/messages"),
    ("PUT", "v1/ebms/message/start"),
    ("PUT", "v1/ebms/message/stop"),
    ("DELETE", "v1/ebms/audiofiles"),
    ("POST", "v1/ebms/audiofiles"),
    ("POST", "v1/ebms/priorities"),
    ("DELETE", "v1/ebms/priority"),
    ("POST", "v1/ebms/remote"),
    ("POST", "v1/ebms/bluetooth"),
    ("POST", "v1/ebms/xlr"),
    ("POST", "v1/ebms/spldatareadrate"),
    ("PUT", "v1/ebms/moiprx"),
    ("GET", "v1/ebms/credentials"),
    ("POST", "v1/ebms/credentials"),
    ("GET", "v1/ebms/networkkey"),
    ("PUT", "v1/ebms/networkkey"),
    // Pictures over the network (MoIP).
    ("PUT", "v1/moip/unit"),
    ("PUT", "v1/moip/group_rx"),
    ("PUT", "v1/moip/group_tx"),
    ("POST", "v1/moip/vidwall"),
    ("DELETE", "v1/moip/vidwall"),
    ("PUT", "v1/moip/vidwall"),
    ("PUT", "v1/moip/audio_rx"),
    ("PUT", "v1/moip/audio_rx/channel"),
    ("PUT", "v1/moip/audio_rx/mainbiquad"),
    ("PUT", "v1/moip/speakerpreset"),
    ("POST", "v1/moip/audio_profile"),
    ("PUT", "v1/moip/audio_profile"),
    ("GET", "v1/moip/video_tx/preview"),
    // A SunBrite TV.
    ("POST", "v1/sunbrite/mute"),
    ("POST", "v1/sunbrite/picturemode"),
    // The customer's own app.
    ("PUT", "v1/connect/ovrcconnectusers"),
    ("POST", "v1/connect/adduser"),
    ("POST", "v1/connect/inviteresend"),
    ("DELETE", "v1/connect/users"),
    ("PUT", "v1/connect/users"),
    ("POST", "v1/connect/commands"),
    ("PUT", "v1/connect/commands"),
    ("DELETE", "v1/connect/commands"),
    ("PUT", "v1/connect/commands/reorder"),
    ("POST", "v1/connect/commands/run"),
    ("PUT", "v1/customers"),
    // His plan.
    ("POST", "v1/accounts/automation/legacy-upgrades"),
    ("PATCH", "v1/accounts/automation/legacy-upgrades/{id}"),
    ("POST", "v1/accounts/automation/x4-upgrades"),
    ("POST", "v1/customers/data-requests"),
    // Your people.
    ("POST", "v1/customers/locationaccessread"),
    ("POST", "v2/groups"),
    ("PUT", "v2/groups"),
    ("DELETE", "v1/groups"),
    ("POST", "v1/users/addusercheck"),
    ("POST", "v1/users/resendinvite"),
    ("GET", "v1/users/generateactivationlink"),
    ("PUT", "v1/users"),
    ("DELETE", "v1/users"),
    ("POST", "v1/users/transferownership"),
    ("POST", "v1/accounts/dealermapping"),
    ("DELETE", "v1/accounts/dealermapping"),
    // You.
    ("POST", "v1/users/preferences"),
    ("POST", "v1/users/banners"),
    ("POST", "v1/users/validatepassword"),
    ("POST", "v1/users/changepassword"),
    ("POST", "v1/users/forgotpassword"),
    ("POST", "v1/users/forgotpasswordcomplete"),
    ("POST", "v1/users/mfaconfirmsettings"),
    ("POST", "v1/users/accepttermsofservice"),
    ("POST", "v1/users/logout"),
    // Your company.
    ("PUT", "v1/companies"),
    ("PUT", "v1/companies/logo"),
    ("DELETE", "v1/companies/logo"),
    ("GET", "v1/reports/customers/download"),
    // The rest of a house.
    ("POST", "v1/locations/linkedresources"),
    ("PUT", "v1/locations/linkedresources"),
    ("DELETE", "v1/locations/linkedresources"),
    ("POST", "v1/bulbs/devices/flash"),
    ("PUT", "v1/lynk/network"),
    ("POST", "v1/lutron/remoteaccess"),
];

/// Nobody here has sent these before, or not from this program: the first answer of each goes into the log, names only.
pub fn first_use(method: &str, target: &str) -> Option<&'static str> {
    let from = KNOWN.iter().position(|k| k.1 == "v1/accounts/dealermappings")?;
    shape(method, target).filter(|s| KNOWN[from..].contains(s)).map(|s| s.1)
}

/// The query a `DELETE` has to have, word for word: which one, never the devices with it, and the words OvrC's page sends.
fn exact_query(method: &str, shape: &str, query: Option<&str>) -> bool {
    let whole = |id: &str, words: &str| {
        let rest = query.and_then(|q| q.strip_prefix(id)?.strip_prefix('='));
        rest.is_some_and(|r| r.len() > 24 && r.is_char_boundary(24) && is_id(&r[..24]) && r[24..] == format!("&unclaimDevices=false&confirmDelete={words}"))
    };
    match (method, shape) {
        ("DELETE", "v2/locations") => whole("locationId", "DELETE+LOCATION"),
        ("DELETE", "v2/customers") => whole("customerId", "DELETE+CUSTOMER"),
        ("GET", "v1/hub/getlogs" | "v1/control4/checkin" | "v1/control4/refresh") => query.and_then(|q| q.strip_prefix("deviceId=")).is_some_and(is_id),
        // OvrC collects for minutes and mails a link: only in the one way its page asks for it.
        ("GET", "v1/control4/snapshot") => query.and_then(|q| q.strip_prefix("deviceId=")?.strip_suffix("&async=true")).is_some_and(is_id),
        ("GET", "v1/control4/terminalcommand/subscription/poll") => query.and_then(|q| q.strip_prefix("subscriptionId=")?.split_once("&deviceId=")).is_some_and(|(run, d)| is_ext(run) && is_id(d)),
        ("GET", "v1/luma/exposecredentials") => {
            let ids: Option<Vec<&str>> = query.map(|q| q.split('&').zip(["deviceId=", "locationId=", "customerId="]).filter_map(|(p, k)| p.strip_prefix(k)).collect());
            ids.is_some_and(|i| i.len() == 3 && i.iter().all(|i| is_id(i))) && query.is_some_and(|q| q.split('&').count() == 3)
        }
        // The mixer's own sign-in and key, and the picture of what is on: of one device, and nothing beside it.
        ("GET", "v1/ebms/credentials" | "v1/ebms/networkkey") => query.and_then(|q| q.strip_prefix("deviceId=")).is_some_and(is_id),
        ("GET", "v1/moip/video_tx/preview") => query.and_then(|q| q.strip_prefix("deviceId=")?.split_once("&endpointId=")).is_some_and(|(d, e)| is_id(d) && is_number(e)),
        ("GET", "v1/users/generateactivationlink") => query.and_then(|q| q.strip_prefix("email=")).is_some_and(|e| e.contains("%40") && !e.contains('&')),
        ("GET", "v1/reports/customers/download") => {
            let parts: Vec<&str> = query.map(|q| q.split('&').zip(["year=", "month=", "systemId="]).filter_map(|(p, k)| p.strip_prefix(k)).collect()).unwrap_or_default();
            parts.len() == 3 && is_number(parts[0]) && is_number(parts[1]) && is_ext(parts[2]) && query.is_some_and(|q| q.split('&').count() == 3)
        }
        // Only all of them: which numbers stand for one is not used here.
        ("PUT", "v2/users/notifications/ack") => query == Some("all"),
        _ => query.is_none(),
    }
}
fn is_number(s: &str) -> bool {
    (1..=9).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}
fn exact(method: &str, target: &str) -> bool {
    let (path, query) = target.split_once('?').map_or((target, None), |(p, q)| (p, Some(q)));
    EXACT.iter().any(|(m, s)| *m == method && fits(path, s) && exact_query(m, s, query))
}

/// `path` is `shape`, part by part.
fn fits(path: &str, shape: &str) -> bool {
    let (p, s): (Vec<&str>, Vec<&str>) = (path.split('/').collect(), shape.split('/').collect());
    p.len() == s.len() && p.iter().zip(s).all(|(p, s)| match s {
        "{id}" => is_id(p),
        "{ext}" => is_ext(p),
        s => *p == s,
    })
}
/// The line of [`KNOWN`] this is.
fn shape(method: &str, target: &str) -> Option<&'static (&'static str, &'static str)> {
    let path = target.split(['?', '#']).next().unwrap_or("");
    KNOWN.iter().find(|k| k.0 == method && fits(path, k.1))
}

/// One line of the first lock: a path (and everything below it), the only method that may pass it to
/// the second lock, and why.
pub struct Never {
    pub path: &'static str,
    pub but: Option<&'static str>,
    pub why: &'static str,
}

const fn never(path: &'static str, why: &'static str) -> Never {
    Never { path, but: None, why }
}
const fn only(but: &'static str, path: &'static str, why: &'static str) -> Never {
    Never { path, but: Some(but), why }
}

const OWNER: &str = "it changes who owns a device";
const AWAY: &str = "it takes devices out of the location";
const HOUSE: &str = "it deletes or overwrites a customer or a house";
const PLAN: &str = "it changes the customer's Control4 plan";
const OS: &str = "it updates the controller, and there is no way back";
const FIRMWARE: &str = "it updates firmware";
const ACTS: &str = "it looks like a question and starts work in the house";
const RUNS: &str = "it runs things on the controller";
const RACK: &str = "it cuts the power of the whole rack";
const SETTINGS: &str = "it resets the settings of a device";
const RECORDER: &str = "it shows passwords or erases recordings";
const STAFF: &str = "it is for Snap One's own people";
const PEOPLE: &str = "it acts on somebody's account";

/// The first lock: what is never sent, for every method, whatever else changes in this program.
pub const NEVER: &[Never] = &[
    never("v1/control4/clearproject", "it erases the project"),
    never("v1/control4/enabledirector", "it switches the Director on, and that goes only the one way the program knows"),
    never("v2/control4/bootstrapcontroller", "it sets a controller up, and what that does to a project is not known"),
    never("v1/accounts/automation/fixproject", "what it does to a project is not known"),
    only("POST", REGISTRATION, "it unregisters the controller, and remote access ends"),
    never("v1/devices/unclaim", AWAY),
    never("v1/devices/release", AWAY),
    never("v1/devices/remove", AWAY),
    never("v1/devices/transfer", AWAY),
    never("v2/devices/transfer", AWAY),
    never("v3/devices/transfer", AWAY),
    never("v1/devices/claim", OWNER),
    never("v1/devices/claiminventory", OWNER),
    never("v1/devices/takeover", OWNER),
    never("v1/hub/takeover", "nobody knows what it does"),
    never("v1/locations/takeoverfinish", OWNER),
    never("v1/hub/forgetdevice", "it hides devices"),
    never("v1/locations/forgetinactive", "it hides devices"),
    // Before the lines for the locations themselves, so that the reason is the right one.
    never("v1/locations/{id}/transfer/holding", "it gives the house up"),
    only("GET", "v1/locations/{id}/account-mappings", "it ties a house to an account by force, and is probably for Snap One's own people"),
    only("GET", "v1/pending-customers", "it answers a customer who chose you"),
    only("GET", "v1/control4/customers", "it changes a customer's Control4 account"),
    only("GET", "v1/companies", "it changes, merges or closes your OvrC company"),
    never("v1/ops", STAFF),
    never("v1/opsusers", STAFF),
    never("v1/locations/speedtest", ACTS),
    never("v1/locations/pingtest", ACTS),
    only("GET", "v1/customers", HOUSE),
    only("GET", "v2/customers", HOUSE),
    only("GET", "v3/customers", HOUSE),
    only("GET", "v1/locations", HOUSE),
    only("GET", "v2/locations", HOUSE),
    only("GET", "v3/locations", HOUSE),
    never("v1/accounts/automation/handoff", "it hands the system to its owner, or cancels that"),
    never("v2/accounts/automation/handoff", "it hands the system to its owner, or cancels that"),
    only("GET", "v1/accounts/automation/legacy-upgrades", PLAN),
    never("v1/accounts/automation/x4-upgrades", PLAN),
    never("v1/accounts/dealermapping", "it changes which dealer an account belongs to"),
    never("v1/control4/{id}/osupdates", OS),
    never("v1/control4/update", OS),
    never("v1/control4/patch", OS),
    never("v1/devices/firmwareupdate", FIRMWARE),
    never("v1/devices/firmware/bulkupdates", FIRMWARE),
    never("v1/devices/proappupdate", FIRMWARE),
    only("GET", "v1/control4/location-backup", "it brings a backup back over the project, deletes one, or starts one"),
    never("v1/control4/backup", "it starts a backup"),
    never("v1/control4/refresh", ACTS),
    never("v1/control4/snapshot", ACTS),
    never("v1/control4/checkin", ACTS),
    never("v1/control4/terminalcommand", RUNS),
    never("v1/control4/syncagent", RUNS),
    only("GET", "v1/control4/services", RUNS),
    only("GET", "v1/control4/servicelog", RUNS),
    never("v1/devices/snapshot", ACTS),
    never("v1/devices/getlogs", ACTS),
    never("v1/hub/getlogs", ACTS),
    never("v1/wattbox/resetalloutlets", RACK),
    never("v1/wattbox/safevoltage", RACK),
    never("v1/base/config", SETTINGS),
    never("v1/anu/reset", SETTINGS),
    never("v1/anu/restore", SETTINGS),
    never("v1/luma/exposecredentials", RECORDER),
    never("v1/luma/formatdisk", RECORDER),
    never("v1/luma/formatsdcard", RECORDER),
    only("GET", "v1/luma/raid", RECORDER),
    only("GET", "v1/luma/raidarray", RECORDER),
    never("v1/luma/activationusers", "it makes new sign-ins on a recorder, and the old ones can end"),
    never("v1/luma/activationusersrecreate", "it makes new sign-ins on a recorder, and the old ones can end"),
    never("v1/luma/handoff", "it ends your own way to the cameras of a house"),
    never("v1/luma/reversehandoff", "it mails the customer"),
    // Without the number of a routine it may delete or switch all of them.
    only("GET", "v1/control4/routines", "it changes the routines of a house"),
    never("v1/ebms/credentials", "it is the sign-in of a music mixer"),
    never("v1/ebms/networkkey", "it is the network key of a music mixer"),
    never("v1/moip/video_tx/preview", "it is a look at what the customer watches"),
    never("v1/reports/customers/download", "it makes a report"),
    // Nobody here knows what these want along with them, so they stay shut (`native/OVRC-FULL.md`, section 6).
    never("v1/companies/merge", "it changes, merges or closes your OvrC company"),
    never("v1/companies/softdelete", "it changes, merges or closes your OvrC company"),
    never("v1/users/forgotpassword", PEOPLE),
    never("v1/users/generateactivationlink", PEOPLE),
    never("v1/users/activate", PEOPLE),
    never("v1/users/me/impersonation", PEOPLE),
    never("v1/users/stopimpersonation", PEOPLE),
    never("v1/users/accepttermsofservice", "it accepts terms in your name; only the sign-in sends it, after you read them"),
];

/// `%xx` turned into its character, once.
fn decoded(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(c)) => {
                out.push(c);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `path` is `wanted` or lies below it. `{id}` stands for any one part.
fn at_or_below(path: &[&str], wanted: &str) -> bool {
    let w: Vec<&str> = wanted.split('/').collect();
    path.len() >= w.len() && w.iter().zip(path).all(|(w, p)| *w == "{id}" || w == p)
}

/// The two locks. Every request passes here, whoever made it: first what is never sent, by name and
/// with its reason; then everything this program does not know.
pub fn gate(method: &str, target: &str) -> AreaResult<()> {
    let refuse = |code: &str, m: String| Err(AreaError::new(403, code, m));
    let raw = target.split(['?', '#']).next().unwrap_or("");
    // For the names everything is taken apart as far as it goes, so that no spelling hides one.
    let mut open = raw.to_string();
    for _ in 0..4 {
        open = decoded(&open);
    }
    let open = open.replace('\\', "/").to_ascii_lowercase();
    let mut parts: Vec<&str> = Vec::new();
    for p in open.split(['?', '#']).next().unwrap_or("").split('/') {
        match p.split(';').next().unwrap_or("").trim() {
            "" | "." => {}
            ".." => drop(parts.pop()),
            p => parts.push(p),
        }
    }
    if exact(method, target) {
        return Ok(());
    }
    if let Some(n) = NEVER.iter().find(|n| at_or_below(&parts, n.path) && n.but != Some(method)) {
        return refuse("never_sent", format!("This program never sends this to OvrC: {}. Nothing was sent.", n.why));
    }
    // What is left has to be spelled plainly.
    let path = decoded(raw).to_ascii_lowercase();
    let path = path.trim_matches('/');
    let plain = path.split('/').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    // What changes something passes above or not at all.
    // Some of OvrC's own paths have capitals in them, and `path` has none any more.
    let here = |l: &(&str, &str)| l.0 == method && fits(path, &l.1.to_ascii_lowercase());
    if !plain || EXACT.iter().any(here) || !KNOWN.iter().any(here) {
        return refuse("unknown_call", "This program does not know this call to OvrC. Nothing was sent.".into());
    }
    Ok(())
}

// ------------------------------------------------------------------- signing in

/// What an answer of one of the three sign-in calls means.
pub enum Next {
    /// Finished: the token.
    In(Secret),
    /// A code is needed.
    Code { action: Secret, phone: Option<String> },
    /// New terms: a person reads and accepts them.
    Terms { action: Secret },
    /// A step this program does not know.
    Other,
    /// Not accepted, with what OvrC says about it, when that can be shown.
    Refused(Option<String>),
    /// OvrC does not talk to a program here, or wants proof of a browser.
    Browser,
    /// Taken, and nothing more is in it. The usual answer to "send a code".
    Fine,
    NoAnswer,
    Busy,
    Strange,
}

/// Read an answer of the sign-in. Also the device token, whatever else is in it. **A `nextActionId`
/// means "not finished", whatever the HTTP status says and even beside a token.**
pub fn read_sign_in(http: u16, body: &[u8], secrets: &[&str]) -> (Option<Secret>, Next) {
    let Ok(v) = serde_json::from_slice::<Value>(body) else {
        // A web page where an answer should be.
        let page = String::from_utf8_lossy(body).contains('<');
        return (None, match http {
            429 => Next::Busy,
            // The wall before OvrC that lets browsers pass and programs not.
            403 if page => Next::Browser,
            200..=299 if body.iter().all(u8::is_ascii_whitespace) => Next::Fine,
            // The page of a guest network, or of a server that is down: OvrC itself said nothing.
            200..=499 if page => Next::NoAnswer,
            500.. => Next::NoAnswer,
            _ => Next::Strange,
        });
    };
    let word = |k: &str| v.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let device = word("deviceToken").map(Secret::new);
    let m = &v["message"];
    if let Some(action) = word("nextActionId") {
        let next = match word("nextActionType").as_deref() {
            Some("mfa") => Next::Code { action: Secret::new(action), phone: word("maskedPhoneNumber") },
            Some("termsOfServiceUpdate") => Next::Terms { action: Secret::new(action) },
            _ => Next::Other,
        };
        return (device, next);
    }
    let low = m.to_string().to_lowercase();
    let next = match http {
        _ if !(200..300).contains(&http) && (low.contains("turnstile") || low.contains("captcha")) => Next::Browser,
        200..=299 => match word("accessToken") {
            Some(t) => Next::In(Secret::new(t)),
            None => Next::Fine,
        },
        429 => Next::Busy,
        400 | 401 | 403 if m.is_object() => Next::Refused(said(m, secrets)),
        502..=504 => Next::NoAnswer,
        _ => Next::Strange,
    };
    (device, next)
}

/// OvrC's own words about a refused sign-in: it may say that the account is locked. Left out when one
/// of the secrets, or the email, stands in it.
fn said(m: &Value, secrets: &[&str]) -> Option<String> {
    let s: String = m["description"].as_str().or(m["title"].as_str())?.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
    let (s, low) = (s.trim().to_string(), s.to_lowercase());
    let holds = secrets.iter().filter(|x| x.len() > 2).any(|x| low.contains(&x.to_lowercase()));
    (!s.is_empty() && !holds).then_some(s)
}

// ------------------------------------------------------------------- answers

/// What went wrong, for the sentence and for what happens next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    SignedOut,
    NotAllowed,
    BadQuestion,
    ControllerRefused,
    CannotTalk,
    CannotDo,
    OtherAccount,
    /// The controller believes it is registered already.
    Already,
    NotThere,
    /// Too many questions: not looked at.
    Busy,
    /// Nothing came back.
    NoAnswer,
    /// An answer nobody can read.
    Strange,
    /// This program did not send it.
    NotSent,
}

/// What came with a no, for the few places that have to look into it. It cannot be printed by accident.
#[derive(Clone, Default)]
pub struct Raw(pub Option<std::sync::Arc<Value>>);
impl std::fmt::Debug for Raw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<answer>")
    }
}

/// An answer that is not a good one. OvrC's own words are not shown from here on purpose.
#[derive(Clone, Debug)]
pub struct Trouble {
    pub kind: Kind,
    pub http: u16,
    pub code: i64,
    /// A sentence of our own that goes before the usual one for its kind.
    pub says: Option<AreaError>,
    /// The answer itself.
    pub raw: Raw,
}

impl Trouble {
    pub fn new(kind: Kind) -> Trouble {
        Trouble { kind, http: 0, code: 0, says: None, raw: Raw::default() }
    }
    pub fn said(kind: Kind, e: AreaError) -> Trouble {
        Trouble { says: Some(e), ..Trouble::new(kind) }
    }
    /// OvrC gave a clear no, so a change did not happen.
    pub fn clear(&self) -> bool {
        !matches!(self.kind, Kind::NoAnswer | Kind::Strange)
    }
    /// A no that proves that nothing was done: not allowed, not signed in, or the question itself was wrong. Every other
    /// error can come after the work was begun ("error communicating with device" says nothing about what came before it),
    /// so for what cannot be undone it only means: look.
    pub fn nothing_done(&self) -> bool {
        matches!(self.kind, Kind::NotAllowed | Kind::SignedOut | Kind::BadQuestion | Kind::NotSent) && !matches!(self.code, 2000 | 2004 | 2500)
    }
    /// The sign-in is good, and OvrC says no to this one call all the same.
    pub fn only_here(self) -> Trouble {
        let e = AreaError::new(403, "refused_here", "OvrC did not answer this one question, although you are signed in. The rest goes on. Try it again later.").with_detail(self.numbers());
        Trouble { kind: Kind::NotAllowed, says: Some(e), ..self }
    }
    /// The numbers, for whoever looks into it.
    pub fn numbers(&self) -> Value {
        json!({ "http": self.http, "code": self.code })
    }
}

pub const STRANGE: &str = "OvrC answered in a way this program does not know. It may have changed.";

impl From<Trouble> for AreaError {
    fn from(t: Trouble) -> AreaError {
        if let Some(e) = t.says {
            return e;
        }
        let (status, code, says) = match t.kind {
            Kind::SignedOut => (401, "not_signed_in", "OvrC wants you to sign in again."),
            Kind::NotAllowed => (403, "not_allowed", "Your OvrC account may not do this."),
            Kind::BadQuestion => (502, "bad_question", "OvrC did not understand the program. This is a fault in the program."),
            Kind::ControllerRefused => (502, "controller_refused", "The controller refused. That is usual while it is not registered."),
            Kind::CannotTalk => (502, "device_unreachable", "OvrC cannot talk to this device right now."),
            Kind::CannotDo => (501, "device_cannot", "This device cannot do that."),
            Kind::OtherAccount => (409, "other_account", "This controller still belongs to another Control4 account."),
            Kind::Already => (409, "already_registered", "The controller says it is registered already."),
            Kind::Busy => (429, "busy", "OvrC has too much to do right now. Nothing was changed. Try it again in a minute."),
            Kind::NotThere => (404, "not_found", "OvrC does not know this any more. Press Refresh."),
            Kind::NoAnswer => (504, "no_answer", "No answer from OvrC. Check the internet."),
            Kind::Strange => (502, "strange_answer", STRANGE),
            Kind::NotSent => (403, "not_sent", "Nothing was sent to OvrC."),
        };
        let e = AreaError::new(status, code, says);
        if t.http == 0 { e } else { e.with_detail(t.numbers()) }
    }
}

/// Read one answer: the data, or what is wrong. `change`: only a clear yes counts.
pub fn read(http: u16, body: &[u8], change: bool) -> Result<Value, Trouble> {
    let v: Option<Value> = if body.iter().all(u8::is_ascii_whitespace) { Some(Value::Null) } else { serde_json::from_slice(body).ok() };
    let m = v.as_ref().map(|v| &v["message"]).filter(|m| m.is_object());
    let code = m.and_then(|m| m["code"].as_i64().or_else(|| m["code"].as_str()?.trim().parse().ok()));
    // The real reason stands in here. It chooses the sentence and is never shown.
    let inner = m.map(|m| m.to_string()).unwrap_or_default();
    let t = |kind| Err(Trouble { kind, http, code: code.unwrap_or(0), says: None, raw: Raw(v.clone().map(std::sync::Arc::new)) });
    // A 403 that is no answer of OvrC may be an old key: the same as a sign-in that ran out.
    if http == 401 || (http == 403 && m.is_none()) {
        return t(Kind::SignedOut);
    }
    if http == 429 {
        return t(Kind::Busy);
    }
    if (200..300).contains(&http) && matches!(code, None | Some(0 | 51 | 200..=299)) {
        return match v {
            Some(v) => Ok(v),
            None => t(Kind::Strange),
        };
    }
    if inner.contains("CONTROLLER_REGISTERED_TO_ANOTHER_ACCOUNT") {
        return t(Kind::OtherAccount);
    }
    match (http, code) {
        (_, Some(1060)) | (403, _) => t(Kind::NotAllowed),
        (_, Some(3000 | 3001)) | (400, _) => t(Kind::BadQuestion),
        (_, Some(2004)) => t(if inner.contains("status code 403") { Kind::ControllerRefused } else { Kind::CannotTalk }),
        (_, Some(2500)) => t(Kind::CannotTalk),
        (_, Some(2000)) => t(if inner.to_lowercase().contains("already registered") { Kind::Already } else { Kind::CannotDo }),
        (404, _) => t(Kind::NotThere),
        // A read that says 200 with a number nobody has seen yet still has its data.
        (200..=299, _) if !change => v.clone().map_or_else(|| t(Kind::Strange), Ok),
        _ => t(Kind::Strange),
    }
}
