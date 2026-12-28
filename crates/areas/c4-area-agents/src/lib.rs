//! Area `agents`: the agents of the project and an editor for each.
//!
//! * Advanced Lighting scenes ([`scenes`]): list, loads, levels, rates, add, rename, delete.
//! * Scheduler ([`scheduler`]): entries, add, change, delete, sunrise and sunset, occurrences.
//! * Timer ([`timers`]): timers, add, change, delete, start and stop.
//! * Variables ([`variables`]): custom variables, add, set, rename, remove.
//! * Announcements with their sounds and pictures ([`announcements`]), Wake/Sleep ([`wake`]), push
//!   and email messages ([`messages`]), Media Scenes ([`media_scenes`]), Guest Services ([`services`]).
//! * Adding and removing agents, Macros, Custom Buttons, Backup, History, Identity, Media
//!   Sessions and the small ones ([`extra`]), the intercom of OS 3 ([`intercom`]).
//! * Every other agent ([`generic`]): a readable view of what it has stored, including the
//!   OS 4 agents decoded in `engine/agents_os4.py`. Stored secrets are never returned.
//!
//! Every write reads back what it changed and answers `not_confirmed` when the proof is
//! missing. Scene activation is built but must never be run on the lab controller.

pub mod announcements;
pub(crate) mod back;
pub mod daylight;
pub mod doorbells;
pub mod extra;
pub mod generic;
pub mod intercom;
pub mod media_scenes;
pub mod messages;
pub mod photos;
pub mod scene_file;
pub mod scene_rooms;
pub mod scene_toggle;
pub mod scenes;
pub mod scheduler;
pub mod services;
pub mod sessions;
pub mod state;
pub mod timers;
pub mod touch;
pub mod uses;
pub mod variables;
pub mod wake;
pub mod words;

use c4_ctx::c4_core::item_type;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};
use state::{agent_failure, agent_item, driver_base, is_secret_name, is_system_agent, kind_of, Names};

/// The area key: `POST /api/agents/<op>`.
pub const KEY: &str = "agents";

