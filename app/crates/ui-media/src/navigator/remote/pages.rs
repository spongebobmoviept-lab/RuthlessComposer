//! What the screen of a remote lists: the start, the rooms, the sources, and the menus of the room that show something.
//! Only what the controller says is listed. The real remote has more (its own settings, the Favorites); those are not here.
use crate::live::{self, Live, Room, degrees};
use crate::navigator::menus::{Entry as Device, Menu, Reply, menu_icon};
use crate::navigator::{Source, Sources};
use kit::Icon;

/// What the screen shows.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Page { /** The start. The SR-260 shows the room there. */ #[default] Home, Watch, Listen, /** The SR-260's LIST. */ List, /** The floors of a house that has more than one, for the SR-260. */ Floors, /** All rooms, or those of one floor. */ Rooms(Option<String>), /** Another menu of the room, by its key. */ Menu(String) }
impl Page {
    /// Where the way back leads.
    pub fn up(&self, sr: bool, floors: usize) -> Page { match self { Page::Rooms(Some(_)) if floors > 1 => Page::Floors, Page::Home | Page::List => Page::Home, Page::Menu(k) if matches!(k.as_str(), "cameras" | "locks") => Page::Menu("security".into()), _ if sr => Page::List, _ => Page::Home } }
    pub fn title(&self, menus: Option<&Reply>) -> String { match self { Page::Home => String::new(), Page::Watch => "Watch".into(), Page::Listen => "Listen".into(), Page::List => "Menu".into(), Page::Floors => "Location".into(), Page::Rooms(None) => "Rooms".into(), Page::Rooms(Some(f)) => f.clone(), Page::Menu(k) => menus.and_then(|m| m.menus.iter().find(|m| m.key == *k)).map_or_else(String::new, |m| label(m)) } }
}
/// What happens when an entry is picked.
#[derive(Clone, PartialEq, Debug)]
pub enum Go { Page(Page), /** The remote works this room from now on. */ Room(i64), Watch(i64), Listen(i64), Light(i64, bool), Camera(i64, String), /** It is worked in the middle of the page. */ Controls }
impl Go {
    /// It changes something in the house: not on a look only system.
    pub fn acts(&self) -> bool { matches!(self, Go::Watch(_) | Go::Listen(_) | Go::Light(..)) }
}
#[derive(Clone, PartialEq, Debug)]
pub struct Line { pub name: String, /** How it is now, at the end of the line. */ pub state: String, pub icon: Icon, /** It is the one that is on. */ pub on: bool, /** What it is called for a screen reader. */ pub said: String, pub go: Go }

fn label(m: &Menu) -> String { if m.key == "lights" { "Lighting".into() } else { m.label.clone() } }
fn shown(m: &Menu) -> impl Iterator<Item = &Device> { m.devices.iter().filter(|d| !d.hidden) }
fn by_key<'a>(menus: Option<&'a Reply>, key: &str) -> Option<&'a Menu> { menus?.menus.iter().find(|m| m.key == key) }

/// The entries the remote starts with: only the menus that show something in this room.
/// `sr`: the SR-260 calls the way to another room "Location".
pub fn start(sr: bool, room: Option<&Room>, live: &Live, sources: Option<&Sources>, menus: Option<&Reply>) -> Vec<Line> {
    let mut out = vec![Line { name: if sr { "Location" } else { "Change Rooms" }.into(), state: String::new(), icon: Icon::Building, on: false, said: if sr { "Location" } else { "Change Rooms" }.into(), go: Go::Page(if sr { Page::Floors } else { Page::Rooms(None) }) }];
    let Some(room) = room else { return out };
    for (name, icon, watch) in [("Watch", Icon::Tv, true), ("Listen", Icon::Music, false)] {
        // While the menus are read it is not known to be empty.
        if sources.is_some_and(|s| if watch { &s.watch } else { &s.listen }.iter().all(|s| s.hidden)) { continue }
        let now = playing(room, watch).map(|d| live.name(d));
        out.push(Line { name: name.into(), on: false, state: now.unwrap_or_default(), icon, said: format!("{name} on the screen"), go: Go::Page(if watch { Page::Watch } else { Page::Listen }) });
    }
    for key in ["lights", "comfort", "security", "shades"] {
        let Some(m) = by_key(menus, key) else { continue };
        if menu(key, live, menus).is_empty() { continue }
        let on = if key == "lights" { shown(m).filter(|d| light(live, d.id).is_some_and(|l| l.on == Some(true))).count() } else { 0 };
        out.push(Line { name: label(m), state: if on > 0 { format!("{on} on") } else { String::new() }, icon: menu_icon(key), on: false, said: format!("{} on the screen", label(m)), go: Go::Page(Page::Menu(key.into())) });
    }
    out
}
/// What the room watches, or listens to.
fn playing(room: &Room, watch: bool) -> Option<i64> { room.av.playing().and(if watch { room.av.video } else { room.av.audio }).filter(|d| *d > 0) }
fn light(live: &Live, id: i64) -> Option<&live::Light> { live.now.rooms.iter().flat_map(|r| &r.lights).find(|l| l.id == id) }

