//! Cameras and recorders of a house (`native/OVRC-FULL.md`, slice 9).
//!
//! Every page of a camera is a row of [`PAGES`]: what OvrC calls it, which fields the program knows, and what each can be. A field
//! OvrC does not send is not shown and cannot be changed. What goes out is what OvrC's own page sends (`index-Ck7gTyar.js`,
//! December 2026): mostly one field alone, sometimes the whole of a few. So several changes under one yes go out one by one.
//!
//! * A house whose cameras were handed over to the owner is left alone: nothing is changed there, by nobody.
//! * A picture is asked for by a person with a click, shown, and not kept. The support sign-in of a recorder too.
//! * What erases recordings, the RAID, and taking the own access away are for a person only, who types a name.
//! * What OvrC's page has no form for is not guessed: the network ports, the Wi-Fi of a camera, restarts by the clock.

use super::change::What;
use super::control::{label, plain};
use super::gear::for_a_person;
use super::{first_time, is, layer, told, Todo as Any, Went};
use crate::house::{kind, name, number, rows, text, Place};
use crate::way::Tries;
use crate::wire::{Call, Id, Luma};
use crate::{now, soft, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    /// `set`: field and new value, in the words of [`PAGES`].
    Set { device: Id, page: &'static str, set: Value, person: bool },
    Back { device: Id, page: &'static str },
    Reset { device: Id },
    Siren { device: Id, on: bool },
    Name { device: Id, channel: i64, name: String },
    /// A disk of a recorder, or the card of a camera.
    Erase { device: Id, disk: Option<String> },
    Raid { device: Id, on: bool },
    RaidNew { device: Id, name: String, kind: &'static str, disks: Vec<i64> },
    RaidGone { device: Id, raid: String },
    /// Turn it for a moment, then stop it.
    Move { device: Id, to: &'static str, ms: u64, speed: i64 },
    Do { device: Id, act: Act },
    Gone { device: Id, act: Act },
    /// A watched area of a bridge.
    Bridge { device: Id, stream: i64, area: i64, set: Value },
    Users { device: Id, again: Option<&'static str> },
    HandOver { location: Id },
    AskAccess { location: Id, how_long: &'static str },
}

/// What a turning camera does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    SpotGo(i64),
    /// Where it looks now, under this number.
    SpotSave(i64, String),
    SpotName(i64, String),
    /// Its place becomes where it looks now.
    SpotHere(i64),
    PathGo(i64),
    PathStop(i64),
    /// Stops: place, and how many seconds. Without a number a new one.
    PathSet(i64, String, Vec<(i64, i64)>),
    TourGo(i64),
    TourStop(i64),
    TourStart(i64),
    TourSave(i64),
    TourCancel(i64),
    RowGo,
    RowStop,
    /// The place in the row, and the path there. 0: none.
    RowPut(i64, i64),
    TasksOn(bool),
    TasksSet(Value),
    FollowHome(bool),
    // Only for a person.
    SpotGone(i64),
    PathGone(i64),
    TourGone(i64),
    RowGone,
    TasksGone,
}
impl Act {
    fn deletes(&self) -> bool {
        matches!(self, Act::SpotGone(_) | Act::PathGone(_) | Act::TourGone(_) | Act::RowGone | Act::TasksGone)
    }
}

impl Todo {
    pub fn op(&self) -> &'static str {
        match self {
            Todo::Set { person: false, .. } => "camera_set",
            Todo::Set { .. } => "camera_messages",
            Todo::Back { .. } => "camera_back",
            Todo::Reset { .. } => "camera_picture_reset",
            Todo::Siren { .. } => "camera_siren",
            Todo::Name { .. } => "camera_name",
            Todo::Erase { .. } => "recorder_erase",
            Todo::Raid { .. } => "recorder_raid",
            Todo::RaidNew { .. } => "recorder_raid_new",
            Todo::RaidGone { .. } => "recorder_raid_delete",
            Todo::Move { .. } => "camera_move",
            Todo::Do { .. } => "camera_do",
            Todo::Gone { .. } => "camera_delete",
            Todo::Bridge { .. } => "bridge_area",
            Todo::Users { .. } => "recorder_users",
            Todo::HandOver { .. } => "cameras_hand_over",
            Todo::AskAccess { .. } => "cameras_ask_access",
        }
    }
    /// A location is looked at before anything else, a device together with itself.
    pub(super) fn whose(&self) -> Option<Id> {
        match self {
            Todo::HandOver { location } | Todo::AskAccess { location, .. } => Some(location.clone()),
            _ => None,
        }
    }
    fn device(&self) -> Option<&Id> {
        match self {
            Todo::Set { device, .. } | Todo::Back { device, .. } | Todo::Reset { device } | Todo::Siren { device, .. } | Todo::Name { device, .. } | Todo::Erase { device, .. } | Todo::Raid { device, .. } | Todo::RaidNew { device, .. } | Todo::RaidGone { device, .. } | Todo::Move { device, .. } | Todo::Do { device, .. } | Todo::Gone { device, .. } | Todo::Bridge { device, .. } | Todo::Users { device, .. } => Some(device),
            Todo::HandOver { .. } | Todo::AskAccess { .. } => None,
        }
    }
    pub fn ids(&self) -> Vec<(&'static str, String)> {
        let mut out: Vec<(&'static str, String)> = self.device().map(|d| ("device", d.to_string())).into_iter().collect();
        out.extend(self.whose().map(|l| ("location", l.to_string())));
        match self {
            Todo::Set { page, .. } | Todo::Back { page, .. } => out.push(("page", page.to_string())),
            Todo::Name { channel, .. } => out.push(("channel", channel.to_string())),
            _ => {}
        }
        out
    }
}

// ------------------------------------------------------------------- the pages

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum On {
    Camera,
    Recorder,
    Both,
    Bridge,
}
/// How a change goes out.
#[derive(Clone, Copy, PartialEq)]
enum Send {
    /// Each changed one alone.
    One,
    /// These always, the changed ones with them.
    With(&'static [&'static str]),
}
type Words = &'static [(&'static str, &'static str)];
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Flag,
    Num(i64, i64),
    Pick(Words),
    PickNum(&'static [(i64, &'static str)]),
    /// One of the list that stands beside it in the answer.
    From(&'static str),
    /// The same, but OvrC wants the place in that list.
    Index(&'static str),
    Text(usize),
    /// `HH:mm`
    Clock,
    /// `YYYY-MM-DD HH:mm`
    Moment,
    /// Corners of an area, 0 to 10000.
    Points,
    /// A line from one point to another, 0 to 10000.
    Arrow,
    /// A covered piece, 640 by 480.
    Rect,
    /// 9 rows of 16, 0 to 8.
    Grid,
    /// Days with from and to.
    Times,
}
#[derive(Clone)]
struct Field {
    key: String,
    label: String,
    kind: Kind,
    /// Only where the camera says yes to this.
    when: &'static str,
    warn: &'static str,
}
struct F(&'static str, &'static str, Kind, &'static str, &'static str);
struct Page {
    key: &'static str,
    luma: Luma,
    on: On,
    title: &'static str,
    says: &'static str,
    person: bool,
    send: Send,
    warn: &'static str,
    fields: &'static [F],
}

const FULL: i64 = 10_000;
const OFTEN: &[(i64, &str)] = &[(1, "1 time"), (2, "2 times"), (3, "3 times"), (4, "4 times"), (5, "5 times"), (10, "10 times"), (15, "15 times"), (20, "20 times"), (25, "25 times"), (30, "30 times"), (35, "35 times"), (40, "40 times"), (45, "45 times"), (50, "50 times")];
const QUALITY: Words = &[("lowest", "Lowest"), ("lower", "Lower"), ("medium", "Medium"), ("higher", "Higher"), ("highest", "Highest")];
const CORNERS: Words = &[("Top Left", "Top left"), ("Top Right", "Top right"), ("Bottom Left", "Bottom left"), ("Bottom Right", "Bottom right")];
const LAMP: Words = &[("flicker", "Blinks"), ("on", "Stays on"), ("off", "Off")];
const SEES: &[F] = &[
    F("humanDetection.switch", "Watch for people", Kind::Flag, "", ""),
    F("humanDetection.sensitivity", "How easily for people", Kind::Num(1, 100), "", ""),
    F("vehicleDetection.switch", "Watch for cars", Kind::Flag, "", ""),
    F("vehicleDetection.sensitivity", "How easily for cars", Kind::Num(1, 100), "", ""),
    F("nonMotorVehicleDetection.switch", "Watch for bicycles", Kind::Flag, "", ""),
    F("nonMotorVehicleDetection.sensitivity", "How easily for bicycles", Kind::Num(1, 100), "", ""),
    F("lightAlarm", "Turn its light on", Kind::Flag, "", ""),
    F("audioAlarm", "Sound its siren", Kind::Flag, "", "The siren is loud. It then sounds by itself."),
    F("triggerSdRecording", "Record on its card", Kind::Flag, "", ""),
    F("triggerSdCardSnapshot", "Keep a picture on its card", Kind::Flag, "", ""),
    F("saveSourcePicture", "Keep the whole picture", Kind::Flag, "", ""),
    F("saveTargetPicture", "Keep the picture of what it saw", Kind::Flag, "", ""),
    F("ptzSmartTracking", "Follow what it saw", Kind::Flag, "", ""),
];
const TIMES: &[F] = &[F("items", "Days and hours", Kind::Times, "", "")];
const ALARM_TIMES: &str = "When it may do so. Outside these hours it stays still.";

const fn page(key: &'static str, luma: Luma, on: On, title: &'static str, says: &'static str, send: Send, fields: &'static [F]) -> Page {
    Page { key, luma, on, title, says, person: false, send, warn: "", fields }
}

static PAGES: [Page; 26] = [
    // The picture.
    page("picture", Luma::Image, On::Camera, "Picture", "How bright, sharp and colourful the picture is, by day and by night.", Send::One, &[
        F("brightness", "Brightness", Kind::Num(0, 100), "", ""),
        F("contrast", "Contrast", Kind::Num(0, 100), "", ""),
        F("hue", "Hue", Kind::Num(0, 100), "", ""),
        F("saturation", "Colour", Kind::Num(0, 100), "", ""),
        F("sharpness", "Sharpness", Kind::Num(0, 255), "", ""),
        F("noiseReduction", "Less noise in the picture", Kind::Num(0, 255), "", ""),
        F("rotation", "Turn the picture", Kind::Pick(&[("0", "Not at all"), ("90", "90 degrees"), ("180", "180 degrees"), ("270", "270 degrees")]), "rotationSupported", "Areas, lines and covered pieces that were drawn before no longer fit the picture."),
        F("mirror", "Swap left and right", Kind::Flag, "mirrorSupported", "Areas, lines and covered pieces that were drawn before no longer fit the picture."),
        F("flip", "Upside down", Kind::Flag, "flipSupported", "Areas, lines and covered pieces that were drawn before no longer fit the picture."),
        F("frequency", "Mains frequency", Kind::Pick(&[("50HZ", "50 Hz"), ("60HZ", "60 Hz")]), "", "The camera restarts, so for about a minute it shows and records nothing."),
        F("antiflickerMode", "Against flickering light", Kind::Pick(&[("OFF", "Off"), ("50HZ", "50 Hz"), ("60HZ", "60 Hz")]), "", ""),
        F("dayNightMode", "Day and night", Kind::From("dayNightModeValuesSupported"), "", ""),
        F("dayNightModeAutoSensitivity", "How easily it changes to night", Kind::Pick(&[("low", "Late"), ("mid", "In between"), ("high", "Early")]), "", ""),
        F("dayNightModeAutoDelay", "Seconds until it changes", Kind::Num(2, 120), "", ""),
        F("dayNightModeTimingDayTime", "Day begins", Kind::Clock, "", ""),
        F("dayNightModeTimingNightTime", "Night begins", Kind::Clock, "", ""),
        F("illuminationMode", "Light at night", Kind::Pick(&[("whiteLight", "White light"), ("irLight", "Infrared, which nobody sees")]), "", ""),
        F("whiteLight", "White light", Kind::Pick(&[("off", "Off"), ("auto", "By itself"), ("manual", "By hand")]), "", ""),
        F("whiteLightStrength", "How strong the white light is", Kind::Num(1, 100), "", ""),
        F("infraredMode", "Infrared", Kind::Pick(&[("auto", "By itself"), ("on", "On"), ("off", "Off")]), "", ""),
        F("smartIR", "Infrared that does not dazzle", Kind::Flag, "", ""),
        F("smartIRLevel", "How strong the infrared is", Kind::PickNum(&[(0, "Weak"), (1, "In between"), (2, "Strong")]), "", ""),
        F("smartIRV2", "Infrared that does not dazzle", Kind::Pick(&[("off", "Off"), ("auto", "By itself"), ("manual", "By hand")]), "", ""),
        F("smartIRV2Level", "How strong the infrared is", Kind::Num(0, 100), "", ""),
        F("whiteBalanceMode", "White balance", Kind::Pick(&[("auto", "By itself"), ("manual", "By hand"), ("indoor", "Inside"), ("outdoor", "Outside")]), "", ""),
        F("exposureCompensation", "Against bright light", Kind::Pick(&[("OFF", "Off"), ("HWDR", "Even out light and dark"), ("HLC", "Dim bright lamps"), ("BLC", "Brighten what stands before a light")]), "", ""),
        F("wdrLevel", "How much it evens out", Kind::Pick(&[("low", "A little"), ("medium", "In between"), ("high", "Much")]), "", ""),
        F("blcLocation", "Where it brightens", Kind::Pick(&[("Auto", "By itself"), ("Up", "Above"), ("Down", "Below"), ("Left", "Left"), ("Right", "Right"), ("Mid", "In the middle")]), "", ""),
        F("shutterMode", "Shutter", Kind::PickNum(&[(0, "By itself"), (1, "By hand")]), "", ""),
        F("shutterValue", "Shutter time", Kind::Index("shutterValuesSupported"), "", ""),
        F("shutterUpLimit", "Longest shutter time", Kind::Index("shutterValuesSupported"), "", ""),
    ]),
    page("words", Luma::Words, On::Camera, "Words in the picture", "The name and the time that stand in the picture, and in which corner.", Send::With(&[]), &[
        F("name.on", "Show the name", Kind::Flag, "", ""),
        F("name.value", "Name in the picture", Kind::Text(32), "", ""),
        F("name.corner", "Corner of the name", Kind::Pick(CORNERS), "", ""),
        F("time.on", "Show the time", Kind::Flag, "", ""),
        F("time.value", "How the date is written", Kind::Pick(&[("year-month-day", "Year-month-day"), ("month-day-year", "Month-day-year"), ("day-month-year", "Day-month-year")]), "", ""),
        F("time.corner", "Corner of the time", Kind::Pick(CORNERS), "", ""),
    ]),
    page("covered", Luma::Masks, On::Camera, "Covered pieces", "Pieces of the picture that are black, for example the window of a neighbour. One switch for all four.", Send::With(&[]), &[
        F("on", "Cover them", Kind::Flag, "", "Without them the camera shows and records what was covered."),
        F("1", "Piece 1", Kind::Rect, "", ""),
        F("2", "Piece 2", Kind::Rect, "", ""),
        F("3", "Piece 3", Kind::Rect, "", ""),
        F("4", "Piece 4", Kind::Rect, "", ""),
    ]),
    // The fields come from the streams it has.
    page("video", Luma::Video, On::Camera, "Video quality", "How fine the video is. Finer takes more room on the disk and more of the network.", Send::One, &[]),
    page("stream", Luma::Stream, On::Camera, "Video for other programs", "The stream that Control4 and other programs take from the camera.", Send::With(&["resolution", "frameRate", "encodeType", "bitRateType", "maxBitRate"]), &[
        F("resolution", "Size", Kind::From("resolutionList"), "", ""),
        F("frameRate", "Pictures in a second", Kind::Num(1, 30), "", ""),
        F("encodeType", "Kind of video", Kind::From("encodeTypeList"), "", "A touch screen or a driver that does not know this kind shows no picture any more."),
        F("bitRateType", "Amount of data", Kind::From("bitRateTypeList"), "", ""),
        F("maxBitRate", "Most data", Kind::From("maxBitRateList"), "", ""),
    ]),
    page("sound", Luma::Sound, On::Camera, "Sound", "The microphone and the speaker of the camera.", Send::One, &[
        F("microphoneEnabled", "Microphone", Kind::Flag, "microphoneSupported", "OvrC's own page also takes the siren out of the area and the line when the microphone goes off. This program does not: look there yourself. In some places people must be told when sound is recorded."),
        F("microphoneSensitivity", "How well it hears", Kind::Num(0, 100), "microphoneSupported", ""),
        F("speakerVolume", "How loud its speaker is", Kind::Num(0, 100), "speakerSupported", ""),
        F("videoQuality", "Video quality", Kind::Pick(&[("high", "High"), ("medium", "Medium"), ("balanced", "Balanced")]), "", ""),
    ]),
    // Where it watches.
    page("motion", Luma::Motion, On::Camera, "Movement", "Where in the picture movement counts, and how easily: 0 is never, 8 is at once.", Send::One, &[
        F("enabled", "Watch for movement", Kind::Flag, "", ""),
        F("sensitivities", "Where, and how easily", Kind::Grid, "", ""),
        F("triggerSdRecording", "Record on its card", Kind::Flag, "", ""),
        F("triggerSdCardSnapshot", "Keep a picture on its card", Kind::Flag, "", ""),
    ]),
    page("motion_times", Luma::MotionTimes, On::Camera, "Movement: hours", ALARM_TIMES, Send::One, TIMES),
    page("area", Luma::Area, On::Camera, "Areas", "Up to four areas. It tells when somebody goes in. Areas and lines cannot be on together.", Send::One, &[
        F("intrusionDetectionEnabled", "Watch the areas", Kind::Flag, "", ""),
        F("intrusionArea1", "Area 1", Kind::Points, "", ""),
        F("intrusionArea2", "Area 2", Kind::Points, "", ""),
        F("intrusionArea3", "Area 3", Kind::Points, "", ""),
        F("intrusionArea4", "Area 4", Kind::Points, "", ""),
    ]),
    page("area_times", Luma::AreaTimes, On::Camera, "Areas: hours", ALARM_TIMES, Send::One, TIMES),
    page("line", Luma::Line, On::Camera, "Lines", "Up to four lines. It tells when somebody crosses one. Areas and lines cannot be on together.", Send::One, &[
        F("lineCrossingDetectionEnabled", "Watch the lines", Kind::Flag, "", ""),
        F("line1", "Line 1", Kind::Arrow, "", ""),
        F("line2", "Line 2", Kind::Arrow, "", ""),
        F("line3", "Line 3", Kind::Arrow, "", ""),
        F("line4", "Line 4", Kind::Arrow, "", ""),
    ]),
    page("line_times", Luma::LineTimes, On::Camera, "Lines: hours", ALARM_TIMES, Send::One, TIMES),
    // What it does then.
    page("siren", Luma::Siren, On::Camera, "Siren", "What the camera calls out when an area or a line is touched.", Send::One, &[
        F("voice", "What it says", Kind::From("availableVoices"), "", ""),
        F("repeat", "How often", Kind::PickNum(OFTEN), "", ""),
        F("volume", "How loud", Kind::Num(0, 100), "", ""),
    ]),
    page("siren_times", Luma::SirenTimes, On::Camera, "Siren: hours", ALARM_TIMES, Send::One, TIMES),
    page("flash", Luma::Flash, On::Camera, "Warning light", "The light of the camera when an area or a line is touched.", Send::One, &[
        F("lightMode", "What the light does", Kind::Pick(&[("flicker", "Blinks"), ("on", "Stays on")]), "", ""),
        F("daylightMode", "By day", Kind::Pick(LAMP), "", ""),
        F("nightlightMode", "At night", Kind::Pick(LAMP), "", ""),
        F("frequency", "How fast it blinks", Kind::Pick(&[("low", "Slowly"), ("medium", "In between"), ("high", "Fast")]), "", ""),
        F("duration", "For how many seconds", Kind::PickNum(&[(1, "1 second"), (3, "3 seconds"), (5, "5 seconds"), (10, "10 seconds"), (20, "20 seconds"), (30, "30 seconds")]), "", ""),
    ]),
    page("flash_times", Luma::FlashTimes, On::Camera, "Warning light: hours", ALARM_TIMES, Send::One, TIMES),
    page("flood", Luma::Flood, On::Camera, "Floodlight", "The lamp of a floodlight camera.", Send::One, &[
        F("mode", "When it is on", Kind::Pick(&[("off", "Off"), ("schedule", "By the clock"), ("auto", "By itself")]), "", ""),
        F("brightness", "How bright", Kind::Num(1, 100), "", ""),
        F("temperature", "Colour of the light", Kind::PickNum(&[(2700, "2700 K, warm"), (3000, "3000 K"), (3500, "3500 K"), (4000, "4000 K"), (4500, "4500 K"), (5000, "5000 K, cold")]), "", ""),
    ]),
    page("flood_times", Luma::Flood, On::Camera, "Floodlight: hours", "From when to when it is on, when it goes by the clock.", Send::With(&["scheduleStart", "scheduleEnd"]), &[
        F("scheduleStart", "On at", Kind::Clock, "", ""),
        F("scheduleEnd", "Off at", Kind::Clock, "", ""),
    ]),
    // Turning.
    page("home", Luma::Home, On::Camera, "Where it goes back to", "What a turning camera does when nobody turned it for a while. The number is the one of the place, the path or the tour.", Send::With(&["waitTime", "run", "location", "number"]), &[
        F("run", "Go back by itself", Kind::Flag, "", ""),
        F("waitTime", "After how many seconds", Kind::Num(7, 180), "", ""),
        F("location", "What it does then", Kind::Pick(&[("Preset", "Go to a place"), ("Trace", "Run a path"), ("Patrol", "Run a tour"), ("Random Scanning", "Look around at random"), ("Boundary Scanning", "Look from edge to edge")]), "", ""),
        F("number", "Number of it", Kind::Num(0, 89), "", ""),
    ]),
    page("follow", Luma::Follow, On::Camera, "Following", "How a turning camera follows a person or a car.", Send::One, &[
        F("smartTrackingMode", "Following", Kind::Pick(&[("auto", "By itself"), ("manual", "By hand")]), "", ""),
        F("returnToHome", "Seconds until it goes back", Kind::Num(3, 100), "", ""),
        F("motionlessDuration", "Seconds it waits when nothing moves", Kind::Num(5, 100), "", ""),
        F("manualControlRTH", "Seconds until it goes back when you turned it", Kind::Num(3, 100), "", ""),
    ]),
    // Recording.
    page("card", Luma::Card, On::Camera, "Card in the camera", "What the camera keeps on its own card.", Send::One, &[
        F("enableRecording", "Record on the card", Kind::Flag, "", "Off means the card gets nothing new from now on."),
        F("overwriteDisk", "Write over the oldest when it is full", Kind::Flag, "", "Off means it stops recording when the card is full."),
        F("recordingStream", "Which video", Kind::PickNum(&[(1, "Main"), (2, "Small"), (3, "Third")]), "", ""),
        F("preRecordingTime", "Seconds from before something happened", Kind::PickNum(&[(0, "None"), (3, "3 seconds"), (6, "6 seconds")]), "", ""),
    ]),
    page("card_times", Luma::CardTimes, On::Camera, "Card: hours", "When it records on the card.", Send::One, TIMES),
    page("recording", Luma::Recording, On::Recorder, "Recording", "Whether the recorder records, and what it does when its disks are full.", Send::With(&["enableRecording", "overwriteHardDrive"]), &[
        F("enableRecording", "Record", Kind::Flag, "", "Off means nothing is recorded in this house from now on."),
        F("overwriteHardDrive", "Write over the oldest when it is full", Kind::Flag, "", "Off means it stops recording when the disks are full."),
    ]),
    page("clock", Luma::Clock, On::Both, "Clock", "The clock behind every recording. It also gives cameras behind a recorder their time.", Send::With(&["name", "daylightSavingTimeEnabled", "synchronizeType", "ntpServer", "ntpSyncInterval", "timeFormat", "currentTime"]), &[
        F("synchronizeType", "Where it gets the time", Kind::Pick(&[("NTP", "From the internet"), ("PC", "From this computer, now"), ("manually", "By hand")]), "", ""),
        F("name", "Time zone", Kind::From("zoneList"), "", ""),
        F("daylightSavingTimeEnabled", "Summer time", Kind::Flag, "", ""),
        F("ntpServer", "Clock on the internet", Kind::Text(64), "", ""),
        F("ntpSyncInterval", "How often it looks there", Kind::Num(1, 10_080), "", ""),
        F("timeFormat", "12 or 24 hours", Kind::Pick(&[("12h", "12 hours"), ("24h", "24 hours")]), "timeFormatSupported", ""),
        F("currentTime", "Its time", Kind::Moment, "", ""),
    ]),
    // The owner gets them, on his own phone. The fields come from its cameras.
    Page { key: "messages", luma: Luma::Push, on: On::Recorder, title: "Messages to the owner", says: "Which cameras send a message to the phone of the owner when somebody crosses a line or goes into an area.", person: true, send: Send::One, warn: "The owner gets more or fewer messages on his phone. Tell him before you change it.", fields: &[] },
    page("bridge_sees", Luma::BridgeSees, On::Bridge, "What the bridge looks for", "What the bridge tells you about in the pictures of its cameras.", Send::With(&["personDetection", "vehicleDetection"]), &[
        F("personDetection", "People", Kind::Flag, "", ""),
        F("vehicleDetection", "Cars", Kind::Flag, "", ""),
    ]),
];

fn page_of(key: &str) -> AreaResult<&'static Page> {
    PAGES.iter().find(|p| p.key == key).ok_or_else(|| bad(format!("There is no such page. They are: {}.", PAGES.iter().map(|p| p.key).collect::<Vec<_>>().join(", "))))
}
/// The page and what is only there because of what OvrC sent.
fn fields(p: &Page, v: &Value) -> Vec<Field> {
    let one = |f: &F, at: &str, before: &str| Field { key: format!("{at}{}", f.0), label: format!("{before}{}", f.1), kind: f.2, when: f.3, warn: f.4 };
    let mut out: Vec<Field> = p.fields.iter().map(|f| one(f, "", "")).collect();
    match p.luma {
        Luma::Area | Luma::Line => out.extend(SEES.iter().map(|f| one(f, "", ""))),
        Luma::Video => {
            for (id, n) in [("1", "Main video"), ("4", "Video for other programs")].into_iter().filter(|(id, _)| v[id].is_object()) {
                let limit = number(&v[id], "frameRateLimit").unwrap_or(30).max(1);
                let rate = number(&v[id], "frameRate").unwrap_or(1).max(1);
                let mut all = vec![
                    F("resolution", "size", Kind::From("resolutionList"), "", ""),
                    F("videoQuality", "quality", Kind::Pick(QUALITY), "", ""),
                    F("frameRate", "pictures in a second", Kind::Num(1, limit), "", ""),
                    F("bitrateType", "amount of data", Kind::Pick(&[("CBR", "Always the same"), ("VBR", "As much as it needs")]), "", ""),
                    F("bitrate", "most data", Kind::From("bitrateList"), "", ""),
                ];
                if id != "4" {
                    all.push(F("frameInterval", "pictures until a whole one", Kind::Num(rate, 60 * rate), "", ""));
                    all.push(F("videoCompression", "kind of video", Kind::From("videoCompressionList"), "", "A touch screen or a driver that does not know this kind shows no picture any more."));
                }
                out.extend(all.iter().map(|f| one(f, &format!("{id}."), &format!("{n}: "))));
            }
        }
        Luma::Push => {
            for (ch, r) in v.as_object().into_iter().flatten() {
                let n = text(r, "cameraName").unwrap_or_else(|| format!("Camera {ch}"));
                out.extend([F("lineCrossing", "somebody crosses a line", Kind::Flag, "live", ""), F("intrusionZone", "somebody is in an area", Kind::Flag, "live", "")].iter().map(|f| one(f, &format!("{ch}."), &format!("{n}: "))));
            }
        }
        _ => {}
    }
    out
}

fn bad(m: impl Into<String>) -> AreaError {
    AreaError::bad_request(m)
}
/// `a.b` in an answer.
fn at<'a>(v: &'a Value, key: &str) -> &'a Value {
    key.split('.').fold(v, |v, k| &v[k])
}
fn put(v: &mut Value, key: &str, new: Value) {
    let mut p = v;
    for k in key.split('.') {
        p = &mut p[k];
    }
    *p = new;
}
/// What stands beside a field.
fn beside<'a>(v: &'a Value, key: &str, other: &str) -> &'a Value {
    match key.rsplit_once('.') { Some((up, _)) => &at(v, up)[other], None => &v[other] }
}
fn list(v: &Value) -> Vec<&Value> {
    v.as_array().into_iter().flatten().collect()
}
/// The corner OvrC's page would name, out of where the words stand.
fn corner(v: &Value) -> &'static str {
    let (x, y) = (number(v, "x").unwrap_or(0), number(v, "y").unwrap_or(0));
    match (x > FULL - x, y > FULL - y) { (true, true) => "Bottom Right", (false, true) => "Bottom Left", (true, false) => "Top Right", (false, false) => "Top Left" }
}
/// Where OvrC's page puts them for that corner.
fn place_of(corner: &str) -> (i64, i64) {
    match corner { "Top Right" => (9500, 0), "Bottom Right" => (9000, 9500), "Bottom Left" => (0, 9500), _ => (0, 0) }
}