/// Every op of this area.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("ping", "Answers without touching the Director"),
    OpInfo::read("list", "The agents in the project: id, name, kind (lighting, scheduler, timer, variables, generic) and driver file"),
    OpInfo::read("agent", "A readable view of one agent: decoded sections, properties, actions and its stored data with secrets hidden. lua_allowed: whether system/run_lua can run code in it (a downloaded agent; its maker decides)")
        .args("{ id: number }"),
    OpInfo::read("uses", "What goes along when something of an agent is deleted: the script lines about it (the controller takes them out), its own scripts, and the buttons wired to a scene. id: the number of the scene, timer, announcement, message and so on; for a screen of buttons room_id * 10 + its id. An event of the communication server by its name, without id; for a Daylight program or an intercom group also its name. scenes: lighting scenes with this Color preset. lines_unsure: nobody has seen yet whether the controller takes those lines out or leaves them")
        .args("{ agent: number, id?: number, name?: string }"),
    // Advanced Lighting
    OpInfo::read("scene_buttons", "The keypad buttons connected to a lighting scene, and whether each presses its Top, Bottom or Toggle")
        .args("{ scene_id: number }"),
    OpInfo::read("scenes", "Every Advanced Lighting scene with its state and the lights in it"),
    OpInfo::read("scene", "One lighting scene in full: settings, lights, and the timed actions of each light")
        .args("{ scene_id: number }"),
    OpInfo::read("scene_lights", "Every light and fan in the project that can be put in a scene, with its room. With types: load says dimmer, switch or fan (each one is asked, so it takes longer)")
        .args("{ types?: true }"),
    OpInfo::write("scene_add", "Create an empty lighting scene").args("{ name: string }"),
    OpInfo::write("scene_duplicate", "Copy a lighting scene under a new name")
        .args("{ scene_id: number, name: string }"),
    OpInfo::write("scene_rename", "Rename a lighting scene").args("{ scene_id: number, name: string }"),
    OpInfo::write("scene_delete", "Delete a lighting scene. The controller also takes every script line about it out of all scripts, and buttons wired to it do nothing any more: ask uses first. Undo makes it again and gives all of that back")
        .args("{ scene_id: number }"),
    OpInfo::write("entry_back", "Make a deleted scene, timer, macro, announcement, message, media scene or button screen again, as it was. Used by Undo").args("{ what: number }"),
    OpInfo::write("scene_set", "Change one setting of a scene: hold_rate_up, hold_rate_down (ms), track_mode (0 all loads, 1 any load), or color with button (top, bottom, toggle) and state (active, inactive)")
        .args("{ scene_id: number, field: string, value: any, button?: string, state?: string }"),
    OpInfo::write("scene_colors_put", "The same keypad button colors in several scenes. colors: like scene gives them").args("{ scene_ids: number[], colors: { top?: { active?: string, inactive?: string }, bottom?: {}, toggle?: {} } }"),
    OpInfo::write("scene_toggle_set", "What a second press and Deactivate do: run another scene (its number), turn the lights of this one off (\"off\", OS 4 only), or nothing (null). A toggle scene locks the lights of the scene")
        .args("{ scene_id: number, to: number | 'off' | null }"),
    OpInfo::write("scene_lock_loads", "Lock the lights of a scene: homeowners cannot add or remove any (OS 4 only). Unlocking takes the toggle scene away")
        .args("{ scene_id: number, lock: boolean }"),
    OpInfo::write("scene_members_add", "Add lights to a scene")
        .args("{ scene_id: number, device_ids: number[] }"),
    OpInfo::write("scene_member_remove", "Take a light, or several at once, out of a scene. The answer holds the way back")
        .args("{ scene_id: number, device_id?: number, device_ids?: number[] }"),
    OpInfo::write("scene_lights_put", "Lights with everything they have in a scene, as scene gives them. A light that is not in the scene is added")
        .args("{ scene_id: number, lights: [{ device_id: number, flash: boolean, elements: [..], .. }] }"),
    OpInfo::write("scene_member_set", "Change one setting of a light in a scene: flash, ignore_ramp, track_level_tracking (0-4), track_level, track_color_tracking (0-2). Flash replaces the actions of the light by two of its own")
        .args("{ scene_id: number, device_id: number, field: string, value: any }"),
    OpInfo::write("scene_element_add", "Add one more timed action to a light in a scene")
        .args("{ scene_id: number, device_id: number }"),
    OpInfo::write("scene_element_remove", "Remove one timed action of a light in a scene")
        .args("{ scene_id: number, device_id: number, element: number }"),
    OpInfo::write("scene_element_set", "Change one value of an action: level (0-100; a light that does not dim: 0 or 100; a fan: its speed 0-4), level_rate, color_rate, delay (ms), level_enabled, color_enabled, level_preset_id, color_mode, color { x, y }, color_preset { id, origin }")
        .args("{ scene_id: number, device_id: number, element: number, field: string, value: any }"),
    OpInfo::write("scene_run", "Activate or deactivate a lighting scene now. Moves real lights. Deactivate does what scene_toggle_set says")
        .args("{ scene_id: number, action: 'activate' | 'deactivate' }"),
    OpInfo::write("scene_toggle_create", "Make a new scene with the same lights, all off, and use it as the toggle scene")
        .args("{ scene_id: number }"),
    OpInfo::write("scene_capture", "Take the brightness or color the lights have now into the scene").args("{ scene_id: number, what: 'levels' | 'colors' }"),
    OpInfo::write("scene_sync", "Write one scene, or every scene, to its lights again. The controller does not report the result").args("{ scene_id?: number }"),
    OpInfo::write("scene_ramp", "Brighten or dim a scene until stop. Moves real lights").args("{ scene_id: number, action: 'up' | 'down' | 'stop' }"),
    OpInfo::write("scene_apply", "Give many lights of a scene the same values at once. set takes the fields of scene_element_set and scene_member_set, for example { level: 40, level_rate: 2000 }")
        .args("{ scene_id: number, device_ids: number[], element?: number, set: object }"),
    OpInfo::write("scene_export", "Save lighting scenes to a file on this computer, to bring them into another project. Without scene_ids all of them").args("{ path: string, scene_ids?: number[], replace?: boolean }").local(),
    OpInfo::read("scene_file", "What is in a file of scene_export: its scenes, and for each light the one of this project with the same name and room (id), or what comes near").args("{ path: string }"),
    OpInfo::write("scene_import", "Make the scenes of a file in this project. scenes: only these names. lights: which light stands for one that does not match, by key of scene_file, null leaves it out. names: another name for a scene")
        .args("{ path: string, scenes?: string[], lights?: { [key: string]: number | null }, names?: { [name: string]: string } }"),
    OpInfo::read("scene_rooms", "Every room, whether its screens show this scene, and how many lights of the scene are in it").args("{ scene_id: number }"),
    OpInfo::write("scene_rooms_set", "Show a scene on the screens of these rooms, or hide it there").args("{ scene_id: number, rooms: number[], shown: boolean }"),
    // Scheduler
    OpInfo::read("schedule", "Every Scheduler entry: time, start, repeat rule, stop date, next occurrence"),
    OpInfo::read("sun", "Sunrise and sunset on a day, as the controller computes them").args("{ year: number, month: number, day: number }"),
    OpInfo::read("schedule_occurrences", "When scheduled events fire between two days")
        .args("{ from_year, from_month, from_day, to_year, to_month, to_day: number }"),
    OpInfo::write("schedule_save", "Create a Scheduler entry (no event_id) or change one. offset: 0 clock, 1 sunrise, 2 sunset; offset_minutes: minutes after midnight or +/- from the sun event; frequency: 0 once, 1 daily, 2 weekly, 3 monthly, 4 yearly; daymask: Sun 1 .. Sat 64; end_date null removes the stop date")
        .args("{ event_id?: number, name?: string, enabled?: boolean, offset?: number, offset_minutes?: number, randomize?: number, start_date?: { day, month, year }, start_period?: number, start_weekday?: number, frequency?: number, rate?: number, daymask?: number, end_date?: { day, month, year } | null }"),
    OpInfo::write("schedule_delete", "Delete a Scheduler entry with its own script. The controller also takes every script line about it out of all scripts: ask uses first. Entries made by another agent need force")
        .args("{ event_id: number, force?: boolean }"),
    // Timer
    OpInfo::read("timers", "Every timer of the Timer agent: interval, repeating, state"),
    OpInfo::write("timer_add", "Create a timer").args("{ name: string, interval_ms: number, repeating?: boolean }"),
    OpInfo::write("timer_modify", "Change a timer's name, interval or repeat setting")
        .args("{ id: number, name?: string, interval_ms?: number, repeating?: boolean }"),
    OpInfo::write("timer_delete", "Delete a timer. The controller also takes every script line about it out of all scripts: ask uses first. Undo makes it again and gives them back; it does not run then").args("{ id: number }"),
    OpInfo::write("timer_run", "Start, stop, restart, reset, pause or resume a timer now; an expiring timer runs its programming. restart: runs from the full time; reset: back to the full time, and goes on as it was, running or paused")
        .args("{ id: number, action: 'start' | 'stop' | 'restart' | 'reset' | 'pause' | 'resume' }"),
    // Variables
    OpInfo::read("variables", "The custom variables; with system: true every variable of every device").args("{ system?: boolean }"),
    OpInfo::write("variable_add", "Create a custom variable. type: 4 Boolean, 2 Number, 1 String, 3 Float, 14 Device (its value is the number of a device, 0 for none)")
        .args("{ name: string, type?: number, value?: string, description?: string }"),
    OpInfo::write("variable_set", "Set the value and/or the description of a custom variable")
        .args("{ variable_id: number, value?: string, description?: string }"),
    OpInfo::write("variable_rename", "Rename a custom variable").args("{ variable_id: number, name: string }"),
    OpInfo::write("variable_remove", "Delete a custom variable. The controller also takes out every line that sets it, every If and While that starts with it with all lines inside, and the script that runs when it changes. A line that copies it stays and writes nothing. find/uses lists them")
        .args("{ variable_id: number }"),
    OpInfo::read("known", "Agents that come with the controller software: file, name, what each is for, and whether the project has it"),
    OpInfo::write("agent_add", "Add an agent to the project. The controller must have its driver file: for a downloaded one run drivers/install first. History needs confirm: read its warning in known")
        .args("{ name: string, file: string, confirm?: true }"),
    OpInfo::write("agent_remove", "DESTROYS: remove an agent with everything set up in it. The controller also takes every script line that uses it out of all scripts, and the scripts on its own events never run again. Agents the controller needs are refused")
        .args("{ id: number, confirm: true }"),
    OpInfo::read("color_presets", "The presets of the Color agent as the agent itself lists them: id, name (cut after 11 letters), category, white (kelvin) or color (rgb, x, y, hue, saturation). Change them with agent_action: ADD_PRESET_CCT, ADD_PRESET_RGB, EDIT_PRESET_NAME, EDIT_PRESET_CCT, EDIT_PRESET_RGB, DELETE_PRESET"),
    OpInfo::write("agent_action", "Press one button of a downloaded agent's Actions tab, with the values it asks for (agent: actions[].params; one left out takes the driver's default). A name it does not know is refused, and so is a refusal of the driver (the Color agent's 502). output is what the driver printed, its only answer").args("{ id: number, command: string, params?: { NAME: value } }"),
    OpInfo::read("settings", "The on/off settings of UI Configuration, Driver Update or System Diagnostics").args("{ id: number }"),
    OpInfo::write("setting_set", "Change one of them. Keys: ui.display_logo, ui.show_history, driver_update.enabled, diagnostics.trouble_reports")
        .args("{ key: string, value: boolean | number }"),
    OpInfo::read("macros", "The macros: id and name. A macro's script is the event with the same number on the Macros agent"),
    OpInfo::write("macro_add", "Create a macro").args("{ name: string }"),
    OpInfo::write("macro_delete", "DESTROYS: delete a macro and its script. The controller also takes every script line about it out of all scripts: ask uses first. Undo makes it again and gives them back").args("{ id: number }"),
    OpInfo::write("macro_run", "Run a macro now. This sends real commands to real devices").args("{ id: number }"),
    OpInfo::read("button_screens", "Custom Buttons: every screen with its room and buttons"),
    OpInfo::write("button_screen_add", "Add a screen of up to six buttons to a room (room_id 0: every room)").args("{ room_id?: number, name: string, buttons: string[] }"),
    OpInfo::write("button_screen_set", "Rename a screen and its buttons; an empty name takes that button away").args("{ room_id: number, id: number, name: string, buttons: string[] }"),
    OpInfo::write("button_screen_remove", "DESTROYS: remove a screen; the scripts of its buttons never run again. Undo makes it again and gives them back").args("{ room_id: number, id: number }"),
    OpInfo::read("backup", "The Backup agent: schedule, what is included, last and next backup, cloud license"),
    OpInfo::write("backup_set", "Change the automatic backup: on or off, days (sun..sat, the whole list), time, what is included")
        .args("{ enabled?: boolean, days?: string[], hour?: number, minute?: number, options?: { INCLUDE_DRIVERS?: boolean, .. } }"),
    OpInfo::read("history", "The History agent: how long and how much it keeps, and the categories it knows"),
    OpInfo::write("history_set", "Change storage_days, storage_max_records, max_result_set_size, max_concurrent_queries (numbers) or record_system_events (boolean)")
        .args("{ field: string, value: any }"),
    OpInfo::read("history_query", "Recorded events between two times (seconds since 1970), the newest first. severity: Info, Warning or Critical, several with a colon")
        .args("{ from: number, to: number, severity?: string, category?: string, subcategory?: string, event?: string, name?: string, device_id?: number, limit?: number, offset?: number }"),
    OpInfo::read("users", "The users of the Identity agent. Passwords are never read"),
    OpInfo::write("user_add", "Add a user. Untested live").args("{ username: string, password: string }"),
    OpInfo::write("user_password", "Give a user a new password. It cannot be read back. Untested live").args("{ username: string, password: string }"),
    OpInfo::write("user_remove", "DESTROYS: remove a user with their favorites and preferences. Untested live").args("{ username: string }"),
    OpInfo::read("access", "The Access agent: active, what is locked, whether a code is set (never the code)"),
    OpInfo::write("access_set", "Change one Access setting. key: active, hide_digits (boolean), lock_minutes (1-60), lock_screen, or a key of access.locks with Unlocked, Locked or, where can_hide, Hidden. Not tried yet on a controller with users")
        .args("{ key: string, value: any }"),
    OpInfo::write("access_code_set", "Set the four digit Access code. It is never given out again. Not tried yet on a controller with users").args("{ code: string }"),
    OpInfo::read("media_sessions", "Media Sessions: the top of the master volume slider (limit), and what plays now: device, title, rooms with volume and mute, and which rooms could join (more)"),
    OpInfo::write("volume_limit_set", "Set the top of the session master volume slider").args("{ value: number }"),
    OpInfo::write("session_set", "Change what plays, one thing at a time: volume (0 to limit), step (one louder or quieter), muted, or room_id with plays (a room joins or leaves)")
        .args("{ session_id: number, volume?: number, step?: 'up' | 'down', muted?: boolean, room_id?: number, plays?: boolean }"),
    OpInfo::write("sessions_off", "Turn off what plays now: one session, or without session_id music and video in every room").args("{ session_id?: number }"),
    OpInfo::read("communication", "Communication (OS 3): its devices, devices of other makers, groups, how long a call rings, communication server. Keys and passwords are never read"),
    OpInfo::write("intercom_ring_set", "How long a call rings, 10 to 120 seconds").args("{ seconds: number }"),
    OpInfo::write("intercom_group_save", "Create an intercom group (no id) or change one; what is not given stays. members: numbers from communication.devices, the whole list, in the order they ring; in_turn: one after the other instead of all together").args("{ id?: number, name?: string, in_turn?: boolean, members?: number[] }"),
    OpInfo::write("intercom_group_remove", "Delete an intercom group").args("{ id: number }"),
    OpInfo::write("intercom_device_save", "Add a door station or phone of another maker to the intercom (no id) or change it; what is not given stays. address: user@IP address; camera_id: number from communication.cameras or 0; button_1 and button_2: words on the buttons of a door station, empty for none; hidden: not in the list on the screens")
        .args("{ id?: number, name?: string, address?: string, password?: string, door_station?: boolean, camera_id?: number, button_1?: string, button_2?: string, hidden?: boolean }"),
    OpInfo::write("intercom_device_remove", "DESTROYS: delete a device of another maker from the intercom. Its password is lost").args("{ id: number }"),
    OpInfo::write("server_event", "Add, rename (new_name) or remove (remove: true) an event of the communication server").args("{ name: string, new_name?: string, remove?: boolean }"),
    OpInfo::read("screensaver", "Screen Saver: where the photos are, how long each stays, gray or black beside them, and the devices that can hold them"),
    OpInfo::read("daylight", "Daylight: the programs with their times, brightness and color temperature, and the lights that can follow one. place: where the project says the house is; elsewhere_km: a program keeps the place of somewhere else, so far away"),
    OpInfo::write("daylight_save", "Create a Daylight program (no id) or change one; what is not given stays. custom: true only for a new one, it has steps in place of sunrise, sunset, brightness and white. follow_sun: the real sunrise and sunset of the place")
        .args("{ id?: number, name?: string, custom?: boolean, follow_sun?: boolean, sunrise?: string, sunset?: string, brightness?: { morning?: number, midday?: number, evening?: number }, white?: { morning?: number, midday?: number, evening?: number }, steps?: { time: string, brightness: number, white: number }[], led_on?: string, led_off?: string, devices?: number[], latitude?: string, longitude?: string, address?: string }"),
    OpInfo::write("daylight_remove", "DESTROYS: delete a Daylight program").args("{ id: number }"),
    OpInfo::write("daylight_run", "Start or stop a Daylight program in the real house; review shows its whole day in about a minute").args("{ id: number, action: \"start\" | \"stop\" | \"review\" | \"review_stop\" }"),
    OpInfo::write("color_order", "The order of the Color presets").args("{ ids: number[] }"),
    OpInfo::write("color_export", "Write the Color presets to a file of this computer").args("{ path: string }"),
    OpInfo::write("color_import", "Replace the Color presets by those of a file that was exported").args("{ path: string }").destroys("The presets that are there now: they are replaced"),
    OpInfo::read("doorbells", "Communication V2: the doorbells and door stations that registered, whether each rings in Surveillance, and the touch panels that ring for it"),
    OpInfo::write("doorbells_set", "Communication V2 on or off for all devices (on alone) or for one, and the touch panels that ring for one. Refresh Navigators afterwards")
        .args("{ device_id?: number, on?: boolean, panels?: number[] }"),
    OpInfo::write("doorbell_test", "Ring as if somebody pressed this doorbell, in the real house").args("{ device_id: number }"),
    OpInfo::read("screensaver_photos", "The photos of the Screen Saver on the controller; `why` says why there are none to manage"),
    OpInfo::read("screensaver_photo", "One photo of the Screen Saver, small: its points row by row, each red * 65536 + green * 256 + blue").args("{ name: string }"),
    OpInfo::write("screensaver_photo_add", "Copy a photo (bmp, gif, jpg, tif, png) of this computer to the Screen Saver, in every size the screens need").args("{ path: string }"),
    OpInfo::write("screensaver_photo_remove", "DESTROYS: delete photos of the Screen Saver, in every size").args("{ names: string[] }"),
    OpInfo::write("screensaver_set", "Change the Screen Saver").args("{ device_id?: number, folder?: string, seconds?: number, gray?: boolean }"),
    OpInfo::read("touch_screens", "UI Configuration: every touch screen with its screen saver, its Return to Home time and its user as they are now, and the users a screen can belong to"),
    OpInfo::write("touch_screen_set", "UI Configuration: change the screen saver, Return to Home After or the user of one touch screen; read back. mode: none, blank, dateandtime, media, photos, custom. begin_after and return_home in seconds. turn_off and turn_on: the hours of night_mode, 24 is midnight. The options of a mode are named mode.option, as touch_screens lists them")
        .args("{ id: number, set: { mode?: string, begin_after?: number, brightness_control?: boolean, animate_text?: boolean, night_mode?: boolean, turn_off?: number, turn_on?: number, return_home?: number, user?: string } }"),
    OpInfo::write("favorites", "UI Configuration: add things to the favorites of every room (watch, listen, lights, shades, comfort, security, intercom, wakeup, goodnight, history, services, custom_buttons), or clear: true to take away everything people picked. Cannot be read back or undone")
        .args("{ add?: string[], clear?: boolean }"),
    // Announcements
    OpInfo::read("announcements", "Every announcement in full, the rooms with a volume, and the screens that can show or play one. sound: false does not ask each room whether it can play")
        .args("{ sound?: boolean }"),
    OpInfo::read("announcement_files", "The sounds and pictures on the controller"),
    OpInfo::write("announcement_save", "Create an announcement (no id, like copy_of when given) or change one; what is not given stays. sound: a file of announcement_files or a web address. close_after_ms: the message stays that long. rooms play at their volume, or as loud as they are without one. screens show text and picture, speakers are touch screens that play the sound themselves. priority, target_time_s, force_after_s and not_after_s need OS 4")
        .args("{ id?: number, copy_of?: number, name?: string, sound?: string, start_delay_ms?: number, stop_delay_ms?: number, text?: string, picture?: string, variable_id?: number, picture_delay_ms?: number, close_after_ms?: number, ok_button?: boolean, priority?: 0 | 1 | 2, target_time_s?: number, force_after_s?: number, not_after_s?: number, rooms?: { id: number, volume?: number }[], screens?: number[], speakers?: { id: number, volume?: number }[] }"),
    OpInfo::write("announcement_remove", "Delete an announcement. The controller also takes every script line about it out of all scripts: ask uses first. Undo makes it again and gives them back").args("{ id: number }"),
    OpInfo::write("announcement_run", "Play an announcement now, in real rooms").args("{ id: number }"),
    OpInfo::write("announcement_file_add", "Copy a sound (wav, mp3, aac, m4a, flac, ogg, wma, aif) or picture (jpg, png, bmp, gif) from this computer to the controller, up to 100 MB")
        .args("{ path: string, name?: string, replace?: boolean }"),
    OpInfo::write("announcement_file_remove", "DESTROYS: delete a sound or picture on the controller").args("{ name: string }"),
    // Wake/Sleep
    OpInfo::read("wakes", "Every room that wakes and sleeps: time, days, lights, music, shades, and whether it is on"),
    OpInfo::read("wake_choices", "The lights, shades and sources a room can wake with; with source_id and type (watch, listen) also its channels or stations")
        .args("{ room_id: number, source_id?: number, type?: string }"),
    OpInfo::write("wake_save", "Create the wake-up of a room (no id; one per room) or change it; what is not given stays. light_id and shade_id 0: all. _shown: people can change it on the screen, _on: what it does when they do not")
        .args("{ id?: number, room_id?: number, hour?: number, minute?: number, days?: string[], sleep_minutes?: number, lights_shown?: boolean, lights_on?: boolean, light_id?: number, ramp_s?: number, media_shown?: boolean, media_on?: boolean, tv_only?: boolean, media_type?: 'watch' | 'listen', source_id?: number, item_id?: number, shades_shown?: boolean, shades_on?: boolean, shade_id?: number }"),
    OpInfo::write("wake_remove", "Delete the wake-up of a room. The controller also takes every script line about it out of all scripts: ask uses first").args("{ id: number }"),
    OpInfo::write("wake_switch", "Switch the wake-up of a room on or off, as people do on their touch screen").args("{ id: number, on: boolean }"),
    OpInfo::write("wake_run", "Wake a room now, or let it fall asleep. Real lights and speakers follow").args("{ id: number, what: 'wake' | 'sleep' }"),
    // Push and email messages
    OpInfo::read("messages", "The messages of Push Notification (kind push) or Email Notification (kind email)").args("{ kind: 'push' | 'email' }"),
    OpInfo::write("message_save", "Create a message (no id, like copy_of when given) or change one; what is not given stays. A variable stands in subject or text as ${device::variable}, for the project's own ones ${100001::number}. to: several addresses with commas")
        .args("{ kind: 'push' | 'email', id?: number, copy_of?: number, name?: string, subject?: string, text?: string, to?: string, category?: number, severity?: number, attachments?: { owner: number, id: number }[] }"),
    OpInfo::write("message_remove", "Delete a message. Push: the controller also takes every script line about it out of all scripts: ask uses first. Email: script lines keep a copy of the message and go on sending it. Undo makes it again").args("{ kind: 'push' | 'email', id: number }"),
    OpInfo::write("message_send", "Send a message now, to real people").args("{ kind: 'push' | 'email', id: number }"),
    // Media Scenes
    OpInfo::read("media_scenes", "Every media scene: its rooms, what each room shares with the others, and whether it plays now"),
    OpInfo::write("media_scene_save", "Create a media scene (no id, like copy_of when given) or change one; what is not given stays. In a room source, volume, mute and off say what follows the scene; start_volume is the level it starts at, null: as it is. one_volume: the scene has one volume for all rooms, volume is where it starts")
        .args("{ id?: number, copy_of?: number, name?: string, always_on?: boolean, one_volume?: boolean, volume?: number, rooms?: { id: number, source?: boolean, volume?: boolean, mute?: boolean, off?: boolean, start_volume?: number | null }[] }"),
    OpInfo::write("media_scene_remove", "Delete a media scene. The controller also takes every script line about it out of all scripts: ask uses first. Undo makes it again and gives them back").args("{ id: number }"),
    OpInfo::write("media_scene_run", "Switch a media scene on or off, or set the volume it plays at. Real rooms follow").args("{ id: number, on?: boolean, volume?: number }"),
    // Guest Services
    OpInfo::read("services", "Guest Services: the menu guests see, in order, with the buttons of the project that can be put in it"),
    OpInfo::write("service_save", "Create a guest service (no id) or change one; what is not given stays. picture: number in services.pictures. With button_id a button of the project comes into the menu")
        .args("{ id?: number, name?: string, about?: string, picture?: number, reset_minutes?: number, opera_request?: string, button_id?: number }"),
    OpInfo::write("service_remove", "Delete a guest service, or take a button out of the menu").args("{ id: number }"),
    OpInfo::write("service_order", "Put the menu in this order; every id once").args("{ ids: number[] }"),
    // Any agent
    OpInfo::write("property_set", "Change one property of a Lua agent (UPDATE_PROPERTY). A password is confirmed by what is kept being another one; it is never in an answer. Untested live")
        .args("{ id: number, name: string, value: string }"),
];