pub fn sources(room: &Room, list: &[Source], watch: bool) -> Vec<Line> {
    let now = playing(room, watch);
    list.iter().filter(|s| !s.hidden).map(|s| Line { name: s.name.clone(), state: String::new(), icon: live::icon(&s.kind, &s.proxy), on: now == Some(s.id), said: s.name.clone(), go: if watch { Go::Watch(s.id) } else { Go::Listen(s.id) } }).collect()
}

/// The floors, by name, in the order of the project. Hidden rooms are on no remote.
pub fn floors(live: &Live) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for r in live.now.rooms.iter().filter(|r| !r.hidden) { let f = r.floor.clone().unwrap_or_default(); if !out.contains(&f) { out.push(f) } }
    out
}
pub fn rooms(live: &Live, floor: Option<&str>, aimed: Option<i64>) -> Vec<Line> {
    live.now.rooms.iter().filter(|r| (!r.hidden || Some(r.id) == aimed) && floor.is_none_or(|f| r.floor.as_deref().unwrap_or("") == f))
        .map(|r| Line { name: r.name.clone(), state: r.av.playing().map(|d| live.name(d)).unwrap_or_default(), icon: Icon::Room, on: Some(r.id) == aimed, said: format!("Use the remote in {}", r.name), go: Go::Room(r.id) }).collect()
}
/// The floors as entries; a house with one floor goes straight to its rooms.
pub fn places(live: &Live, aimed: Option<i64>) -> Vec<Line> {
    let all = floors(live);
    if all.len() < 2 { return rooms(live, None, aimed) }
    let here = aimed.and_then(|id| live.room(id)).map(|r| r.floor.clone().unwrap_or_default());
    all.into_iter().map(|f| Line { name: if f.is_empty() { "Rooms".into() } else { f.clone() }, state: String::new(), icon: Icon::Floor, on: here.as_ref() == Some(&f), said: format!("Floor {f}"), go: Go::Page(Page::Rooms(Some(f))) }).collect()
}