/// The answer in the shape the fields of a page name.
fn shape(p: &Page, raw: &Value, device: &Value) -> Value {
    let raw = layer(raw);
    match p.luma {
        Luma::Words => {
            let one = |k: &str| match &raw[k] { o if o.is_object() => json!({ "on": o["enabled"], "value": o["value"], "corner": corner(o) }), _ => Value::Null };
            json!({ "name": one("deviceName"), "time": one("timeFormat") })
        }
        Luma::Stream => {
            let mut v = raw["stream"].clone();
            for o in list(&raw["options"]) {
                if let Some(n) = text(o, "name") {
                    v[format!("{}List", if n == "bitRateList" { "maxBitRate" } else { &n })] = o["values"].clone();
                }
            }
            v
        }
        Luma::Video => {
            let mut v = json!({ "channelId": raw["channelId"] });
            list(&raw["streams"]).into_iter().filter_map(|s| Some((s.get("streamId").and_then(plain)?, s))).for_each(|(id, s)| v[id] = s.clone());
            v
        }
        Luma::Masks if raw["videoMask1"].is_object() => {
            let mut v = json!({ "on": raw["videoMask1"]["switch"] });
            for n in ["1", "2", "3", "4"] {
                let r = &raw[format!("videoMask{n}")]["rectangle"];
                v[n] = json!({ "X": number(r, "X").unwrap_or(0), "Y": number(r, "Y").unwrap_or(0), "width": number(r, "width").unwrap_or(0), "height": number(r, "height").unwrap_or(0) });
            }
            v
        }
        Luma::Push => {
            let mut v = json!({});
            for r in list(&raw["pushNotifications"]) {
                if let Some(ch) = r.get("channelId").and_then(plain) {
                    v[ch] = json!({ "cameraName": r["cameraName"], "lineCrossing": r["lineCrossing"], "intrusionZone": r["intrusionZone"], "live": text(r, "channelStatus").is_none_or(|s| !s.eq_ignore_ascii_case("offline")), "channelId": r["channelId"] });
                }
            }
            v
        }
        Luma::Area => {
            let mut v = raw.clone();
            // An area that was never drawn is not in the answer.
            (1..=4).map(|n| format!("intrusionArea{n}")).filter(|_| raw["intrusionDetectionEnabled"].is_boolean()).for_each(|k| if !v[&k].is_array() { v[&k] = json!([]) });
            v
        }
        Luma::Flood => {
            let mut v = raw.clone();
            if v["mode"] == "manual" {
                v["mode"] = json!("off");
            }
            v
        }
        Luma::MotionTimes | Luma::AreaTimes | Luma::LineTimes | Luma::SirenTimes | Luma::FlashTimes | Luma::CardTimes if raw.is_object() => json!({ "items": raw["items"].as_array().cloned().unwrap_or_default() }),
        Luma::Clock => {
            let mut v = raw.clone();
            v["zoneList"] = zones(&device["widgets"]).unwrap_or_default();
            v
        }
        _ => raw.clone(),
    }
}
/// The time zones this device can take: they come with its page, not with its clock.
fn zones(widgets: &Value) -> Option<Value> {
    list(widgets).into_iter().find_map(|w| {
        let its = matches!(text(w, "type").as_deref(), Some("LUMA_CONFIGURE_TIME_SETTINGS" | "CONFIGURE_X20")) && w["options"].as_array().is_some_and(|o| !o.is_empty());
        if its { Some(w["options"].clone()) } else { zones(&w["widgets"]) }
    })
}

