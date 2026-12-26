//! The words of the Agents page: Composer's own name of a field, the plain words that lead to it, and one sentence for
//! a name that does not explain itself. The page shows the sentence under the field, and both searches ("Find an
//! agent" and Ctrl+K) find the agent by any of the words. One table, so they cannot drift apart.

/// `agent` is a part of the driver file. `says` is empty for a name that needs no sentence.
pub struct Word { pub agent: &'static str, pub word: &'static str, pub also: &'static str, pub says: &'static str }
const fn w(agent: &'static str, word: &'static str, also: &'static str, says: &'static str) -> Word { Word { agent, word, also, says } }
const LIGHTS: &str = "adv_lighting";
pub const WORDS: &[Word] = &[
    w(LIGHTS, "Brightness Preset", "level of the light, on preset", "Follows a level set at the light. None uses the level above"),
    w(LIGHTS, "Brightness Rate", "fade time, ramp time, dim slowly", "How long the light takes to reach its level"),
    w(LIGHTS, "Brightness Tracking", "counts as active", "When this light counts as part of the active scene"),
    w(LIGHTS, "Hold Ramp/Fade", "hold a button, brighten, dim", ""),
    w(LIGHTS, "Leave out of Hold Ramp/Fade", "while a button is held", "This light does not follow a held button"),
    w(LIGHTS, "Hold Rates", "ramp up, ramp down, brighten, dim", ""),
    w(LIGHTS, "Toggle Scene", "second press, default off toggle, deactivate", "What a second press and Deactivate do"),
    w(LIGHTS, "Create Custom", "make a toggle scene", "Makes a second scene with the same lights, all off"),
    w(LIGHTS, "Lock Loads", "lock lights, homeowners", "On: homeowners cannot add or remove lights"),
    w(LIGHTS, "Tracking", "scene is active, all loads, any load", ""),
    w(LIGHTS, "Color Preset", "", "Follows a color set at the light. None uses the color below"),
    w(LIGHTS, "Color Tracking", "", "When its color counts as part of the active scene"),
    w(LIGHTS, "Keypad Button Colors", "led, keypad lights, button lights", ""),
    w(LIGHTS, "Get Light Brightness", "capture, take what the lights do now", ""),
    w(LIGHTS, "Get Light Color", "capture, take what the lights do now", ""),
    w(LIGHTS, "Sync This Scene", "send again, sync all scenes", ""),
    w(LIGHTS, "Add Loads", "add lights, remove loads", ""),
    w("agent_scheduler", "Randomize time by +/-", "vary, random, lived in", ""),
    w("agent_scheduler", "Next Occurrence", "next time, when", ""),
    w("agent_timer", "Interval", "how long, runs for, countdown", ""),
    w("agent_timer", "Repeating", "repeats, again", ""),
    w("agent_notification", "Severity", "importance, priority", ""),
    w("agent_notification", "Category", "", ""),
    w("agent_notification", "Attachments", "picture, camera, snapshot", ""),
    w("agent_announcements", "Announcement Audio", "sound, chime, start delay, stop delay", ""),
    w("agent_announcements", "Announcement Popup", "words on screens, close after, ok button, navigators", ""),
    w("agent_announcements", "Force Play After", "target time, do not play after", ""),
    w("agent_custombuttons", "Menu Name", "screen, six buttons", ""),
    w("agent_uiconfiguration", "Clear All User Favorites", "add experience favorites", ""),
    w("agent_access", "Access Code", "pin, passcode, four digits, lock screen", ""),
];
/// Single words that lead to an agent.
pub const ALSO: &[(&str, &str)] = &[
    (LIGHTS, "lighting scenes lights brightness rate ramp fade dim preset toggle tracking load keypad led"),
    ("agent_scheduler", "schedule sunset sunrise clock daily weekly monthly yearly randomize events time"),
    ("agent_timer", "timers countdown delay interval expire"),
    ("agent_macros", "macros script"),
    ("variable", "boolean number string float flag value"),
    ("agent_custombuttons", "buttons favorites tiles menu screens"),
    ("agent_announcements", "sounds chime message doorbell popup"),
    ("agent_emailnotification", "mail message alert notify"),
    ("agent_notification", "push message alert phone severity category attachment notify"),
    ("agent_wakeup", "alarm clock morning night"),
    ("agent_backup", "save restore project"),
    ("agent_history", "log events record"),
    ("agent_identity", "users password account administrator"),
    ("agent_videointercom", "intercom door station call sip"),
    ("agent_screensaver", "photos pictures idle"),
    ("agent_media", "sessions rooms audio volume limit"),
    ("agent_audioscenes", "zones party group rooms music"),
    ("agent_uiconfiguration", "logo favorites touch screen"),
    ("agent_access", "pin code lock passcode"),
    ("agent_services", "guests hotel towels"),
    ("agent_color", "presets white kelvin"),
];

/// The sentence under a field of an agent, empty when its name says enough.
pub fn says(agent: &str, word: &str) -> &'static str { WORDS.iter().find(|x| x.agent == agent && x.word == word).map_or("", |x| x.says) }
/// The word by which a search finds an agent, for "Scheduler - sunset". `driver` is its driver file, or its name when it
/// has none. Nothing when no word fits; its own name is not looked at here.
pub fn reason(driver: &str, search: &str) -> Option<String> {
    let (driver, search) = (driver.to_lowercase(), search.trim().to_lowercase());
    let asked: Vec<&str> = search.split_whitespace().collect();
    if asked.is_empty() { return None }
    let starts = |text: &str, a: &str| text.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '+').any(|t| t.starts_with(a));
    let field = |x: &&Word| driver.contains(x.agent) && asked.iter().all(|a| starts(x.word, a));
    let plain = |x: &&Word| driver.contains(x.agent) && asked.iter().all(|a| starts(x.word, a) || starts(x.also, a));
    // One plain word is told as it is ("sunset"); a name of a field, or several words, as the name of the field.
    if let Some(x) = WORDS.iter().find(field) { return Some(x.word.into()) }
    let of = ALSO.iter().filter(|x| driver.contains(x.0)).flat_map(|x| x.1.split_whitespace());
    let hits: Vec<&str> = asked.iter().filter_map(|a| of.clone().find(|t| t.starts_with(a))).collect();
    if hits.len() == asked.len() { return Some(hits.join(" ")) }
    WORDS.iter().find(plain).map(|x| x.word.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_agent_is_found_by_the_words_a_dealer_knows() {
        let l = "control4_agent_adv_lighting.c4i";
        assert_eq!(reason(l, "brightness rate").as_deref(), Some("Brightness Rate"));
        assert_eq!(reason(l, "fade time").as_deref(), Some("Brightness Rate"));
        assert_eq!(reason(l, "led").as_deref(), Some("led"));
        assert_eq!(reason("control4_agent_scheduler.c4i", "sunset").as_deref(), Some("sunset"));
        assert_eq!(reason("control4_agent_scheduler.c4i", "suns").as_deref(), Some("sunset"));
        assert_eq!((reason("control4_agent_timer.c4i", "sunset"), reason(l, "  ")), (None, None));
        assert_eq!(reason("Variables", "boolean").as_deref(), Some("boolean"));
    }
    #[test]
    fn every_word_belongs_to_an_agent_that_exists() {
        for a in WORDS.iter().map(|x| x.agent).chain(ALSO.iter().map(|x| x.0)) {
            assert!(["variable", "agent_color"].contains(&a) || crate::extra::KNOWN.iter().any(|k| k.0.contains(a)), "{a}")
        }
        assert!(WORDS.iter().all(|x| !x.says.ends_with('.')));
    }
}
