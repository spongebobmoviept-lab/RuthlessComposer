//! The type of a driver in words, the same on every page.

/// Types that makers put in front of the name of their own driver.
const OWN: &[(&str, &str)] = &[("avswitch", "A/V switch"), ("aswitch", "Audio switch"), ("agent", "Agent"), ("tv", "TV"), ("dvd", "DVD player"), ("doorstation", "Door station"), ("tunerxm", "Satellite radio"), ("uidevice", "Touch screen")];
/// `light_v2` as people say it.
pub fn kind_name(p: &str) -> String {
    let low = p.trim().to_ascii_lowercase();
    // What Control4 puts around the word: whose it is, what it hangs on, which generation it is.
    let mut s = low.as_str();
    for front in ["control4_", "contactsingle_", "relaysingle_", "relaycontact_", "contact_", "generic"] { s = s.strip_prefix(front).filter(|r| !r.is_empty()).unwrap_or(s) }
    for back in ["_c4", "_driverworks", "_proxy", "proxy", "_v2", "v2"] { s = s.strip_suffix(back).filter(|r| !r.is_empty()).unwrap_or(s) }
    let known = match s {
        "relaysingle" => "Relay", "contactsingle" | "contact" => "Contact sensor", "tv" | "plasma" => "TV", "dvd" => "DVD player", "vcr" => "Video recorder", "ipod" => "iPod", "hvac" => "HVAC", "lua_gen" => "Driver without a proxy",
        "uidevice" => "Touch screen", "uibutton" => "Button on the screen", "uimediainfo" => "What is playing", "voiceinput" => "Voice input", "digitalaudio" => "Digital audio",
        "doorcontactsensor" => "Door contact", "windowcontactsensor" => "Window contact", "contactswitch" => "Contact switch", "glassbreakdetector" => "Glass break detector", "garagedoorsensor" => "Garage door sensor",
        "motionsensor" => "Motion sensor", "watersensor" => "Water sensor", "smokedetector" => "Smoke detector", "heatdetector" => "Heat detector", "humiditysensor" => "Humidity sensor", "pressuresensor" => "Pressure sensor", "drivewaysensor" => "Driveway sensor", "carbonmonoxidedetector" => "Carbon monoxide detector",
        "irbeam" => "Infrared beam", "doorbell" => "Doorbell", "garagedoor" => "Garage door", "electronicgate" => "Gate", "gasfireplace" => "Gas fireplace", "gasfireplaceswitch" => "Gas fireplace switch", "motorizedscreen" => "Motorized screen", "motorizedlift" => "Motorized lift", "radiantfloor" => "Radiant floor", "drivewayheater" => "Driveway heater", "doorlock" => "Door lock",
        "wirelessrelay" => "Wireless relay", "wirelesscontact" => "Wireless contact", "contactrelayextender" => "Contact and relay extender", "mechanical_switch" => "Mechanical switch", "network_mediastorage" => "Network file storage",
        "avswitch" => "A/V switch", "media_player" => "Media player", "media_service" => "Music or video service", "securitypanel" => "Security panel", "security" => "Security system", "cd" => "CD player", "agent" => "Agent",  "aswitch" => "Audio switch", "discchanger" => "Disc changer", "doorstation" => "Door station", "standalonesecurity" => "Security", "standalonethermostat" => "Thermostat",
        "cable" | "rf_cable" => "Cable box", "satellite" | "rf_satellite" => "Satellite box", "rf_am" => "AM radio", "rf_fm" => "FM radio", "rf_am_fm" => "AM/FM radio", "rf_uhf_vhf" => "UHF/VHF", "tunerxm" => "Satellite radio", "rf_xm" => "XM radio", "rf_sirius" => "Sirius radio", "rf_internet" => "Internet radio", "rf_directv" => "DIRECTV", "rf_dish" => "DISH",
        _ => "",
    };
    if !known.is_empty() { return known.into() }
    // A driver may name its type after itself ("avswitch_232_altinex"): the word in front says what it is.
    if let Some(k) = s.split_once(['_', '-']).and_then(|(head, _)| OWN.iter().find(|k| k.0 == head)) { return k.1.into() }
    if s.starts_with("camera_ip") { return "Camera".into() }
    if let Some(rest) = s.strip_prefix("din_rail_") { return format!("DIN rail {}", rest.replace('_', " ").replace("0-10v", "0-10V").replace("fpd", "FPD")) }
    // Nothing was taken off: it is written as its maker has it ("Audio/Video", "Load Controllers").
    let s = if s.len() == low.len() { p.trim() } else { s }.replace('_', " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