/// What goes out for these changes, one body for each call.
fn bodies(p: &Page, raw: &Value, new: &Value, changed: &[&str]) -> Vec<Value> {
    let raw = layer(raw);
    match p.luma {
        Luma::Words => {
            let one = |k: &str, api: &str| {
                let (mut o, n) = (raw[api].clone(), &new[k]);
                let c = n["corner"].as_str().unwrap_or("Top Left");
                (o["enabled"], o["value"], o["position"]) = (n["on"].clone(), n["value"].clone(), json!(c));
                // Untouched words stay to the point where they are.
                if changed.contains(&format!("{k}.corner").as_str()) {
                    let (x, y) = place_of(c);
                    (o["x"], o["y"]) = (json!(x), json!(y));
                }
                o
            };
            vec![json!({ "channelId": "1", "timeFormat": one("time", "timeFormat"), "deviceName": one("name", "deviceName") })]
        }
        Luma::Masks => {
            let mut b = json!({});
            for n in ["1", "2", "3", "4"] {
                b[format!("videoMask{n}")] = json!({ "rectangle": new[n], "switch": new["on"] });
            }
            vec![b]
        }
        Luma::Video => changed.iter().filter_map(|k| k.split_once('.')).map(|(id, k)| { let mut s = json!({ "streamId": new[id]["streamId"] }); s[k] = new[id][k].clone(); json!({ "channelId": new["channelId"], "streams": [s] }) }).collect(),
        Luma::Push => {
            let mut ch: Vec<&str> = changed.iter().filter_map(|k| Some(k.split_once('.')?.0)).collect();
            ch.dedup();
            ch.into_iter().map(|c| json!({ "pushNotifications": [{ "channelId": new[c]["channelId"], "lineCrossing": new[c]["lineCrossing"], "intrusionZone": new[c]["intrusionZone"] }] })).collect()
        }
        _ => {
            // A field inside another goes out with the whole of it.
            let mut tops: Vec<&str> = changed.iter().map(|k| k.split('.').next().unwrap_or(k)).collect();
            tops.dedup();
            let Send::With(also) = p.send else { return tops.into_iter().map(|k| json!({ k: new[k] })).collect() };
            let mut b = json!({});
            also.iter().filter(|k| !new[**k].is_null()).chain(tops.iter()).for_each(|k| b[*k] = new[*k].clone());
            if p.luma == Luma::Clock {
                match new["synchronizeType"].as_str() {
                    Some("PC") => b["currentTime"] = json!(chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()),
                    Some("NTP") => _ = b.as_object_mut().map(|m| m.remove("currentTime")),
                    _ => {}
                }
            }
            if p.luma == Luma::Home && !matches!(new["location"].as_str(), Some("Preset" | "Trace" | "Patrol")) {
                b["number"] = Value::Null;
            }
            vec![b]
        }
    }
}

const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
fn clock(s: &str) -> bool {
    s.split_once(':').is_some_and(|(h, m)| h.len() == 2 && m.len() == 2 && h.parse::<u32>().is_ok_and(|h| h < 24) && m.parse::<u32>().is_ok_and(|m| m < 60))
}
fn point(v: &Value, most: i64) -> Option<(i64, i64)> {
    Some((number(v, "x")?, number(v, "y")?)).filter(|(x, y)| (0..=most).contains(x) && (0..=most).contains(y))
}
/// Do two sides of an area cross? Then the camera cannot tell in from out.
fn crosses(p: &[(i64, i64)]) -> bool {
    let side = |a: (i64, i64), b: (i64, i64), c: (i64, i64)| ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).signum();
    let n = p.len();
    (0..n).any(|i| {
        ((i + 2)..n).filter(|j| (*j + 1) % n != i).any(|j| {
            let (a, b, c, d) = (p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]);
            side(a, b, c) * side(a, b, d) <= 0 && side(c, d, a) * side(c, d, b) <= 0
        })
    })
}
/// The new value as OvrC wants it, or what is wrong with it.
fn checked(f: &Field, v: &Value, old: &Value) -> AreaResult<Value> {
    let wrong = |s: String| bad(format!("{}: {s}", f.label));
    let was = at(old, &f.key);
    let same_kind = |s: &str| if was.is_number() { s.parse::<i64>().map_or(json!(s), |n| json!(n)) } else { json!(s) };
    match f.kind {
        Kind::Flag => v.as_bool().map(Value::Bool).ok_or_else(|| wrong("give true or false.".into())),
        Kind::Num(a, b) => {
            let n = v.as_i64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| (a..=b).contains(n)).ok_or_else(|| wrong(format!("give a number from {a} to {b}.")))?;
            Ok(if was.is_string() { json!(n.to_string()) } else { json!(n) })
        }
        Kind::Pick(l) => {
            let s = plain(v).unwrap_or_default();
            if l.iter().any(|x| x.0 == s) { Ok(same_kind(&s)) } else { Err(wrong(format!("it is one of {}.", l.iter().map(|x| x.0).collect::<Vec<_>>().join(", ")))) }
        }
        Kind::PickNum(l) => {
            let n = v.as_i64().or_else(|| v.as_str()?.trim().parse().ok());
            let n = n.filter(|n| l.iter().any(|x| x.0 == *n)).ok_or_else(|| wrong(format!("it is one of {}.", l.iter().map(|x| x.0.to_string()).collect::<Vec<_>>().join(", "))))?;
            Ok(if was.is_string() { json!(n.to_string()) } else { json!(n) })
        }
        Kind::From(k) => {
            let all = choices(f, old);
            let s = plain(v).unwrap_or_default();
            all.into_iter().find(|c| plain(&c.0).as_deref() == Some(&s)).map(|c| c.0).ok_or_else(|| wrong(if list(beside(old, &f.key, k)).is_empty() { "OvrC does not say what it can be here.".into() } else { "the camera cannot do that.".into() }))
        }
        Kind::Index(k) => v.as_i64().filter(|n| *n >= 0 && (*n as usize) < list(beside(old, &f.key, k)).len()).map(|n| json!(n)).ok_or_else(|| wrong("the camera cannot do that.".into())),
        Kind::Text(most) => v.as_str().ok_or_else(|| wrong("give a text.".into())).and_then(|s| label(s, most)).map(|s| json!(s)),
        Kind::Clock => v.as_str().filter(|s| clock(s)).map(|s| json!(s)).ok_or_else(|| wrong("a time is written like 07:30.".into())),
        Kind::Moment => v.as_str().filter(|s| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").is_ok()).map(|s| json!(s)).ok_or_else(|| wrong("a time is written like 2026-12-24 18:30.".into())),
        Kind::Points => {
            let p: Option<Vec<(i64, i64)>> = v.as_array().and_then(|l| l.iter().map(|p| point(p, FULL)).collect());
            let p = p.filter(|p| p.is_empty() || (4..=6).contains(&p.len())).ok_or_else(|| wrong("an area has 4 to 6 corners, or none.".into()))?;
            if crosses(&p) {
                return Err(wrong("the sides of the area cross each other.".into()));
            }
            Ok(json!(p.iter().map(|(x, y)| json!({ "x": x, "y": y })).collect::<Vec<_>>()))
        }
        Kind::Arrow => {
            let ends = point(&v["startPoint"], FULL).zip(point(&v["endPoint"], FULL)).filter(|(a, b)| a != b);
            let way = v["direction"].as_str().filter(|d| ["aToB", "bToA", "both"].contains(d));
            let ((a, b), way) = ends.zip(way).ok_or_else(|| wrong("a line has a beginning, an end and a direction (aToB, bToA or both).".into()))?;
            Ok(json!({ "startPoint": { "x": a.0, "y": a.1 }, "endPoint": { "x": b.0, "y": b.1 }, "direction": way }))
        }
        Kind::Rect => {
            let n = |k: &str| number(v, k).filter(|n| *n >= 0);
            let r = n("X").zip(n("Y")).zip(n("width").zip(n("height"))).filter(|((x, y), (w, h))| x + w <= 640 && y + h <= 480);
            let ((x, y), (w, h)) = r.ok_or_else(|| wrong("the piece has to lie inside the picture, 640 by 480.".into()))?;
            Ok(json!({ "X": x, "Y": y, "width": w, "height": h }))
        }
        Kind::Grid => {
            let good = v.as_array().is_some_and(|l| l.len() == 9 && l.iter().all(|r| r.as_array().is_some_and(|r| r.len() == 16 && r.iter().all(|n| n.as_i64().is_some_and(|n| (0..=8).contains(&n))))));
            if good { Ok(v.clone()) } else { Err(wrong("9 rows of 16 numbers from 0 to 8.".into())) }
        }
        Kind::Times => {
            let quarter = |s: &str| clock(s) && (s == "23:59" || ["00", "15", "30", "45"].contains(&&s[3..]));
            let one = |i: &Value| {
                let (d, a, b) = (i["day"].as_str()?, i["start"].as_str()?, i["end"].as_str()?);
                (DAYS.contains(&d) && quarter(a) && quarter(b) && a < b).then(|| json!({ "day": d, "start": a, "end": b }))
            };
            let l: Vec<Value> = v.as_array().and_then(|l| l.iter().map(one).collect()).ok_or_else(|| wrong("a day (monday), from and to in quarters of an hour. The day ends at 23:59.".into()))?;
            if l.is_empty() { Err(wrong("choose at least one day. To have it never, switch the thing itself off.".into())) } else { Ok(json!(l)) }
        }
    }
}
/// Value and word of what a field can be.
fn choices(f: &Field, v: &Value) -> Vec<(Value, String)> {
    match f.kind {
        Kind::Pick(l) => l.iter().map(|(k, w)| (json!(k), w.to_string())).collect(),
        Kind::PickNum(l) => l.iter().map(|(k, w)| (json!(k), w.to_string())).collect(),
        Kind::From(k) => list(beside(v, &f.key, k)).into_iter().filter_map(|x| {
            let id = if x.is_object() { ["id", "value"].iter().find_map(|k| x.get(*k))?.clone() } else { x.clone() };
            let w = text(x, "label").or_else(|| text(x, "name")).or_else(|| plain(&id))?;
            Some((id, w))
        }).collect(),
        Kind::Index(k) => list(beside(v, &f.key, k)).iter().enumerate().filter_map(|(i, x)| Some((json!(i), plain(x).or_else(|| text(x, "name"))?))).collect(),
        _ => Vec::new(),
    }
}
fn kind_told(k: Kind) -> &'static str {
    match k {
        Kind::Flag => "flag",
        Kind::Num(..) => "number",
        Kind::Pick(_) | Kind::PickNum(_) | Kind::From(_) | Kind::Index(_) => "choice",
        Kind::Text(_) => "text",
        Kind::Clock => "clock",
        Kind::Moment => "moment",
        Kind::Points => "area",
        Kind::Arrow => "line",
        Kind::Rect => "piece",
        Kind::Grid => "grid",
        Kind::Times => "times",
    }
}
fn in_words(f: &Field, v: &Value, all: &Value) -> String {
    match f.kind {
        Kind::Flag => if v == &json!(true) { "on" } else { "off" }.into(),
        Kind::Points => match list(v).len() { 0 => "nothing".into(), n => format!("an area with {n} corners") },
        Kind::Arrow => if v.is_object() { "a line".into() } else { "nothing".into() },
        Kind::Rect => match (number(v, "width"), number(v, "height")) { (Some(w), Some(h)) if w > 0 && h > 0 => format!("a piece of {w} by {h}"), _ => "nothing".into() },
        Kind::Grid => { let n = list(v).iter().flat_map(|r| list(r)).filter(|n| n.as_i64() != Some(0)).count(); format!("{n} of 144 fields") }
        Kind::Times => list(v).iter().map(|i| format!("{} {} to {}", text(i, "day").unwrap_or_default(), text(i, "start").unwrap_or_default(), text(i, "end").unwrap_or_default())).collect::<Vec<_>>().join(", "),
        _ => {
            let s = plain(v).unwrap_or_default();
            choices(f, all).into_iter().find(|c| plain(&c.0).as_deref() == Some(&s)).map_or(if s.is_empty() { "nothing".into() } else { s }, |c| c.1)
        }
    }
}
/// Is this field one of this camera?
fn there(f: &Field, v: &Value) -> bool {
    (!at(v, &f.key).is_null() || (f.kind == Kind::Arrow && v["lineCrossingDetectionEnabled"].is_boolean())) && (f.when.is_empty() || beside(v, &f.key, f.when) != &json!(false))
}