type Work<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = AreaResult> + Send + 'a>>;
/// Puts one op's work on the heap, from a small frame of its own (see the test).
fn boxed<'a, F: std::future::Future<Output = AreaResult> + Send + 'a>(make: impl FnOnce() -> F) -> Work<'a> {
    Box::pin(make())
}

/// Only the names in one of the lists ("scenes", "announcements", "media_scenes"), as the op of that name has them. The op
/// asks every scene and every room besides, which is a call each, and who compares names needs none of that.
pub async fn names(ctx: &Ctx, op: &str) -> AreaResult<Vec<String>> {
    match op {
        "scenes" => scenes::all_names(ctx).await,
        "announcements" => announcements::all_names(ctx).await,
        "media_scenes" => media_scenes::all_names(ctx).await,
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

/// Run one op.
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let args = Args::new(args);
    let Some(w) = work(op, &args, ctx) else { return Err(AreaError::unknown_op(KEY, op)) };
    w.await
}
fn work<'a>(op: &str, args: &'a Args, ctx: &'a Ctx) -> Option<Work<'a>> {
    Some(match op {
        "ping" => boxed(|| async { Ok(json!({ "area": KEY, "pong": true })) }),
        "list" => boxed(|| list(ctx)),
        "agent" => boxed(|| async move { agent(ctx, args.i64("id")?).await }),

        "uses" => boxed(|| uses::uses(ctx, args)),
        "scenes" => boxed(|| scenes::list(ctx)),
        "scene_buttons" => boxed(|| uses::buttons(ctx, args)),
        "scene" => boxed(|| async move { scenes::get(ctx, args.i64("scene_id")?).await }),
        "scene_lights" => boxed(|| scenes::lights(ctx, args)),
        "scene_add" => boxed(|| scenes::add(ctx, args)),
        "scene_duplicate" => boxed(|| scenes::duplicate(ctx, args)),
        "scene_rename" => boxed(|| scenes::rename(ctx, args)),
        "scene_delete" => boxed(|| scenes::delete(ctx, args)),
        "entry_back" => boxed(|| back::again(ctx, args)),
        "scene_set" => boxed(|| scenes::set(ctx, args)),
        "scene_lock_loads" => boxed(|| scene_toggle::lock(ctx, args)),
        "scene_colors_put" => boxed(|| scenes::colors_put(ctx, args)),
        "scene_toggle_set" => boxed(|| scene_toggle::set(ctx, args)),
        "scene_members_add" => boxed(|| scenes::members_add(ctx, args)),
        "scene_member_remove" => boxed(|| scenes::member_remove(ctx, args)),
        "scene_lights_put" => boxed(|| scene_file::put(ctx, args)),
        "scene_member_set" => boxed(|| scenes::member_set(ctx, args)),
        "scene_element_add" => boxed(|| scenes::element_add(ctx, args)),
        "scene_element_remove" => boxed(|| scenes::element_remove(ctx, args)),
        "scene_element_set" => boxed(|| scenes::element_set(ctx, args)),
        "scene_run" => boxed(|| scenes::run(ctx, args)),
        "scene_export" => boxed(|| scene_file::export(ctx, args)),
        "scene_file" => boxed(|| scene_file::look(ctx, args)),
        "scene_import" => boxed(|| scene_file::import(ctx, args)),
        "scene_rooms" => boxed(|| async { scene_rooms::rooms(ctx, args.i64("scene_id")?).await }),
        "scene_rooms_set" => boxed(|| scene_rooms::set(ctx, args)),

        "schedule" => boxed(|| scheduler::list(ctx)),
        "sun" => boxed(|| scheduler::sun(ctx, args)),
        "schedule_occurrences" => boxed(|| scheduler::occurrences(ctx, args)),
        "schedule_save" => boxed(|| scheduler::save(ctx, args)),
        "schedule_delete" => boxed(|| scheduler::delete(ctx, args)),

        "timers" => boxed(|| timers::list(ctx)),
        "timer_add" => boxed(|| timers::add(ctx, args)),
        "timer_modify" => boxed(|| timers::modify(ctx, args)),
        "timer_delete" => boxed(|| timers::delete(ctx, args)),
        "timer_run" => boxed(|| timers::run(ctx, args)),

        "variables" => boxed(|| variables::list(ctx, args)),
        "variable_add" => boxed(|| variables::add(ctx, args)),
        "variable_set" => boxed(|| variables::set(ctx, args)),
        "variable_rename" => boxed(|| variables::rename(ctx, args)),
        "variable_remove" => boxed(|| variables::remove(ctx, args)),

        "scene_toggle_create" => boxed(|| scene_toggle::create(ctx, args)),
        "scene_capture" => boxed(|| scenes::capture(ctx, args)),
        "scene_sync" => boxed(|| scenes::sync(ctx, args)),
        "scene_ramp" => boxed(|| scenes::ramp(ctx, args)),
        "scene_apply" => boxed(|| scenes::apply(ctx, args)),

        "known" => boxed(|| extra::known(ctx)),
        "agent_add" => boxed(|| extra::add(ctx, args)),
        "agent_remove" => boxed(|| extra::remove(ctx, args)),
        "color_presets" => boxed(|| extra::color_presets(ctx)),
        "agent_action" => boxed(|| extra::action_run(ctx, args)),
        "settings" => boxed(|| extra::settings(ctx, args)),
        "setting_set" => boxed(|| extra::setting_set(ctx, args)),
        "macros" => boxed(|| extra::macros(ctx)),
        "macro_add" => boxed(|| extra::macro_add(ctx, args)),
        "macro_delete" => boxed(|| extra::macro_delete(ctx, args)),
        "macro_run" => boxed(|| extra::macro_run(ctx, args)),
        "button_screens" => boxed(|| extra::button_screens(ctx)),
        "button_screen_add" => boxed(|| extra::button_screen_add(ctx, args)),
        "button_screen_set" => boxed(|| extra::button_screen_set(ctx, args)),
        "button_screen_remove" => boxed(|| extra::button_screen_remove(ctx, args)),
        "backup" => boxed(|| extra::backup(ctx)),
        "backup_set" => boxed(|| extra::backup_set(ctx, args)),
        "history" => boxed(|| extra::history(ctx)),
        "history_set" => boxed(|| extra::history_set(ctx, args)),
        "history_query" => boxed(|| extra::history_query(ctx, args)),
        "users" => boxed(|| extra::users(ctx)),
        "user_add" => boxed(|| extra::user_add(ctx, args)),
        "user_password" => boxed(|| extra::user_password(ctx, args)),
        "user_remove" => boxed(|| extra::user_remove(ctx, args)),
        "access" => boxed(|| extra::access(ctx)),
        "media_sessions" => boxed(|| sessions::sessions(ctx)),
        "volume_limit_set" => boxed(|| sessions::volume_limit_set(ctx, args)),
        "session_set" => boxed(|| sessions::session_set(ctx, args)),
        "sessions_off" => boxed(|| sessions::sessions_off(ctx, args)),
        "communication" => boxed(|| intercom::read(ctx)),
        "intercom_ring_set" => boxed(|| intercom::ring_set(ctx, args)),
        "intercom_group_save" => boxed(|| intercom::group_save(ctx, args)),
        "intercom_group_remove" => boxed(|| intercom::group_remove(ctx, args)),
        "intercom_device_save" => boxed(|| intercom::device_save(ctx, args)),
        "intercom_device_remove" => boxed(|| intercom::device_remove(ctx, args)),
        "server_event" => boxed(|| intercom::server_event(ctx, args)),
        "access_set" => boxed(|| extra::access_set(ctx, args)),
        "access_code_set" => boxed(|| extra::access_code(ctx, args)),
        "screensaver" => boxed(|| extra::screen_saver(ctx)),
        "daylight" => boxed(|| daylight::list(ctx)),
        "daylight_save" => boxed(|| daylight::save(ctx, args)),
        "daylight_remove" => boxed(|| daylight::remove(ctx, args)),
        "daylight_run" => boxed(|| daylight::run(ctx, args)),
        "color_order" => boxed(|| extra::color_order(ctx, args)),
        "color_export" => boxed(|| extra::color_export(ctx, args)),
        "color_import" => boxed(|| extra::color_import(ctx, args)),
        "doorbells" => boxed(|| doorbells::list(ctx)),
        "doorbells_set" => boxed(|| doorbells::set(ctx, args)),
        "doorbell_test" => boxed(|| doorbells::test(ctx, args)),
        "screensaver_photos" => boxed(|| photos::list(ctx)),
        "screensaver_photo" => boxed(|| photos::one(ctx, args)),
        "screensaver_photo_add" => boxed(|| photos::add(ctx, args)),
        "screensaver_photo_remove" => boxed(|| photos::remove(ctx, args)),
        "screensaver_set" => boxed(|| extra::screen_saver_set(ctx, args)),
        "touch_screens" => boxed(|| touch::list(ctx)),
        "touch_screen_set" => boxed(|| touch::set(ctx, args)),
        "favorites" => boxed(|| extra::favorites(ctx, args)),

        "announcements" => boxed(|| async { announcements::list(ctx, args.bool_or("sound", true)?).await }),
        "announcement_files" => boxed(|| announcements::files(ctx)),
        "announcement_save" => boxed(|| announcements::save(ctx, args)),
        "announcement_remove" => boxed(|| announcements::remove(ctx, args)),
        "announcement_run" => boxed(|| announcements::run(ctx, args)),
        "announcement_file_add" => boxed(|| announcements::file_add(ctx, args)),
        "announcement_file_remove" => boxed(|| announcements::file_remove(ctx, args)),
        "wakes" => boxed(|| wake::list(ctx)),
        "wake_choices" => boxed(|| wake::choices(ctx, args)),
        "wake_save" => boxed(|| wake::save(ctx, args)),
        "wake_remove" => boxed(|| wake::remove(ctx, args)),
        "wake_switch" => boxed(|| wake::switch(ctx, args)),
        "wake_run" => boxed(|| wake::run(ctx, args)),
        "messages" => boxed(|| messages::list(ctx, args)),
        "message_save" => boxed(|| messages::save(ctx, args)),
        "message_remove" => boxed(|| messages::remove(ctx, args)),
        "message_send" => boxed(|| messages::send_now(ctx, args)),
        "media_scenes" => boxed(|| media_scenes::list(ctx)),
        "media_scene_save" => boxed(|| media_scenes::save(ctx, args)),
        "media_scene_remove" => boxed(|| media_scenes::remove(ctx, args)),
        "media_scene_run" => boxed(|| media_scenes::run(ctx, args)),
        "services" => boxed(|| services::list(ctx)),
        "service_save" => boxed(|| services::save(ctx, args)),
        "service_remove" => boxed(|| services::remove(ctx, args)),
        "service_order" => boxed(|| services::order(ctx, args)),

        "property_set" => boxed(|| property_set(ctx, args)),
        _ => return None,
    })
}

/// `list`: the agents of the project, in name order, plus the built-in Variables entry
/// Composer shows in its Agents list.
async fn list(ctx: &Ctx) -> AreaResult {
    let items = ctx.items().await?;
    let mut agents: Vec<Value> = items
        .of_type(item_type::AGENT)
        .iter()
        .map(|n| {
            let file = n.driver_file.clone().unwrap_or_default();
            let base = driver_base(&file);
            json!({
                "id": n.id,
                "name": n.name,
                "kind": kind_of(&base, &n.name),
                "driver": file,
                "system": is_system_agent(&base),
                "builtin": false,
                "leaving": extra::leaving(ctx, &base),
            })
        })
        .collect();
    agents.push(json!({
        "id": variables::VARIABLES_DEVICE,
        "name": "Variables",
        "kind": "variables",
        "driver": "",
        "system": false,
        "builtin": true,
    }));
    agents.sort_by(|a, b| {
        let k = |v: &Value| v["name"].as_str().unwrap_or("").to_lowercase();
        k(a).cmp(&k(b))
    });
    Ok(json!({ "agents": agents }))
}

/// `agent`: the readable view of one agent.
async fn agent(ctx: &Ctx, id: i64) -> AreaResult {
    let item = agent_item(ctx, id).await?;
    let names = Names::load(ctx).await?;
    let mut v = generic::view(&item, &names);
    // A setting that holds a device: the ones it can be. In `options` stand the files its driver asks for.
    for p in v["properties"].as_array_mut().into_iter().flatten().filter(|p| p["type"] == "device_selector") {
        let files: Vec<String> = p["options"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
        p["choices"] = json!(generic::choices(&*ctx.items().await?, &files));
    }
    if v["driver"].as_str().is_some_and(|d| d.to_ascii_lowercase().ends_with(".c4z")) {
        v["lua_allowed"] = json!(lua_allowed(ctx, id).await);
    }
    Ok(v)
}
/// Whether Lua can be run inside a driver. `GET_STATUS`, as Composer's Lua tab asks: the maker of an encrypted driver
/// forbids it, and the controller then drops the code without a word (tried on 4.3.0 with the Color agent). `None`: no answer.
pub async fn lua_allowed(ctx: &Ctx, id: i64) -> Option<bool> {
    let d = ctx.director().await.ok()?;
    let r = tokio::time::timeout(std::time::Duration::from_secs(4), d.agent_request(id, "GET_STATUS", &[])).await.ok()?.ok()?;
    allows(&r.root)
}
fn allows(root: &c4_core::xml::Element) -> Option<bool> {
    let s = root.iter("status").find(|s| s.child_text("name").is_some_and(|n| n.trim() == "Allow Execute"))?;
    s.child_text("value").map(|v| v.trim() == "true")
}

/// `property_set`: change one property of a Lua agent. `UPDATE_PROPERTY` with `Name` and
/// `Value` on the agent-request channel (the call `engine/build_from_template.py` uses for
/// driver settings). A password that a person typed goes the same way, as `system/set_property` sends it; what the
/// list shows in its place is refused, it would destroy the real one. Untested live (it would edit an agent that already exists).
async fn property_set(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let name = args.str("name")?;
    let value = args.str("value")?;
    let item = agent_item(ctx, id).await?;
    let props = generic::properties_json(&item);
    let Some(prop) = props.iter().find(|p| p["name"].as_str() == Some(name)) else {
        return Err(AreaError::not_found(format!("{} has no property called \"{name}\".", item.name)));
    };
    // Typed new it goes in like any other. What the list shows in its place must never be written: it would replace the real one.
    let secret = prop["type"] == "password" || is_secret_name(name);
    if secret && (value.trim().is_empty() || value == state::HIDDEN) {
        return Err(AreaError::bad_request("Type the new password. The one that is stored is never shown."));
    }
    if prop["type"] == "label" || prop["readonly"].as_bool().unwrap_or(true) {
        return Err(AreaError::conflict(format!("\"{name}\" is read-only.")));
    }
    let options: Vec<&str> = prop["options"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if prop["type"] == "device_selector" {
        let items = ctx.items().await?;
        if let Some(gone) = value.split(',').map(str::trim).filter(|v| !v.is_empty()).find(|v| v.parse().ok().and_then(|id| items.by_id(id)).is_none()) {
            return Err(AreaError::bad_request(format!("\"{name}\" holds a device of the project, and there is no {gone}.")));
        }
    } else if prop["type"] == "color_selector" {
        if generic::red_green_blue(value).is_none() { return Err(AreaError::bad_request(format!("\"{name}\" is a color: red, green and blue from 0 to 255, like 255,160,60."))) }
    } else if !options.is_empty() && !options.contains(&value) {
        return Err(AreaError::bad_request(format!("\"{name}\" must be one of: {}.", options.join(", "))));
    }
    let stored = |i: &state::AgentItem| i.lua_properties().into_iter().find(|(k, _)| k == name).map(|(_, v)| v);
    let before = stored(&item);
    let d = ctx.director().await?;
    let r = d.agent_request(id, "UPDATE_PROPERTY", &[("Name", name), ("Value", value)]).await?.check()?;
    if let Some(why) = agent_failure(&r.root) {
        return Err(AreaError::fault("UPDATE_PROPERTY", why));
    }
    ctx.invalidate("agents:item:");
    ctx.invalidate("programming:agents");
    ctx.invalidate_items();
    let after = agent_item(ctx, id).await?;
    let got = stored(&after);
    // A password is kept scrambled: that it is another one now is the proof, and it is never in the answer.
    if secret {
        return if got.is_some() && got != before { Ok(json!({ "id": id, "name": name, "password": true })) } else { Err(AreaError::not_confirmed(format!("The controller took it, but what it keeps for \"{name}\" did not change. When it was the same password as before, that is right."))) };
    }
    match got {
        Some(v) if v == value => Ok(json!({ "id": id, "name": name, "value": v })),
        Some(v) => Err(AreaError::not_confirmed(format!(
            "The Director accepted the change but \"{name}\" is still \"{v}\"."
        ))),
        None => Err(AreaError::not_confirmed(format!(
            "The Director accepted the change but \"{name}\" cannot be read back."
        ))),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_locked_driver_says_so_itself() {
        let r = |v: &str| super::allows(&c4_ctx::c4_core::xml::Element::parse(&format!("<c4soap name=\"SendToDevice\" result=\"1\"><statuses><status><name>Allow Execute</name><value>{v}</value></status></statuses></c4soap>")).unwrap());
        assert_eq!((r("true"), r("false")), (Some(true), Some(false)));
        assert_eq!(super::allows(&c4_ctx::c4_core::xml::Element::parse("<c4soap result=\"1\"/>").unwrap()), None);
    }
    /// The window runs ops on threads with small stacks, and a debug build gives one big function
    /// one big frame. The frame is the same whatever the op, so a name that does not exist
    /// measures it and does nothing.
    #[test]
    fn dispatch_fits_on_a_small_stack() {
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(|| {
                let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
                let ctx = c4_ctx::Ctx::new(c4_ctx::CtxConfig::default());
                assert!(rt.block_on(super::dispatch("no_such_op", c4_ctx::json!({}), &ctx)).is_err());
            })
            .unwrap()
            .join()
            .unwrap();
    }

    use super::*;

    #[test]
    fn ops_are_unique_and_described() {
        let mut names: Vec<&str> = OPS.iter().map(|o| o.name).collect();
        let n = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(n, names.len(), "an op is listed twice");
        for op in OPS {
            assert!(!op.summary.is_empty(), "{} has no summary", op.name);
        }
        // Everything that changes the controller is marked as a write.
        for op in OPS {
            let writes = ["_add", "_set", "_delete", "_remove", "_rename", "_save", "_modify", "_run", "_duplicate", "_lock"];
            if writes.iter().any(|w| op.name.contains(w)) {
                assert!(op.write, "{} must be a write", op.name);
            }
        }
    }
}