/// One menu of the room, in the order the room has it.
pub fn menu(key: &str, live: &Live, menus: Option<&Reply>) -> Vec<Line> {
    let Some(m) = by_key(menus, key) else { return vec![] };
    let line = |name: String, state: String, icon: Icon, on: bool, go: Go| Line { said: format!("{name} in the menu"), name, state, icon, on, go };
    shown(m).filter_map(|d| {
        // An entry of the menu itself opens another menu, if that one shows something.
        if d.kind == "menu" {
            let key = match d.name.as_str() { "Cameras" => "cameras", "Locks & Sensors" => "locks", _ => return None };
            return (by_key(menus, key).is_some_and(|m| shown(m).any(|d| d.kind != "menu"))).then(|| line(d.name.clone(), String::new(), menu_icon(key), false, Go::Page(Page::Menu(key.into()))));
        }
        let icon = live::icon(&d.kind, &d.proxy);
        if let Some(l) = light(live, d.id) {
            let on = l.on == Some(true);
            let state = match (l.on, l.level) { (Some(true), Some(v)) if l.dimmable => format!("{v:.0}%"), (Some(true), _) => "On".into(), (Some(false), _) => "Off".into(), _ => String::new() };
            return Some(line(d.name.clone(), state, icon, on, Go::Light(d.id, !on)));
        }
        if d.kind == "camera" { return Some(line(d.name.clone(), String::new(), icon, false, Go::Camera(d.id, d.name.clone()))) }
        let rooms = &live.now.rooms;
        let state = rooms.iter().find_map(|r| {
            if let Some(t) = r.climate.iter().find(|t| t.id == d.id) { return Some(t.reading().map(|v| degrees(v, &t.scale)).unwrap_or_default()) }
            if let Some(f) = r.fans.iter().find(|f| f.id == d.id) { return Some(match f.runs() { Some(0) => "Off".into(), Some(n) => format!("Speed {n}"), None => String::new() }) }
            r.others.iter().find(|o| o.id == d.id).map(|o| o.says().0)
        }).unwrap_or_default();
        Some(line(d.name.clone(), state, icon, false, Go::Controls))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::{Av, Climate, Light, Rooms};
    use std::sync::Arc;

    fn house() -> Live {
        let room = |id: i64, name: &str, floor: &str| Room { id, name: name.into(), floor: Some(floor.into()), ..Room::default() };
        let mut den = room(5, "Den", "Main");
        den.av = Av { selected: Some(9), video: Some(9), audio: Some(9), ..Av::default() };
        den.lights = vec![Light { id: 1, name: "Lamp".into(), on: Some(true), level: Some(40.0), dimmable: true, ..Light::default() }, Light { id: 2, name: "Hall".into(), on: Some(false), ..Light::default() }];
        den.climate = vec![Climate { id: 3, name: "Heating".into(), scale: "F".into(), temperature: Some(70.0), ..Climate::default() }];
        den.others = vec![live::Other { id: 9, name: "Player".into(), ..Default::default() }];
        let mut l = Live::default();
        l.take(&Arc::new(Rooms { rooms: vec![den, room(6, "Bath", "Upper"), Room { hidden: true, ..room(7, "Rack", "Cellar") }], ..Rooms::default() }));
        l
    }
    fn device(id: i64, name: &str, kind: &str) -> Device { Device { id, name: name.into(), kind: kind.into(), ..Device::default() } }
    fn made(key: &str, label: &str, devices: Vec<Device>) -> Menu { Menu { key: key.into(), label: label.into(), visible: devices.iter().filter(|d| !d.hidden).count(), total: devices.len(), devices, ..Menu::default() } }
    fn names(l: &[Line]) -> Vec<&str> { l.iter().map(|l| l.name.as_str()).collect() }

    #[test]
    fn the_start_lists_only_the_menus_that_show_something() {
        let live = house();
        let s = Sources { watch: vec![Source { id: 9, name: "Player".into(), ..Source::default() }], listen: vec![Source { id: 8, hidden: true, ..Source::default() }], ..Sources::default() };
        let menus = Reply { menus: vec![
            made("comfort", "Comfort", vec![device(3, "Heating", "thermostat")]),
            made("lights", "Lights", vec![device(1, "Lamp", "light"), device(2, "Hall", "light")]),
            made("security", "Security", vec![device(4_294_966_301, "Cameras", "menu"), device(4_294_966_302, "Locks & Sensors", "menu")]),
            made("shades", "Shades", vec![Device { hidden: true, ..device(4, "Blind", "shade") }]),
            made("cameras", "Cameras", vec![]),
        ], ..Reply::default() };
        let all = start(false, live.room(5), &live, Some(&s), Some(&menus));
        // Listen, Shades and Security have nothing that shows, also not behind their own entries.
        assert_eq!(names(&all), ["Change Rooms", "Watch", "Lighting", "Comfort"]);
        assert_eq!((all[1].state.as_str(), all[2].state.as_str()), ("Player", "1 on"));
        assert_eq!(names(&start(true, live.room(5), &live, None, None)), ["Location", "Watch", "Listen"], "nothing is read yet");
        assert_eq!(names(&start(false, None, &live, None, None)), ["Change Rooms"]);
        let l = menu("lights", &live, Some(&menus));
        assert_eq!((l[0].state.as_str(), &l[0].go, l[1].state.as_str(), &l[1].go), ("40%", &Go::Light(1, false), "Off", &Go::Light(2, true)));
        let t = menu("comfort", &live, Some(&menus));
        assert_eq!((t[0].state.as_str(), &t[0].go), ("70°F", &Go::Controls));
    }
    #[test]
    fn a_menu_leads_to_the_one_behind_its_own_entry() {
        let live = house();
        let menus = Reply { menus: vec![made("security", "Security", vec![device(1, "Cameras", "menu"), device(2, "Weather", "menu")]), made("cameras", "Cameras", vec![device(12, "Porch", "camera")])], ..Reply::default() };
        let l = menu("security", &live, Some(&menus));
        assert_eq!(names(&l), ["Cameras"]);
        assert_eq!(l[0].go, Go::Page(Page::Menu("cameras".into())));
        assert_eq!(menu("cameras", &live, Some(&menus))[0].go, Go::Camera(12, "Porch".into()));
        assert_eq!(Page::Menu("cameras".into()).up(true, 1), Page::Menu("security".into()));
    }
    #[test]
    fn the_sr260_goes_by_floor_when_there_is_more_than_one() {
        let live = house();
        assert_eq!(names(&places(&live, Some(5))), ["Main", "Upper"], "a floor of hidden rooms is left out");
        assert_eq!(names(&rooms(&live, Some("Upper"), Some(5))), ["Bath"]);
        assert_eq!(names(&rooms(&live, None, Some(7))), ["Den", "Bath", "Rack"], "the room it works is always there");
        assert_eq!(Page::Rooms(Some("Upper".into())).up(true, 2), Page::Floors);
        assert_eq!(Page::Rooms(None).up(false, 2), Page::Home);
    }
    #[test]
    fn what_changes_the_house_is_told_apart() { assert!(Go::Watch(1).acts() && Go::Light(1, true).acts() && !Go::Controls.acts() && !Go::Page(Page::Home).acts()) }
}