// ------------------------------------------------------------------- what comes in

const MOVES: [(&str, &str); 9] = [("Up", "up"), ("Down", "down"), ("Left", "to the left"), ("Right", "to the right"), ("ZoomIn", "nearer"), ("ZoomOut", "farther away"), ("Near", "to something near, for the focus"), ("Far", "to something far, for the focus"), ("OneKeyFocus", "sharp by itself")];
const RAIDS: [(&str, &str, usize); 5] = [("0", "RAID_TYPE_0", 2), ("1", "RAID_TYPE_1", 2), ("5", "RAID_TYPE_5", 3), ("6", "RAID_TYPE_6", 4), ("10", "RAID_TYPE_10", 4)];
const HOW_LONG: [(&str, &str); 4] = [("12h", "for 12 hours"), ("24h", "for 24 hours"), ("48h", "for 48 hours"), ("PERMANENT ACCESS", "for good")];
/// The sign-ins of a recorder: our word, the field of its name.
const SIGN_INS: [(&str, &str, &str, &str); 3] = [("admin", "supportAdminUsername", "supportAdminPassword", "For looking at it yourself"), ("control4", "systemConnectUsername", "systemConnectPassword", "For OvrC and Control4"), ("onvif", "supportOnvifUsername", "supportOnvifPassword", "For other programs (ONVIF)")];
const HOLD: [i64; 8] = [15, 20, 25, 30, 60, 120, 180, 240];
const TASKS: [&str; 5] = ["Preset", "Trace", "Patrol", "Random Scanning", "Boundary Scanning"];

fn act(a: &Args) -> AreaResult<Act> {
    let n = || a.i64("number").and_then(|n| if (1..=255).contains(&n) { Ok(n) } else { Err(bad("The number is not right.")) });
    let called = |most: usize| label(a.str("name")?, most);
    Ok(match a.str("what")? {
        "spot_go" => Act::SpotGo(n()?),
        "spot_save" => Act::SpotSave(n()?, called(12)?),
        "spot_name" => Act::SpotName(n()?, called(12)?),
        "spot_here" => Act::SpotHere(n()?),
        "path_go" => Act::PathGo(n()?),
        "path_stop" => Act::PathStop(n()?),
        "path_set" => {
            let l: Option<Vec<(i64, i64)>> = a.get("stops").and_then(Value::as_array).and_then(|l| l.iter().map(|s| Some((number(s, "spot")?, number(s, "seconds").filter(|s| HOLD.contains(s))?))).collect());
            let l = l.filter(|l| (1..=8).contains(&l.len())).ok_or_else(|| bad("A path has 1 to 8 stops, each with a place (spot) and 15, 20, 25, 30, 60, 120, 180 or 240 seconds."))?;
            Act::PathSet(Some(n()?).filter(|n| (1..=8).contains(n)).ok_or_else(|| bad("Paths have the numbers 1 to 8."))?, called(10)?, l)
        }
        "tour_go" => Act::TourGo(n()?),
        "tour_stop" => Act::TourStop(n()?),
        "tour_start" => Act::TourStart(n()?),
        "tour_save" => Act::TourSave(n()?),
        "tour_cancel" => Act::TourCancel(n()?),
        "row_go" => Act::RowGo,
        "row_stop" => Act::RowStop,
        "row_put" => Act::RowPut(a.i64("place")?, a.i64("path")?),
        "tasks_on" => Act::TasksOn(a.bool("on")?),
        "tasks_set" => {
            let one = |t: &Value| {
                let (from, to, f) = (t["from"].as_str().filter(|s| clock(s))?, t["to"].as_str().filter(|s| clock(s))?, t["do"].as_str().filter(|f| TASKS.contains(f))?);
                (from < to).then(|| json!({ "startTime": from, "endTime": to, "ptzFunction": f, "ptzFunctionId": number(t, "number").unwrap_or(0) }))
            };
            let l: Option<Vec<Value>> = a.get("tasks").and_then(Value::as_array).and_then(|l| l.iter().map(one).collect());
            Act::TasksSet(json!(l.filter(|l| !l.is_empty()).ok_or_else(|| bad(format!("Each one has from, to, do ({}) and number.", TASKS.join(", "))))?))
        }
        "follow_home" => Act::FollowHome(a.bool("on")?),
        "spot" => Act::SpotGone(n()?),
        "path" => Act::PathGone(n()?),
        "tour" => Act::TourGone(n()?),
        "row" => Act::RowGone,
        "tasks" => Act::TasksGone,
        _ => return Err(bad("The program does not know what to do (what).")),
    })
}

pub(super) fn from(op: &str, a: &Args) -> AreaResult<Option<Todo>> {
    let device = || Id::new(a.str("device")?);
    let set = || a.get("set").filter(|s| s.as_object().is_some_and(|m| !m.is_empty())).cloned().ok_or_else(|| bad("Say what changes: set, with the field and its new value."));
    Ok(Some(match op {
        "camera_set" | "camera_messages" => {
            let person = op == "camera_messages";
            Todo::Set { device: device()?, page: if person { "messages" } else { page_of(a.str("page")?)?.key }, set: set()?, person }
        }
        "camera_back" => Todo::Back { device: device()?, page: page_of(a.str("page")?)?.key },
        "camera_picture_reset" => Todo::Reset { device: device()? },
        "camera_siren" => Todo::Siren { device: device()?, on: a.bool("on")? },
        "camera_name" => Todo::Name { device: device()?, channel: a.i64("channel")?, name: label(a.str("name")?, 32)? },
        "recorder_erase" => Todo::Erase { device: device()?, disk: a.get("disk").and_then(plain) },
        "recorder_raid" => Todo::Raid { device: device()?, on: a.bool("on")? },
        "recorder_raid_new" => {
            let k = a.get("kind").and_then(plain).unwrap_or_default();
            let k = RAIDS.iter().find(|r| r.0 == k).ok_or_else(|| bad("The kind is 0, 1, 5, 6 or 10."))?;
            let disks: Option<Vec<i64>> = a.get("disks").and_then(Value::as_array).and_then(|l| l.iter().map(Value::as_i64).collect());
            let mut disks = disks.ok_or_else(|| bad("Give the places of the disks."))?;
            disks.sort_unstable();
            disks.dedup();
            if disks.len() < k.2 {
                return Err(bad(format!("RAID {} needs at least {} disks.", k.0, k.2)));
            }
            Todo::RaidNew { device: device()?, name: label(a.str("name")?, 32)?, kind: k.1, disks }
        }
        "recorder_raid_delete" => Todo::RaidGone { device: device()?, raid: a.get("raid").and_then(plain).ok_or_else(|| bad("Say which RAID."))? },
        "camera_move" => {
            let to = MOVES.iter().find(|m| Some(m.0) == a.str("to").ok()).ok_or_else(|| bad(format!("It moves: {}.", MOVES.map(|m| m.0).join(", "))))?.0;
            let (ms, speed) = (a.i64_or("ms", 500)?, a.i64_or("speed", 4)?);
            if !(100..=5000).contains(&ms) || !(1..=10).contains(&speed) {
                return Err(bad("ms is 100 to 5000, speed 1 to 10."));
            }
            Todo::Move { device: device()?, to, ms: ms as u64, speed }
        }
        "camera_do" | "camera_delete" => {
            let act = act(a)?;
            match (op, act.deletes()) {
                ("camera_do", true) => return Err(for_a_person("What was deleted on a camera does not come back.".into())),
                ("camera_do", false) => Todo::Do { device: device()?, act },
                (_, true) => Todo::Gone { device: device()?, act },
                _ => return Err(bad("what is one of: spot, path, tour, row, tasks.")),
            }
        }
        "bridge_area" => {
            let (stream, area) = (a.i64("stream")?, a.i64("area")?);
            if !(0..=3).contains(&area) || stream < 0 {
                return Err(bad("The areas are 0 to 3."));
            }
            Todo::Bridge { device: device()?, stream, area, set: set()? }
        }
        "recorder_users" => {
            let again = a.opt_str("again")?.map(|w| SIGN_INS.iter().find(|s| s.0 == w).map(|s| s.0).ok_or_else(|| bad("again is admin, control4 or onvif."))).transpose()?;
            Todo::Users { device: device()?, again }
        }
        "cameras_hand_over" => Todo::HandOver { location: Id::new(a.str("location")?)? },
        "cameras_ask_access" => {
            let w = a.str("how_long")?;
            Todo::AskAccess { location: Id::new(a.str("location")?)?, how_long: HOW_LONG.iter().find(|h| h.0 == w).ok_or_else(|| bad("how_long is 12h, 24h, 48h or PERMANENT ACCESS."))?.0 }
        }
        _ => return Ok(None),
    }))
}

// ------------------------------------------------------------------- the desk

/// What a device is for these pages.
fn on(v: &Value) -> Option<On> {
    match kind(v).0.as_str() {
        "CAMERA" => Some(On::Camera),
        "NVR" => Some(On::Recorder),
        // OvrC's word for a bridge is not known, so it has to say so itself.
        k if k.contains("BRIDGE") || text(v, "model").is_some_and(|m| m.to_ascii_uppercase().contains("BRIDGE")) => Some(On::Bridge),
        _ => None,
    }
}
fn has(p: &Page, on: On) -> bool {
    p.on == on || (p.on == On::Both && on != On::Bridge)
}
/// A day out of what OvrC says about recordings.
fn day(v: &Value, k: &str) -> Option<String> {
    text(v, k).map(|s| s.get(..16).unwrap_or(&s).replace('T', " "))
}
const GIVEN: &str = "The cameras of this house belong to the owner alone now. To work on them, ask him for access first.";

impl Desk {
    pub(super) async fn cameras_do(&self, t: &Todo, said: Option<String>) -> AreaResult {
        match t {
            Todo::Set { device, page, set, person } => self.camera_set(t, device, page_of(page)?, set, *person, said).await,
            Todo::Back { device, page } => {
                let kept = self.kept_record(&format!("camera {page}"), device).ok_or_else(|| AreaError::not_found("Nothing was changed on this page from this computer, so there is nothing to put back."))?;
                self.camera_set(t, device, page_of(page)?, &kept.1, false, said).await
            }
            Todo::Reset { device } => self.picture_reset(t, device, said).await,
            Todo::Siren { device, on } => self.siren(t, device, *on, said).await,
            Todo::Name { device, channel, name } => self.channel_name(t, device, *channel, name, said).await,
            Todo::Erase { device, disk } => self.erase(t, device, disk.as_deref(), said).await,
            Todo::Raid { device, on } => self.raid(t, device, *on, said).await,
            Todo::RaidNew { device, name, kind, disks } => self.raid_new(t, device, name, kind, disks, said).await,
            Todo::RaidGone { device, raid } => self.raid_gone(t, device, raid, said).await,
            Todo::Move { device, to, ms, speed } => self.turn(t, device, to, *ms, *speed, said).await,
            Todo::Do { device, act } | Todo::Gone { device, act } => self.camera_act(t, device, act, said).await,
            Todo::Bridge { device, stream, area, set } => self.bridge_area(t, device, *stream, *area, set, said).await,
            Todo::Users { device, again } => self.recorder_users(t, device, *again, said).await,
            Todo::HandOver { location } => self.hand_over(t, location, said).await,
            Todo::AskAccess { location, how_long } => self.ask_access(t, location, how_long, said).await,
        }
    }
    fn ask_camera(&self, t: &Todo, said: &Option<String>, name: &str, says: &str, warnings: Vec<String>, typed: Option<String>) -> AreaResult<()> {
        self.asked(&Any::Cameras(Box::new(t.clone())), said, name, says, warnings.into_iter().filter(|w| !w.is_empty()).collect(), typed)
    }
    fn ready_luma(&self, what: Luma, of: &Id, body: Value) -> AreaResult<super::Ready> {
        self.prepared(What::Luma { what, of: of.clone(), body })
    }
    async fn see(&self, what: Luma, of: &Id, more: &[(&'static str, i64)], again: bool) -> AreaResult<Value> {
        let key = format!("luma:{of}:{}{}", what.path(), more.iter().map(|(k, n)| format!(":{k}{n}")).collect::<String>());
        Ok(self.got(&key, 30, again, Call::Luma { what, of: of.clone(), more: more.to_vec() }, Tries::Once).await?.v.clone())
    }
    /// `None`: this one does not have it, or OvrC gets nothing out of it now.
    async fn see_soft(&self, what: Luma, of: &Id, again: bool) -> AreaResult<Option<Value>> {
        soft(self.see(what, of, &[], again).await)
    }
    /// The state of the owner's hand over, out of the header of the house.
    async fn cameras_given(&self, l: &Id, again: bool) -> AreaResult<Option<(bool, Value)>> {
        let g = soft(self.got(&format!("header:{l}"), 60, again, Call::LocationHeader(l.clone()), Tries::Once).await)?;
        Ok(g.map(|g| { let s = ["item", "location", "data"].iter().find_map(|k| g.v.get(*k).filter(|x| x.is_object())).unwrap_or(&g.v)["surveillance"].clone(); (is(&s, "isHandoffComplete") == Some(true), s) }))
    }
    async fn his_camera(&self, id: &Id, fresh: bool) -> AreaResult<(Value, Place, On)> {
        let (v, place) = self.his_device(id, fresh).await?;
        let on = on(&v).ok_or_else(|| bad("This is not a camera and not a recorder."))?;
        Ok((v, place, on))
    }
    /// The same, it answers, and the owner did not take the cameras to himself.
    async fn camera_to_change(&self, id: &Id, said: bool) -> AreaResult<(String, Value, Place, On)> {
        let (v, place, on) = self.his_camera(id, said).await?;
        self.it_answers(&v)?;
        match self.cameras_given(&Id::new(&place.id)?, true).await? {
            Some((false, _)) => Ok((name(&v), v, place, on)),
            Some((true, _)) => Err(AreaError::new(409, "cameras_given", format!("{GIVEN} Nothing was sent."))),
            None => Err(AreaError::conflict("OvrC does not say right now whose the cameras of this house are. Nothing was sent. Try it again in a minute.")),
        }
    }

    // --------------------------------------------------------------- looking

    pub(super) async fn cameras(&self, a: &Args) -> AreaResult {
        let (l, again) = (Id::new(a.str("location")?)?, a.bool_or("again", false)?);
        self.refuse_shared(Some(&l), None, false).await?;
        let place = self.place(&l).await?;
        let g = self.device_rows(&l, again).await?;
        let rooms = self.rooms(&l).await?;
        let all: Vec<Value> = rows(&g.v, &["items"])?.iter().filter_map(|d| {
            let line = crate::house::Line::of(d);
            Some(json!({ "device": text(d, "deviceId")?, "name": name(d), "is": match on(d)? { On::Recorder => "recorder", On::Bridge => "bridge", _ => "camera" }, "model": text(d, "model"), "room": text(d, "roomId").and_then(|r| rooms.get(&r).cloned()), "address": crate::house::at_address(d), "state": line.key(), "state_says": line.says() }))
        }).collect();
        let given = self.cameras_given(&l, again).await?;
        let is_given = given.as_ref().map(|g| g.0);
        let says = match (is_given, all.len()) {
            (Some(true), _) => GIVEN.to_string(),
            (_, 0) => "OvrC shows no camera and no recorder in this house.".into(),
            (_, 1) => "1 camera or recorder.".into(),
            (_, n) => format!("{n} cameras and recorders."),
        };
        Ok(json!({ "at": now(), "location": l.as_str(), "house": place.name, "devices": all, "given": is_given, "given_at": given.as_ref().and_then(|g| day(&g.1, "handoffStartDate")), "access": given.as_ref().and_then(|g| text(&g.1, "duration")), "how_long": HOW_LONG.map(|h| json!({ "how_long": h.0, "says": h.1 })), "says": says }))
    }
    /// Its pages. What is in them is asked when one is opened.
    pub(super) async fn camera(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let (v, place, on) = self.his_camera(&id, false).await?;
        let given = self.cameras_given(&Id::new(&place.id)?, false).await?.map(|g| g.0);
        let why = if given == Some(true) { Some(GIVEN.to_string()) } else { self.it_answers(&v).err().map(|e| e.message) };
        let pages: Vec<Value> = PAGES.iter().filter(|p| has(p, on)).map(|p| json!({ "page": p.key, "title": p.title, "says": p.says, "person": p.person, "back": !p.person && self.has_kept(&format!("camera {}", p.key), &id) })).collect();
        Ok(json!({ "at": now(), "device": id.as_str(), "name": name(&v), "is": match on { On::Recorder => "recorder", On::Bridge => "bridge", _ => "camera" }, "model": text(&v, "model"), "location": { "id": place.id, "name": place.name }, "pages": pages, "can_change": why.is_none(), "why_not": why }))
    }
    pub(super) async fn camera_page(&self, a: &Args) -> AreaResult {
        let (id, p) = (Id::new(a.str("device")?)?, page_of(a.str("page")?)?);
        let (v, _, on) = self.his_camera(&id, false).await?;
        if !has(p, on) {
            return Err(bad("This device has no such page."));
        }
        let more: &[_] = if p.luma == Luma::Words { &[("channelId", 1)] } else { &[] };
        let now_ = json!({ "at": now(), "device": id.as_str(), "name": name(&v), "page": p.key, "title": p.title, "about": p.says, "person": p.person, "back": !p.person && self.has_kept(&format!("camera {}", p.key), &id) });
        let Some(raw) = soft(self.see(p.luma, &id, more, a.bool_or("again", false)?).await)? else {
            let mut n = now_;
            (n["known"], n["fields"], n["says"]) = (json!(false), json!([]), json!("OvrC gets nothing about this out of it. Either it cannot do this, or it does not answer now."));
            return Ok(n);
        };
        let s = shape(p, &raw, &v);
        let told: Vec<Value> = fields(p, &s).iter().filter(|f| there(f, &s)).map(|f| {
            let (from, to) = match f.kind { Kind::Num(a, b) => (Some(a), Some(b)), Kind::Text(m) => (None, Some(m as i64)), _ => (None, None) };
            let all: Vec<Value> = choices(f, &s).into_iter().map(|(v, w)| json!({ "value": v, "label": w })).collect();
            let value = at(&s, &f.key);
            json!({ "key": f.key, "label": f.label, "kind": kind_told(f.kind), "value": value, "words": in_words(f, value, &s), "from": from, "to": to, "choices": all })
        }).collect();
        let mut n = now_;
        (n["known"], n["says"]) = (json!(!told.is_empty()), json!(if told.is_empty() { "This one says nothing the program knows about it." } else { p.says }));
        n["fields"] = json!(told);
        Ok(n)
    }
    /// One still picture. It is shown and not kept, so it does not go through the memory either.
    pub(super) async fn camera_picture(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let (v, place, on) = self.his_camera(&id, true).await?;
        if self.cameras_given(&Id::new(&place.id)?, true).await?.is_none_or(|g| g.0) {
            return Err(AreaError::new(409, "cameras_given", GIVEN));
        }
        let channel = a.opt_i64("channel")?;
        let call = match on { On::Bridge => Call::BridgePicture { device: id.clone(), stream: channel.unwrap_or(0) }, _ => Call::Picture { device: id.clone(), channel } };
        let v2 = self.ask(call, Tries::Once).await.map_err(AreaError::from)?;
        let r = v2.get("result").filter(|r| r.is_object()).unwrap_or(&v2);
        let data = text(r, "data").ok_or_else(|| AreaError::not_found("The camera gave no picture. Look whether it answers."))?;
        let (mime, data) = match data.split_once(";base64,") { Some((m, d)) => (m.trim_start_matches("data:").to_string(), d.to_string()), None => (text(r, "mime").unwrap_or_else(|| "image/jpeg".into()), data) };
        Ok(json!({ "at": now(), "device": id.as_str(), "name": name(&v), "channel": channel, "mime": mime, "data": data }))
    }
    /// The channels, and which of the two ways this recorder has.
    async fn channels(&self, id: &Id, again: bool) -> AreaResult<Option<(Luma, Vec<Value>)>> {
        for way in [Luma::Channels, Luma::OtherChannels] {
            if let Some(l) = self.see_soft(way, id, again).await?.and_then(|v| layer(&v)["channels"].as_array().cloned()).filter(|l| !l.is_empty()) {
                return Ok(Some((way, l)));
            }
        }
        Ok(None)
    }
    pub(super) async fn recorder(&self, a: &Args) -> AreaResult {
        let (id, again) = (Id::new(a.str("device")?)?, a.bool_or("again", false)?);
        let (v, place, on) = self.his_camera(&id, false).await?;
        let channels = if on == On::Recorder { self.channels(&id, again).await? } else { None };
        let disks = self.see_soft(Luma::Disks, &id, again).await?.map(|v| layer(&v)["disks"].as_array().cloned().unwrap_or_default());
        let (raid, sets, raid_disks, space) = if on == On::Recorder {
            let raid = self.see_soft(Luma::Raid, &id, again).await?.and_then(|v| is(layer(&v), "raidEnabled"));
            if raid.is_some() { (raid, self.see_soft(Luma::RaidSets, &id, again).await?, self.see_soft(Luma::RaidDisks, &id, again).await?, self.see_soft(Luma::RaidSpace, &id, again).await?) } else { (None, None, None, None) }
        } else {
            (None, None, None, None)
        };
        let alive = self.see_soft(Luma::State, &id, again).await?.and_then(|v| is(layer(&v), "nvrConnected"));
        let ports = self.see_soft(Luma::NetPorts, &id, again).await?;
        let gb = |v: &Value, k: &str| v.get(k).and_then(|n| n.as_f64().or_else(|| n.as_str()?.trim().parse().ok()));
        let disks: Vec<Value> = disks.iter().flatten().map(|d| json!({ "disk": d.get("id").and_then(plain), "name": text(d, "name"), "status": text(d, "status"), "free": gb(d, "freeSpace"), "size": gb(d, "capacity").or_else(|| gb(d, "totalSpace")), "from": day(d, "recordPeriodStart"), "to": day(d, "recordPeriodEnd"), "model": text(d, "model") })).collect();
        let l = |v: &Option<Value>, k: &str| v.as_ref().map(|v| layer(v)[k].as_array().cloned().unwrap_or_default()).unwrap_or_default();
        let ports: Vec<Value> = ports.as_ref().and_then(|v| layer(v).as_object()).into_iter().flatten().filter(|(_, v)| v.is_number()).map(|(k, v)| json!({ "name": port_word(k), "port": v })).collect();
        let channel = |c: &Value| json!({ "channel": number(c, "number"), "name": text(c, "cameraName").or_else(|| text(c, "name")), "about": text(c, "desc"), "online": text(c, "status").map(|s| s.eq_ignore_ascii_case("online")) });
        Ok(json!({
            "at": now(), "device": id.as_str(), "name": name(&v), "is": if on == On::Recorder { "recorder" } else { "camera" }, "location": { "id": place.id, "name": place.name },
            "channels": channels.as_ref().map(|c| c.1.iter().map(channel).collect::<Vec<_>>()), "can_name": channels.is_some(), "connected": alive, "disks": disks, "ports": ports,
            "ports_says": "OvrC's page only shows these ports and has no form for them. Change them on the page of the device itself.",
            "raid": raid.map(|on| json!({
                "on": on,
                "sets": l(&sets, "raidArrays").iter().map(|r| json!({ "raid": r.get("raidId").and_then(plain), "name": text(r, "name"), "kind": text(r, "raidType"), "size": gb(r, "totalSpace"), "status": text(r, "status") })).collect::<Vec<_>>(),
                "disks": l(&raid_disks, "diskInfo").iter().map(|d| json!({ "place": number(d, "slotIndex"), "size": gb(d, "totalSpace"), "status": text(d, "status"), "model": text(d, "model") })).collect::<Vec<_>>(),
                "space": l(&space, "diskList").iter().map(|d| json!({ "name": text(d, "diskName"), "free": gb(d, "freeSpace"), "size": gb(d, "totalSpace"), "status": text(d, "status"), "to": day(d, "recordPeriodEnd") })).collect::<Vec<_>>(),
            })),
            "says": match (&channels, disks.is_empty()) { (Some(c), _) if c.1.len() == 1 => "1 camera on it.".to_string(), (Some(c), _) => format!("{} cameras on it.", c.1.len()), (None, false) => "This is what it records on.".into(), _ => "OvrC gets nothing out of it. Look whether it answers.".into() },
        }))
    }
    pub(super) async fn camera_ptz(&self, a: &Args) -> AreaResult {
        let (id, again) = (Id::new(a.str("device")?)?, a.bool_or("again", false)?);
        let (v, _, on) = self.his_camera(&id, false).await?;
        if on != On::Camera {
            return Err(bad("This is not a camera."));
        }
        let see = |what: Luma| self.see_soft(what, &id, again);
        let l = |v: Option<Value>, k: &str| v.map(|v| layer(&v)[k].as_array().cloned().unwrap_or_default());
        let picture = see(Luma::Image).await?;
        let spots = l(see(Luma::Spots).await?, "presets");
        let can = |k: &str| picture.as_ref().and_then(|p| is(layer(p), k));
        let turns = can("panTiltSupported").unwrap_or(false) || spots.as_ref().is_some_and(|s| !s.is_empty());
        let (paths, row, tours, tasks, on, lock) = if turns {
            (l(see(Luma::Paths).await?, "traces"), l(see(Luma::Row).await?, "groups"), l(see(Luma::Tours).await?, "patrols"), l(see(Luma::Tasks).await?, "tasks"), see(Luma::TasksOn).await?, see(Luma::Lock).await?)
        } else {
            (None, None, None, None, None, None)
        };
        let named = |l: Option<Vec<Value>>, id: &str, name: &str| l.unwrap_or_default().iter().filter_map(|x| Some(json!({ "number": number(x, id)?, "name": text(x, name) }))).collect::<Vec<_>>();
        let paths: Vec<Value> = paths.unwrap_or_default().iter().filter_map(|p| Some(json!({ "number": number(p, "traceId").or_else(|| p.get("traceId").and_then(plain)?.parse().ok())?, "name": text(p, "traceName"), "stops": list(&p["presets"]).into_iter().map(|s| json!({ "spot": s["presetId"], "seconds": s["presetHoldTime"] })).collect::<Vec<_>>() }))).collect();
        let row: Vec<Value> = row.unwrap_or_default().iter().map(|g| json!({ "place": g["index"], "path": g["traceId"], "name": text(g, "traceName") })).collect();
        let tasks: Vec<Value> = tasks.unwrap_or_default().iter().map(|t| json!({ "from": t["startTime"], "to": t["endTime"], "do": t["ptzFunction"], "number": t["ptzFunctionId"] })).collect();
        let moves: Vec<Value> = MOVES.iter().filter(|m| match m.0 { "Up" | "Down" | "Left" | "Right" => turns, "ZoomIn" | "ZoomOut" => can("zoomSupported") != Some(false), _ => can("focusSupported") != Some(false) }).map(|m| json!({ "to": m.0, "says": m.1 })).collect();
        Ok(json!({
            "at": now(), "device": id.as_str(), "name": name(&v), "turns": turns, "moves": moves, "spots": named(spots, "id", "presetName"), "paths": paths, "row": row, "tours": named(tours, "patrolId", "patrolName"), "tasks": tasks,
            "tasks_on": on.as_ref().and_then(|v| is(layer(v), "status")), "follow_home": lock.as_ref().and_then(|v| is(layer(v), "ptzLock")), "seconds": HOLD, "task_kinds": TASKS,
            "says": if turns { "Places it can look at, paths from place to place, and tours it learned from you." } else { "This camera does not turn by itself." },
        }))
    }
    pub(super) async fn bridge_areas(&self, a: &Args) -> AreaResult {
        let (id, stream) = (Id::new(a.str("device")?)?, a.i64_or("stream", 0)?);
        let (v, _, on) = self.his_camera(&id, false).await?;
        if on != On::Bridge {
            return Err(bad("This is not a bridge."));
        }
        let raw = soft(self.see(Luma::BridgeAreas, &id, &[("streamIndex", stream)], a.bool_or("again", false)?).await)?;
        let known = raw.is_some();
        if let Some(area) = a.opt_i64("area")? {
            let corners = raw.as_ref().and_then(|r| regions(r).into_iter().find(|r| r["area"] == area)).map_or(json!([]), |r| r["points"].clone());
            let one = self.see(Luma::BridgeArea, &id, &[("streamIndex", stream), ("regionId", area)], a.bool_or("again", false)?).await?;
            return Ok(json!({ "at": now(), "device": id.as_str(), "name": name(&v), "stream": stream, "known": true, "area": region(layer(&one), area, corners), "says": "What the bridge looks for in this area." }));
        }
        Ok(json!({ "at": now(), "device": id.as_str(), "name": name(&v), "stream": stream, "known": known, "areas": raw.as_ref().map(regions).unwrap_or_default(), "says": if known { "Up to four areas in the picture of each camera." } else { "OvrC gets nothing about this out of the bridge now." } }))
    }
    /// The support sign-ins of a recorder: straight to the person who asked, and kept nowhere.
    pub(super) async fn recorder_sign_in(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let (v, place, _) = self.his_camera(&id, true).await?;
        let s = self.sign_ins(&id, &place).await?;
        let all: Vec<Value> = SIGN_INS.iter().filter(|x| text(&s, x.1).is_some()).map(|x| json!({ "which": x.0, "says": x.3, "user": text(&s, x.1), "password": text(&s, x.2) })).collect();
        Ok(json!({ "device": id.as_str(), "name": name(&v), "sign_ins": all, "says": if all.is_empty() { "OvrC has no support sign-in for it." } else { "They open the page of the recorder. The program does not keep them, and they are gone when you close this." } }))
    }
    async fn sign_ins(&self, id: &Id, place: &Place) -> AreaResult<Value> {
        let all = self.all_customers(false).await?;
        let c = all.list.iter().find(|c| c.locations.iter().any(|l| l.id == place.id)).ok_or_else(|| AreaError::not_found("OvrC does not show the customer of this house."))?;
        let v = self.ask(Call::RecorderSignIn { device: id.clone(), location: Id::new(&place.id)?, customer: Id::new(&c.id)? }, Tries::Once).await.map_err(AreaError::from)?;
        Ok(layer(&v).clone())
    }

    // --------------------------------------------------------------- changing a page

    async fn camera_set(&self, t: &Todo, id: &Id, p: &'static Page, set: &Value, person: bool, said: Option<String>) -> AreaResult {
        if p.person && !person {
            return Err(for_a_person("This goes to the phone of the owner.".into()));
        }
        let (n, v, place, on) = self.camera_to_change(id, said.is_some()).await?;
        if !has(p, on) {
            return Err(bad("This device has no such page."));
        }
        let more: &[_] = if p.luma == Luma::Words { &[("channelId", 1)] } else { &[] };
        let raw = self.see(p.luma, id, more, true).await?;
        let old = shape(p, &raw, &v);
        let all = fields(p, &old);
        let mut new = old.clone();
        let (mut words, mut warnings, mut changed, mut kept) = (Vec::new(), vec![p.warn.to_string()], Vec::new(), json!({}));
        for (k, x) in set.as_object().into_iter().flatten() {
            let f = all.iter().find(|f| f.key == *k && there(f, &old)).ok_or_else(|| bad(format!("\"{k}\" is not on this page of this device. Take the keys from camera_page.")))?;
            let (was, x) = (at(&old, k).clone(), checked(f, x, &old)?);
            if was == x {
                continue;
            }
            words.push(if was.is_null() { format!("{} to {}", f.label, in_words(f, &x, &old)) } else { format!("{} to {}, now {}", f.label, in_words(f, &x, &old), in_words(f, &was, &old)) });
            if !warnings.iter().any(|w| w == f.warn) {
                warnings.push(f.warn.into());
            }
            put(&mut new, k, x);
            if !was.is_null() {
                kept[k] = was;
            }
            changed.push(f.key.as_str());
        }
        if changed.is_empty() {
            return Ok(json!({ "sent": false, "done": true, "says": "It is like this already." }));
        }
        if p.luma == Luma::Words && new["name"]["corner"] == new["time"]["corner"] && new["name"].is_object() && new["time"].is_object() {
            return Err(bad("The name and the time cannot stand in the same corner."));
        }
        if p.luma == Luma::Home && new["run"] == true && new["location"].as_str().is_none_or(str::is_empty) {
            return Err(bad("Choose first what it does then."));
        }
        // A camera watches lines or areas, never both.
        let other = match p.luma { Luma::Line if new["lineCrossingDetectionEnabled"] == true && old["lineCrossingDetectionEnabled"] != true => Some((Luma::Area, "intrusionDetectionEnabled", "areas")), Luma::Area if new["intrusionDetectionEnabled"] == true && old["intrusionDetectionEnabled"] != true => Some((Luma::Line, "lineCrossingDetectionEnabled", "lines")), _ => None };
        if let Some((l, k, w)) = other {
            if self.see_soft(l, id, true).await?.and_then(|v| is(layer(&v), k)) == Some(true) {
                return Err(AreaError::conflict(format!("This camera watches {w} now, and it cannot do both. Switch the {w} off first.")));
            }
        }
        let says = format!("\"{}\" of \"{n}\" at {place}: set {}?", p.title, words.join("; "));
        warnings.push(first_time("change it on OvrC's own page of this device."));
        self.ask_camera(t, &said, &n, &says, warnings, None)?;
        let _busy = self.begin(id.as_str())?;
        let out = bodies(p, &raw, &new, &changed);
        let count = out.len();
        let mut went: Option<Went> = None;
        for (i, b) in out.into_iter().enumerate() {
            let ready = self.ready_luma(p.luma, id, b)?;
            if i == 0 && !matches!(t, Todo::Back { .. }) {
                self.keep_record(&format!("camera {}", p.key), id, kept.clone())?;
            }
            match self.send(ready).await {
                Ok(w) => {
                    let clear = w.clear();
                    went = Some(w);
                    if !clear {
                        break;
                    }
                }
                Err(e) if i > 0 => {
                    self.stale(&[&format!("luma:{id}:{}", p.luma.path())]);
                    return Ok(json!({ "sent": true, "clear": true, "done": false, "says": format!("OvrC took {i} of {count} changes and refused the next one, so the program stopped there. {}", e.message), "device": id.as_str(), "page": p.key }));
                }
                Err(e) => return Err(e),
            }
        }
        let went = went.ok_or_else(|| AreaError::conflict("There was nothing to send."))?;
        let after = self.see(p.luma, id, more, true).await.ok().map(|r| { let s = shape(p, &r, &v); changed.iter().filter(|k| **k != "currentTime").all(|k| at(&s, k) == at(&new, k)) });
        let says = match after { Some(true) => "It is set.", _ if changed.contains(&"frequency") => "It was sent. The camera restarts now: look again in a minute.", _ => "It was sent, and OvrC does not show all of it. Look at the page again in a minute." };
        Ok(told(&went, after, says, json!({ "device": id.as_str(), "page": p.key })))
    }

    // --------------------------------------------------------------- the rest of a camera

    async fn picture_reset(&self, t: &Todo, id: &Id, said: Option<String>) -> AreaResult {
        let (n, _, place, on) = self.camera_to_change(id, said.is_some()).await?;
        if on != On::Camera {
            return Err(bad("This is not a camera."));
        }
        let p = page_of("picture")?;
        let s = shape(p, &self.see(Luma::Image, id, &[], true).await?, &Value::Null);
        let mut old = json!({});
        fields(p, &s).iter().filter(|f| there(f, &s) && checked(f, at(&s, &f.key), &s).is_ok()).for_each(|f| old[&f.key] = at(&s, &f.key).clone());
        self.ask_camera(t, &said, &n, &format!("Set the picture of \"{n}\" at {place} back to how it came from the factory?"), vec!["Brightness, colours, day and night: everything on the page Picture is lost. The program keeps what it was, and Put back brings it again.".into()], None)?;
        let _busy = self.begin(id.as_str())?;
        let ready = self.ready_luma(Luma::ImageReset, id, json!({}))?;
        self.keep_record("camera picture", id, old)?;
        let went = self.send(ready).await?;
        self.stale(&[&format!("luma:{id}:{}", Luma::Image.path())]);
        Ok(told(&went, None, "It was sent. The camera shows it in a moment.", json!({ "device": id.as_str() })))
    }
    async fn siren(&self, t: &Todo, id: &Id, on: bool, said: Option<String>) -> AreaResult {
        let (n, _, place, is_) = self.camera_to_change(id, said.is_some()).await?;
        if is_ != On::Camera {
            return Err(bad("This is not a camera."));
        }
        let (what, body, says, after) = if on {
            let raw = self.see(Luma::Siren, id, &[], true).await?;
            let s = layer(&raw);
            if is(s, "hasAudioAlarmTest") == Some(false) {
                return Err(AreaError::unsupported("This camera cannot try its siren."));
            }
            let (voice, volume) = text(s, "voice").zip(number(s, "volume")).ok_or_else(|| AreaError::conflict("OvrC does not say what the siren of this camera is set to, so it is not tried."))?;
            (Luma::SirenTest, json!({ "voice": voice, "repeat": 1, "volume": volume }), format!("Let \"{n}\" at {place} call out \"{voice}\" once, as loud as it is set ({volume} of 100)?"), "It was sent. You should hear it at the camera now.")
        } else {
            (Luma::SirenStop, json!({}), format!("Stop the siren of \"{n}\" at {place}?"), "It was told to be still.")
        };
        self.ask_camera(t, &said, &n, &says, if on { vec!["It is loud, and people nearby hear it.".into()] } else { Vec::new() }, None)?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.ready_luma(what, id, body)?).await?;
        Ok(told(&went, None, after, json!({ "device": id.as_str() })))
    }
    async fn turn(&self, t: &Todo, id: &Id, to: &'static str, ms: u64, speed: i64, said: Option<String>) -> AreaResult {
        let (n, _, place, is_) = self.camera_to_change(id, said.is_some()).await?;
        if is_ != On::Camera {
            return Err(bad("This is not a camera."));
        }
        let word = MOVES.iter().find(|m| m.0 == to).map_or(to, |m| m.1);
        let focus = to == "OneKeyFocus";
        let says = if focus { format!("Let \"{n}\" at {place} make its picture sharp by itself?") } else { format!("Move \"{n}\" at {place} {word}, for {} seconds?", ms as f64 / 1000.0) };
        self.ask_camera(t, &said, &n, &says, vec!["It looks somewhere else then. If it has a place it goes back to, it does that by itself.".into()], None)?;
        // A camera that turns takes everything by the one call, another one only zoom and focus by the other.
        let raw = self.see(Luma::Image, id, &[], false).await?;
        let turns = is(layer(&raw), "panTiltSupported") == Some(true);
        let pan = matches!(to, "Up" | "Down" | "Left" | "Right");
        if pan && !turns {
            return Err(AreaError::unsupported("This camera does not turn."));
        }
        let what = if turns { Luma::Turn } else { Luma::Zoom };
        let one = |to: &str| if pan { json!({ "action": to, "speed": speed }) } else { json!({ "action": to }) };
        let _busy = self.begin(id.as_str())?;
        let (go, stop) = (self.ready_luma(what, id, one(to))?, if focus { None } else { Some(self.ready_luma(what, id, one("Stop"))?) });
        let went = self.send(go).await?;
        let Some(stop) = stop else { return Ok(told(&went, None, "It was sent. Take a new picture to see it.", json!({ "device": id.as_str() }))) };
        tokio::time::sleep(Duration::from_millis(ms)).await;
        // It must not go on turning because one answer was lost.
        let mut stopped = self.send(stop).await.is_ok_and(|w| w.clear());
        if !stopped {
            stopped = self.send(self.ready_luma(what, id, one("Stop"))?).await.is_ok_and(|w| w.clear());
        }
        Ok(told(&went, Some(stopped).filter(|s| !s), if stopped { "It moved and stopped. Take a new picture to see it." } else { "It moved, but OvrC did not say that it stopped. Press a direction once more, or let it go to a place." }, json!({ "device": id.as_str(), "stopped": stopped })))
    }
    async fn camera_act(&self, t: &Todo, id: &Id, act: &Act, said: Option<String>) -> AreaResult {
        let (n, _, place, is_) = self.camera_to_change(id, said.is_some()).await?;
        if is_ != On::Camera {
            return Err(bad("This is not a camera."));
        }
        // What is there now, with its name, before anything is asked.
        let one = |v: &Value, l: &str, idk: &str, nk: &str, no: i64| -> Option<String> { list(&layer(v)[l]).into_iter().find(|x| x.get(idk).and_then(plain) == Some(no.to_string())).map(|x| text(x, nk).unwrap_or_else(|| no.to_string())) };
        let gone = || AreaError::not_found("The camera has no such number any more. Press Refresh.");
        let spots = || self.see(Luma::Spots, id, &[], true);
        let spot = |v: &Value, no: i64| one(v, "presets", "id", "presetName", no);
        let paths = || self.see(Luma::Paths, id, &[], true);
        let path = |v: &Value, no: i64| one(v, "traces", "traceId", "traceName", no);
        let tours = || self.see(Luma::Tours, id, &[], true);
        let tour = |v: &Value, no: i64| one(v, "patrols", "patrolId", "patrolName", no);
        let h = format!("\"{n}\" at {place}");
        let mut keep: Option<Value> = None;
        let mut warn = String::new();
        let (what, body, says) = match act {
            Act::SpotGo(no) => (Luma::SpotRun, json!({ "presetId": no }), format!("Let {h} look at the place \"{}\"?", spot(&spots().await?, *no).ok_or_else(gone)?)),
            Act::SpotSave(no, name) => {
                if let Some(old) = spot(&spots().await?, *no) {
                    warn = format!("Number {no} is \"{old}\" now. That place is lost.");
                }
                (Luma::Spots, json!({ "presetId": no, "presetName": name }), format!("Keep where {h} looks now as place {no}, \"{name}\"?"))
            }
            Act::SpotName(no, name) => (Luma::SpotName, json!({ "presetId": no, "presetName": name }), format!("Rename the place \"{}\" of {h} to \"{name}\"?", spot(&spots().await?, *no).ok_or_else(gone)?)),
            Act::SpotHere(no) => {
                warn = "Where this place was before is lost.".into();
                (Luma::SpotHere, json!({ "presetId": no }), format!("Let the place \"{}\" of {h} be where it looks now?", spot(&spots().await?, *no).ok_or_else(gone)?))
            }
            Act::PathGo(no) => (Luma::PathRun, json!({ "traceId": no }), format!("Let {h} run the path \"{}\"?", path(&paths().await?, *no).ok_or_else(gone)?)),
            Act::PathStop(no) => (Luma::PathStop, json!({ "traceId": no }), format!("Stop the path \"{}\" of {h}?", path(&paths().await?, *no).ok_or_else(gone)?)),
            Act::PathSet(no, name, stops) => {
                let all = spots().await?;
                let names: Vec<String> = stops.iter().map(|(s, t)| spot(&all, *s).map(|n| format!("{n} ({t} s)")).ok_or_else(gone)).collect::<AreaResult<_>>()?;
                let old = path(&paths().await?, *no);
                if let Some(old) = &old {
                    warn = format!("The path \"{old}\" is written over.");
                }
                let body = json!({ "traceId": no, "traceName": name, "presets": stops.iter().map(|(s, t)| json!({ "presetId": s, "presetHoldTime": t, "presetSpeed": 1 })).collect::<Vec<_>>() });
                (if old.is_some() { Luma::PathChange } else { Luma::PathNew }, body, format!("Path {no} of {h}, \"{name}\": {}?", names.join(", ")))
            }
            Act::TourGo(no) => (Luma::TourRun, json!({ "patrolId": no }), format!("Let {h} run the tour \"{}\"?", tour(&tours().await?, *no).ok_or_else(gone)?)),
            Act::TourStop(no) => (Luma::TourStop, json!({ "patrolId": no }), format!("Stop the tour {no} of {h}?")),
            Act::TourStart(no) => {
                warn = "It remembers every movement from now on, until you press Keep it or Throw it away. What was under this number is lost then.".into();
                (Luma::TourStart, json!({ "patrolId": no }), format!("Let {h} learn the tour {no} from you?"))
            }
            Act::TourSave(no) => (Luma::TourSave, json!({ "patrolId": no }), format!("Keep what {h} just learned as tour {no}?")),
            Act::TourCancel(no) => (Luma::TourCancel, json!({ "patrolId": no }), format!("Throw away what {h} just learned for tour {no}?")),
            Act::RowGo => (Luma::RowRun, json!({}), format!("Let {h} run its paths one after the other?")),
            Act::RowStop => (Luma::RowStop, json!({}), format!("Stop the paths of {h}?")),
            Act::RowPut(at, no) => {
                let row = self.see(Luma::Row, id, &[], true).await?;
                if !list(&layer(&row)["groups"]).iter().any(|g| number(g, "index") == Some(*at)) {
                    return Err(gone());
                }
                let name = if *no == 0 { String::new() } else { path(&paths().await?, *no).ok_or_else(gone)? };
                (Luma::Row, json!({ "index": at, "traceName": name, "traceId": no }), if *no == 0 { format!("Take the path at place {at} out of the row of {h}?") } else { format!("Put the path \"{name}\" at place {at} in the row of {h}?") })
            }
            Act::TasksOn(on) => (Luma::TasksOn, json!({ "status": on }), format!("Switch what {h} does by the clock {}?", if *on { "on" } else { "off" })),
            Act::TasksSet(l) => {
                keep = Some(layer(&self.see(Luma::Tasks, id, &[], true).await?)["tasks"].clone());
                let say = list(l).iter().map(|t| format!("{} to {} {}{}", text(t, "startTime").unwrap_or_default(), text(t, "endTime").unwrap_or_default(), text(t, "ptzFunction").unwrap_or_default(), match number(t, "ptzFunctionId") { Some(n) if n > 0 => format!(" {n}"), _ => String::new() })).collect::<Vec<_>>().join(", ");
                warn = "This is the whole list. What was in it before and is not here is gone.".into();
                (Luma::Tasks, json!({ "tasks": l }), format!("Let {h} do this by the clock: {say}?"))
            }
            Act::FollowHome(on) => (Luma::FollowHome, json!({ "enabled": on }), if *on { format!("Let {h} go back to where it looks now, after it followed somebody?") } else { format!("Let {h} not go back by itself any more, after it followed somebody?") }),
            Act::SpotGone(no) => {
                let name = spot(&spots().await?, *no).ok_or_else(gone)?;
                warn = "A path that uses this place does not go there any more.".into();
                (Luma::SpotGone, json!({ "presetId": no, "id": no, "presetName": name }), format!("Delete the place \"{name}\" of {h}?"))
            }
            Act::PathGone(no) => {
                let all = paths().await?;
                keep = list(&layer(&all)["traces"]).into_iter().find(|x| x.get("traceId").and_then(plain) == Some(no.to_string())).cloned();
                let old = keep.clone().ok_or_else(gone)?;
                (Luma::PathGone, json!({ "traceId": no, "traceName": old["traceName"], "presets": old["presets"] }), format!("Delete the path \"{}\" of {h}?", text(&old, "traceName").unwrap_or_default()))
            }
            Act::TourGone(no) => {
                let name = tour(&tours().await?, *no).ok_or_else(gone)?;
                (Luma::TourGone, json!({ "patrolId": no, "patrolName": name }), format!("Delete the tour \"{name}\" of {h}?"))
            }
            Act::RowGone => {
                keep = Some(layer(&self.see(Luma::Row, id, &[], true).await?)["groups"].clone());
                (Luma::RowGone, json!({}), format!("Empty the row of paths of {h}?"))
            }
            Act::TasksGone => {
                keep = Some(layer(&self.see(Luma::Tasks, id, &[], true).await?)["tasks"].clone());
                (Luma::TasksGone, json!({}), format!("Delete everything that {h} does by the clock?"))
            }
        };
        let deletes = act.deletes();
        let warnings = vec![warn, if deletes { "It does not come back by itself.".into() } else { String::new() }];
        self.ask_camera(t, &said, &n, &says, warnings, deletes.then(|| n.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let ready = self.ready_luma(what, id, body)?;
        if let Some(k) = keep {
            self.keep_record("camera turning", id, k)?;
        }
        let mut went = self.send(ready).await?;
        // Three calls, in the order of OvrC's page. The last one keeps where it looks now as the place it goes back to.
        if let Act::FollowHome(on) = act {
            let mut rest = vec![(Luma::Lock, json!({ "ptzLock": on }))];
            if *on {
                rest.push((Luma::Spots, json!({ "presetId": 89, "presetName": "SmartTrack" })));
            }
            for (w, b) in rest {
                if !went.clear() {
                    break;
                }
                went = match self.send(self.ready_luma(w, id, b)?).await {
                    Ok(x) => x,
                    Err(e) => return Ok(json!({ "sent": true, "clear": true, "done": false, "says": format!("Only a part of it was taken. Press it once more. {}", e.message), "device": id.as_str() })),
                };
            }
        }
        for w in [Luma::Spots, Luma::Paths, Luma::Row, Luma::Tours, Luma::Tasks, Luma::TasksOn, Luma::Lock] {
            self.stale(&[&format!("luma:{id}:{}", w.path())]);
        }
        Ok(told(&went, None, if deletes { "It was sent. Press Refresh to see that it is gone." } else { "It was sent. Take a new picture, or press Refresh, to see it." }, json!({ "device": id.as_str() })))
    }

    // --------------------------------------------------------------- recorders

    async fn recorder_to_change(&self, id: &Id, said: bool) -> AreaResult<(String, Place)> {
        let (n, _, place, on) = self.camera_to_change(id, said).await?;
        if on == On::Recorder { Ok((n, place)) } else { Err(bad("This is not a recorder.")) }
    }
    async fn channel_name(&self, t: &Todo, id: &Id, channel: i64, new: &str, said: Option<String>) -> AreaResult {
        let (n, place) = self.recorder_to_change(id, said.is_some()).await?;
        let (way, all) = self.channels(id, true).await?.ok_or_else(|| AreaError::unsupported("OvrC shows no cameras of this recorder."))?;
        let key = if way == Luma::Channels { "cameraName" } else { "name" };
        let c = all.iter().find(|c| number(c, "number") == Some(channel)).ok_or_else(|| AreaError::not_found("This recorder has no such camera. Press Refresh."))?;
        let live = |c: &Value| text(c, "status").is_none_or(|s| s.eq_ignore_ascii_case("online"));
        if !live(c) {
            return Err(AreaError::conflict("This camera does not answer the recorder, so its name cannot be changed now."));
        }
        let old = text(c, key).unwrap_or_default();
        if old == new {
            return Ok(json!({ "sent": false, "done": true, "says": "It has this name already." }));
        }
        let says = format!("Rename camera {channel} of \"{n}\" at {place} from \"{old}\" to \"{new}\"?");
        self.ask_camera(t, &said, &n, &says, vec!["The owner sees the new name in his app too.".into()], None)?;
        let _busy = self.begin(id.as_str())?;
        // Of all that answer, as the page sends it: a name is required for each.
        let rows: Vec<Value> = all.iter().filter(|c| live(c)).map(|c| {
            let mut r = json!({ "number": c["number"], key: if number(c, "number") == Some(channel) { json!(new) } else { c[key].clone() } });
            if way == Luma::OtherChannels {
                r["desc"] = c["desc"].clone();
            }
            r
        }).collect();
        let ready = self.ready_luma(way, id, json!({ "channels": rows }))?;
        self.keep_record("camera names", id, json!(all))?;
        let went = self.send(ready).await?;
        let after = self.channels(id, true).await.ok().flatten().map(|(_, l)| l.iter().any(|c| number(c, "number") == Some(channel) && text(c, key).as_deref() == Some(new)));
        Ok(told(&went, after, if after == Some(true) { "It has its new name." } else { "It was sent, and OvrC does not show it yet. Press Refresh in a minute." }, json!({ "device": id.as_str(), "channel": channel })))
    }
    async fn erase(&self, t: &Todo, id: &Id, disk: Option<&str>, said: Option<String>) -> AreaResult {
        let (n, _, place, on) = self.camera_to_change(id, said.is_some()).await?;
        let raw = self.see(Luma::Disks, id, &[], true).await?;
        let all = list(&layer(&raw)["disks"]).into_iter().cloned().collect::<Vec<_>>();
        let (what, body, d, thing) = match (on, disk) {
            (On::Recorder, Some(k)) => {
                let d = all.iter().find(|d| d.get("id").and_then(plain).as_deref() == Some(k)).ok_or_else(|| AreaError::not_found("The recorder has no such disk any more. Press Refresh."))?;
                (Luma::FormatDisk, json!({ "diskId": d["id"] }), d.clone(), format!("the disk \"{}\"", text(d, "name").unwrap_or_else(|| k.into())))
            }
            (On::Recorder, None) => return Err(bad("Say which disk.")),
            (On::Camera, _) => (Luma::FormatCard, json!({}), all.first().cloned().unwrap_or_default(), "the card".into()),
            _ => return Err(bad("This one records nothing.")),
        };
        let from_to = match (day(&d, "recordPeriodStart"), day(&d, "recordPeriodEnd")) {
            (Some(a), Some(b)) => format!("On it are recordings from {a} to {b}. They are all gone then."),
            (None, Some(b)) => format!("On it are recordings up to {b}. They are all gone then."),
            _ => "OvrC does not say what is recorded on it. Whatever it is, it is gone then.".into(),
        };
        let says = format!("Erase {thing} in \"{n}\" at {place} and make it ready for recording? {from_to}");
        self.ask_camera(t, &said, &n, &says, vec!["Nobody can bring the recordings back.".into(), "If something happened in this house, save those recordings first.".into()], Some(n.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.ready_luma(what, id, body)?).await?;
        self.stale(&[&format!("luma:{id}:{}", Luma::Disks.path())]);
        Ok(told(&went, None, "It is erased now. That takes some minutes: press Refresh until it says it is ready.", json!({ "device": id.as_str() })))
    }
    async fn raid(&self, t: &Todo, id: &Id, on: bool, said: Option<String>) -> AreaResult {
        let (n, place) = self.recorder_to_change(id, said.is_some()).await?;
        let now_ = is(layer(&self.see(Luma::Raid, id, &[], true).await?), "raidEnabled").ok_or_else(|| AreaError::unsupported("This recorder has no RAID."))?;
        if now_ == on {
            return Ok(json!({ "sent": false, "done": true, "says": "It is like this already." }));
        }
        let says = format!("Switch RAID {} on \"{n}\" at {place}? The recorder restarts.", if on { "on" } else { "off" });
        self.ask_camera(t, &said, &n, &says, vec!["While it restarts, nothing is recorded.".into(), "Expect that every recording on its disks is lost.".into()], Some(n.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.ready_luma(Luma::Raid, id, json!({ "raidEnabled": on }))?).await?;
        self.stale(&[&format!("luma:{id}:")]);
        Ok(told(&went, None, "It was sent. The recorder restarts now: look again in some minutes.", json!({ "device": id.as_str() })))
    }
    async fn raid_new(&self, t: &Todo, id: &Id, name: &str, kind: &str, disks: &[i64], said: Option<String>) -> AreaResult {
        let (n, place) = self.recorder_to_change(id, said.is_some()).await?;
        let raw = self.see(Luma::RaidDisks, id, &[], true).await?;
        let there: Vec<i64> = list(&layer(&raw)["diskInfo"]).iter().filter_map(|d| number(d, "slotIndex")).collect();
        if let Some(no) = disks.iter().find(|d| !there.contains(d)) {
            return Err(AreaError::not_found(format!("There is no disk at place {no}. Press Refresh.")));
        }
        let k = RAIDS.iter().find(|r| r.1 == kind).map_or(kind, |r| r.0);
        let says = format!("Make the disks {} of \"{n}\" at {place} into one RAID {k}, \"{name}\"?", disks.iter().map(i64::to_string).collect::<Vec<_>>().join(", "));
        self.ask_camera(t, &said, &n, &says, vec!["Everything on these disks is lost.".into(), if k == "0" { "With RAID 0, one broken disk loses everything on all of them.".into() } else { String::new() }], Some(n.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.ready_luma(Luma::RaidSets, id, json!({ "name": name, "raidType": kind, "diskList": disks.iter().map(|d| json!({ "slotIndex": d, "raidDiskType": "normal" })).collect::<Vec<_>>() }))?).await?;
        self.stale(&[&format!("luma:{id}:")]);
        Ok(told(&went, None, "The recorder makes it now. That can take hours: press Refresh to see how far it is.", json!({ "device": id.as_str() })))
    }
    async fn raid_gone(&self, t: &Todo, id: &Id, raid: &str, said: Option<String>) -> AreaResult {
        let (n, place) = self.recorder_to_change(id, said.is_some()).await?;
        let raw = self.see(Luma::RaidSets, id, &[], true).await?;
        let r = list(&layer(&raw)["raidArrays"]).into_iter().find(|r| r.get("raidId").and_then(plain).as_deref() == Some(raid)).cloned().ok_or_else(|| AreaError::not_found("The recorder has no such RAID any more. Press Refresh."))?;
        let says = format!("Delete the RAID \"{}\" of \"{n}\" at {place}? Every recording on it is gone then.", text(&r, "name").unwrap_or_else(|| raid.into()));
        self.ask_camera(t, &said, &n, &says, vec!["Nobody can bring the recordings back.".into()], Some(n.clone()))?;
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.ready_luma(Luma::RaidSetGone, id, json!({ "raidId": r["raidId"] }))?).await?;
        self.stale(&[&format!("luma:{id}:")]);
        Ok(told(&went, None, "It was sent. Press Refresh in a minute.", json!({ "device": id.as_str() })))
    }
    async fn bridge_area(&self, t: &Todo, id: &Id, stream: i64, area: i64, set: &Value, said: Option<String>) -> AreaResult {
        let (n, _, place, on) = self.camera_to_change(id, said.is_some()).await?;
        if on != On::Bridge {
            return Err(bad("This is not a bridge."));
        }
        // The list has the corners. What it looks for stands only in the answer about the one area.
        let raw = self.see(Luma::BridgeAreas, id, &[("streamIndex", stream)], true).await?;
        let corners = regions(&raw).into_iter().find(|r| r["area"] == area).map_or(json!([]), |r| r["points"].clone());
        let more: &[_] = &[("streamIndex", stream), ("regionId", area)];
        let old = region(layer(&self.see(Luma::BridgeArea, id, more, true).await?), area, corners);
        let mut new = old.clone();
        for (k, v) in set.as_object().into_iter().flatten() {
            new[k] = match k.as_str() {
                "name" => json!(label(v.as_str().unwrap_or_default(), 32)?),
                "points" => {
                    let share = |p: &Value, k: &str| p.get(k).and_then(Value::as_f64).filter(|n| (0.0..=1.0).contains(n));
                    let l: Option<Vec<Value>> = v.as_array().and_then(|l| l.iter().map(|p| Some(json!({ "x": share(p, "x")?, "y": share(p, "y")? }))).collect());
                    json!(l.filter(|l| l.is_empty() || l.len() >= 3).ok_or_else(|| bad("An area has at least 3 corners, x and y each from 0 to 1. None empties it."))?)
                }
                "animals" if old["animals"].is_null() => return Err(AreaError::unsupported("This bridge does not know animals.")),
                "people" | "cars" | "animals" | "package_came" | "package_went" => json!(v.as_bool().ok_or_else(|| bad(format!("{k} is true or false.")))?),
                _ => return Err(bad("Into an area go: name, points, people, cars, animals, package_came, package_went.")),
            };
        }
        if new == old {
            return Ok(json!({ "sent": false, "done": true, "says": "It is like this already." }));
        }
        let empties = list(&new["points"]).is_empty();
        let looks: Vec<&str> = [("people", "people"), ("cars", "cars"), ("animals", "animals"), ("package_came", "packages that come"), ("package_went", "packages that go")].iter().filter(|x| new[x.0] == true).map(|x| x.1).collect();
        let says = if empties { format!("Empty the area {} of \"{n}\" at {place}? The bridge does not look there any more.", area + 1) } else { format!("Let \"{n}\" at {place} watch the area {}, \"{}\", with {} corners, for {}?", area + 1, text(&new, "name").unwrap_or_default(), list(&new["points"]).len(), if looks.is_empty() { "nothing".into() } else { looks.join(", ") }) };
        self.ask_camera(t, &said, &n, &says, vec![first_time("change it on OvrC's own page of the bridge.")], None)?;
        let _busy = self.begin(id.as_str())?;
        let body = if empties {
            json!({ "streamIndex": stream, "regionId": area, "points": [] })
        } else {
            let mut b = json!({ "streamIndex": stream, "regionId": area, "regionName": new["name"], "points": new["points"], "personDetection": new["people"], "vehicleDetection": new["cars"], "animalDetection": new["animals"] == true, "identifyPackageDetected": new["package_came"], "identifyPackageRemoved": new["package_went"] });
            b["packageDetection"] = json!(new["package_came"] == true || new["package_went"] == true);
            b
        };
        let ready = self.ready_luma(Luma::BridgeArea, id, body)?;
        self.keep_record("bridge area", id, json!({ "stream": stream, "area": old }))?;
        let went = self.send(ready).await?;
        let after = self.see(Luma::BridgeAreas, id, &[("streamIndex", stream)], true).await.ok().map(|r| regions(&r).into_iter().find(|r| r["area"] == area).map_or(empties, |r| r["points"] == new["points"]));
        Ok(told(&went, after, if after == Some(true) { "It is set." } else { "It was sent, and OvrC does not show it yet. Look again in a minute." }, json!({ "device": id.as_str(), "stream": stream, "area": area })))
    }

    // --------------------------------------------------------------- who may see the cameras

    async fn recorder_users(&self, t: &Todo, id: &Id, again: Option<&'static str>, said: Option<String>) -> AreaResult {
        let (n, _, place, _) = self.camera_to_change(id, said.is_some()).await?;
        let (what, mut body, says, warn) = match again {
            None => (Luma::Users, json!({}), format!("Make the first users on \"{n}\" at {place}? OvrC and Control4 then get their own sign-in on it."), "OvrC's own page does this once, right after a new recorder or camera is there."),
            Some(w) => {
                let s = SIGN_INS.iter().find(|x| x.0 == w).ok_or_else(|| bad("again is admin, control4 or onvif."))?;
                let user = text(&self.sign_ins(id, &place).await?, s.1).ok_or_else(|| AreaError::conflict("OvrC has no such sign-in for it."))?;
                (Luma::UsersAgain, json!({ "username": user }), format!("Set the sign-in \"{}\" on \"{n}\" at {place} again?", s.3), "Whatever signs in with it by hand, for example a driver with a password of its own, may have to be set again.")
            }
        };
        self.ask_camera(t, &said, &n, &says, vec![warn.into()], Some(n.clone()))?;
        body["locationId"] = json!(place.id);
        let _busy = self.begin(id.as_str())?;
        let went = self.send(self.ready_luma(what, id, body)?).await?;
        Ok(told(&went, None, "It was sent. Look now whether Control4 still gets a picture.", json!({ "device": id.as_str() })))
    }
    async fn hand_over(&self, t: &Todo, l: &Id, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        let (given, _) = self.cameras_given(l, true).await?.ok_or_else(|| AreaError::conflict("OvrC does not say right now whose the cameras of this house are. Nothing was sent."))?;
        if given {
            return Ok(json!({ "sent": false, "done": true, "says": "The cameras belong to the owner alone already." }));
        }
        let says = format!("Hand the cameras of {place} over to the owner? From then on you do not see them any more: no picture, no settings, no recordings.");
        self.ask_camera(t, &said, &place.name, &says, vec!["You cannot take them back yourself. You can only ask the owner for access, and he has to say yes to a mail.".into(), "Finish everything on the cameras first.".into()], Some(place.name.clone()))?;
        let _busy = self.begin(l.as_str())?;
        let at = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
        let went = self.send(self.prepared(What::CamerasGiven { location: l.clone(), at })?).await?;
        self.stale(&[&format!("header:{l}")]);
        let after = self.cameras_given(l, true).await.ok().flatten().map(|g| g.0);
        Ok(told(&went, after, if after == Some(true) { "The cameras belong to the owner now." } else { "It was sent, and OvrC does not show it yet. Press Refresh in a minute." }, json!({ "location": l.as_str() })))
    }
    async fn ask_access(&self, t: &Todo, l: &Id, how_long: &str, said: Option<String>) -> AreaResult {
        let place = self.place(l).await?;
        let (given, _) = self.cameras_given(l, true).await?.ok_or_else(|| AreaError::conflict("OvrC does not say right now whose the cameras of this house are. Nothing was sent."))?;
        if !given {
            return Ok(json!({ "sent": false, "done": true, "says": "You can work on the cameras of this house already." }));
        }
        let word = HOW_LONG.iter().find(|h| h.0 == how_long).map_or(how_long, |h| h.1);
        self.ask_camera(t, &said, &place.name, &format!("Ask the owner of {place} for access to his cameras, {word}? OvrC mails him, and he decides."), vec!["Tell him before, so that he knows the mail is from you.".into()], Some(place.name.clone()))?;
        let _busy = self.begin(l.as_str())?;
        let went = self.send(self.prepared(What::CamerasAsk { location: l.clone(), how_long: how_long.into() })?).await?;
        self.stale(&[&format!("header:{l}")]);
        Ok(told(&went, None, "The owner got a mail. When he says yes, Refresh shows the cameras again.", json!({ "location": l.as_str() })))
    }
}

/// The areas of a bridge: number, name and corners.
fn regions(raw: &Value) -> Vec<Value> {
    list(&layer(raw)["regionsOfInterest"]).into_iter().filter_map(|r| Some(json!({ "area": number(r, "id")?, "name": text(r, "regionName").or_else(|| text(r, "name")), "points": list(&r["points"]) }))).collect()
}
/// One area with what the bridge looks for in it.
fn region(r: &Value, area: i64, points: Value) -> Value {
    let yes = |k: &str| is(r, k) == Some(true);
    json!({ "area": area, "name": text(r, "regionName").unwrap_or_default(), "points": points, "people": yes("personDetection"), "cars": yes("vehicleDetection"), "animals": yes("animalDetectionEnabled").then(|| yes("animalDetection")), "package_came": yes("identifyPackageDetected"), "package_went": yes("identifyPackageRemoved") })
}
/// `httpPort` is the web page.
fn port_word(k: &str) -> String {
    match k.trim_end_matches("Port") { "http" => "Web page".into(), "https" => "Web page, locked (HTTPS)".into(), "rtsp" => "Video (RTSP)".into(), "ws" => "Live video in a browser".into(), k => k.to_string() }
}
