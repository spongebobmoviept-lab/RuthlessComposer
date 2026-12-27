//! View > Find Anything (Ctrl+K): every command, page, room, device and agent by name, and by the words Composer and
//! others use for them. And Help > Coming from Composer, made from the same table.
/// Where a page of Control4 opens.
const ON_THE_WEB: &str = "Control4's page, in your browser";
use crate::composer_words::{To, WORDS, lead_to};
use c4_area_agents::words as agent_words;
use crate::houses::House;
use crate::{Goal, Parts, Tone, Window, button_with};
use area::{Cx, Msg, Value, json};
use egui::{Align2, Context, CornerRadius, Id, Key, Modal, Modifiers, Sense, Ui, pos2, vec2};
use kit::theme::{body, small};
use kit::{Icon, colors, controls, dialog, sizes};

/// What else people call a page or a command. The command search finds them by it, after the names.
const ALSO: &[(&str, &str)] = &[
    ("plan", "proposal quote estimate blueprint drawing new project build write ai"), ("system", "tree rooms devices properties project add"),
    ("connections", "wiring map cables bind binding bindings bound unbind wire hdmi identify network ip address serial ir relay video audio"), ("media", "music movies radio tv channels playlists library fm am station stations lineup audio only cover art channel logo volume"),
    ("navigator", "virtual remote touch screen phone app t3 t4 neeo halo room control"), ("agents", "scenes lighting scheduler timers macros announcements push email variables wakeup"),
    ("script", "events actions if else while then macro automation"), ("find", "search replace where used"), ("tools", "toolbox diagnostics system manager zigbee lua report"),
    ("drivers", "library c4i c4z online database import workshop update"), ("net", "ip scanner lan ping port camera onvif wifi wi-fi speed ssh telnet dns poe"),
    ("ovrc", "customers customer locations location cloud remote site restart reboot power cycle outlet outlets wattbox register registering registration unregister controller notifications offline down snap one oversee rename delete address phone email settings"), ("ovrc.account_services", "register registration registering controller ovrc dealer"), ("ovrc.this_house", "customer location cloud site unregister move controller account"), ("ovrc.takeover", "take over takeover other dealer change dealer new owner homeowner pending accept transfer account"), ("ovrc.new_customer", "new job customer location address create account register controller hand over owner invitation homeowner fresh box"),
    ("docs", "manuals documentation pdf spec sheets help how to instructions"),
    ("net.devices", "scanner lan who is there mac address"), ("net.cameras", "nvr recorder rtsp video"), ("net.ping", "traceroute latency uptime nslookup"), ("net.wifi", "channel zigbee signal ssid"),
    ("net.terminal", "putty console com rs232 rs-232 shell"), ("net.speed", "bandwidth iperf throughput internet"),
    ("tools.system", "reboot restart controller version services status manager"), ("tools.update", "update os version firmware upgrade"), ("tools.memory", "ram leak slow cpu"), ("tools.zigbee", "mesh lqi weak signal offline battery channel"),
    ("tools.events", "log watch monitor what happens"), ("tools.lua", "output debug print driver log"), ("tools.detective", "scripts programming where used search"), ("tools.all_connections", "cables wires bindings unconnected"),
    ("tools.programming", "scripts where used events"), ("tools.maintenance", "reboot restart debug logs zigbee intercom navigator director toolbox"), ("tools.toolbox", "c4 toolbox patches health inspector factory restore"), ("tools.reach", "troubleshooter internet port ports reachability support zip"), ("tools.setup", "time date clock ntp ip address static dhcp dns gateway snapshot"),
    ("tools.check", "errors mistakes problems validate missing"), ("tools.backup", "save copy c4p project download export load open restore cloud"),
    ("tools.compare", "difference diff changes"), ("tools.report", "print pdf text handover list"), ("tools.report_engraving", "export engraving order"), ("tools.console", "soap api call raw"),
    ("shell.connect", "open controller customer site local system director ip address switch change job host"), ("shell.settings", "options preferences"), ("shell.appearance", "dark light black colour skin design"),
    ("shell.ai", "mcp claude prompt assistant"), ("shell.account", "login sign in password dealer"), ("shell.sign_ins", "login sign in password account accounts github ovrc claude"), ("app.back", "previous page return"), ("app.forward", "next page"), ("shell.log", "debug errors console live log"), ("shell.demo", "privacy names screenshot"),
    ("shell.shortcuts", "keys hotkeys"), ("shell.backup", "backup save copy project download"), ("shell.backup_as", "backup save as copy file c4p"),
    ("shell.look_only", "read only readonly allow changes protect lock write safe mark lift"), ("app.history", "undo history list steps back redo"), ("shell.disconnect", "close project from director leave"), ("app.refresh", "reload read everything again update"), ("shell.remote", "account 4sight away customer internet"), ("shell.discover", "refresh find scan sddp local search"), ("shell.offline", "virtual new project design"), ("shell.load", "open restore import c4p"), ("app.debug", "frame times slow performance"), ("shell.debug", "debug mode frame times slow"), ("shell.coming", "composer words where is translate help"), ("tools.logs", "live events debug output"),
    ("shell.about", "version build"), ("shell.reset_layout", "composer panes columns"),
    ("field", "report issue bug feedback updates version"), ("field.report", "issue bug feedback composer"), ("field.reports", "issues bugs feedback sent"), ("field.updates", "update version new release composer"),

    ("plan.papers", "papers reports documents pdf print as built engraving report"), ("plan.guide", "customer client manual"), ("plan.save", "export save as composer c4p"), ("plan.text", "text json raw"), ("plan.todo", "open points missing problems"), ("plan.rack", "elevation draw"),
    ("plan.add.scene", "new lighting scene"), ("plan.add.script", "new programming when event schedule timer macro variable"), ("plan.load", "push upload commission put on the controller"), ("plan.change", "ask ai edit"), ("plan.new", "new project without a controller virtual"), ("plan.source", "proposal original quote"), ("plan.hints", "help tips"),
    ("agents.new_event", "schedule timer sunset sunrise"),
    ("system.refresh", "refresh update reload tree"), ("system.expand", "expand all open tree"), ("system.rooms", "collapse close tree"), ("system.devices", "collapse close tree"), ("system.info", "information properties details about"),
    ("system.pane", "items pane add drivers locations discovered my drivers"), ("system.remove", "delete remove take out"), ("system.driver", "update driver version newer"), ("system.replace", "swap exchange change model"), ("system.find", "find search tree"),
    ("system.move_to", "drag room"), ("system.apply", "copy settings same"),
    ("drivers.manage", "update driver drivers agents version versions refresh outdated exclude built-in local controller online project"), ("drivers.import", "update driver c4z c4i file load install import"), ("drivers.find", "search driver items database certified add device"),
    ("drivers.discovered", "sddp available devices new network"), ("drivers.workshop", "edit driver lua code driverworks create"), ("drivers.shelf", "library catalog download all drivers offline"), ("drivers.bench", "make driver ai spotify own"), ("drivers.folders", "driver path location my drivers library"), ("drivers.auto_update", "automatic updates agent schedule"),
    ("connections.show_devices", "bindings bound unbind wire hdmi"), ("connections.show_network", "identify sddp zigbee zwave z-wave mac address join learn swap"), ("connections.show_rooms", "end-point endpoint room volume"), ("connections.identify", "address sddp learn"),
    ("script.run", "run now test try execute"), ("script.replace", "swap replace find text"), ("script.versions", "history earlier versions before restore changes"), ("script.lines", "chart flow drawing lines"), ("script.event", "enable disable event"),
    ("actions.add", "condition command add to script"), ("actions.variable", "boolean number string"), ("find.search", "search text programming"), ("find.uses", "where used needs uses"), ("find.swap", "swap replace copy programming scripts others"), ("find.history", "history earlier versions script changes restore"), ("find.lists", "lists unused variables timers macros scenes schedules agent items"), ("find.problems", "check errors broken mistakes validate"),
];
fn also(key: &str) -> &'static str { ALSO.iter().find(|a| a.0 == key).map_or("", |a| a.1) }


struct Item { id: i64, name: String, room: String, kind: String }
#[derive(Default)]
pub struct Palette { find: String, at: usize, items: Vec<Item>, made: usize, /** How many lines the last frame showed. */ lines: usize, /** The jobs of this item are shown. */ of: Option<(i64, String, bool)>, /** The cursor stands behind the last letter. */ end: bool, /** Nothing has all the words; shown is what has one of them. */ part: bool }
#[derive(Clone)]
enum Hit { Command(&'static str), Page(&'static str), Item(i64), Agent(i64), /** A page of Control4, in the browser. */ Web(&'static str), /** Only told. */ Answer, Find, /** Show the item on this page, then run this command. */ Job(&'static str, i64, &'static str), /** Find in Project > Where Used, with this item. */ Uses(i64), /** A part of a page, see [`To::Tab`]. */ Tab(&'static str, &'static str, &'static str), /** Connect to a system of the list. */ System(Box<Goal>), /** A house in OvrC. */ House(Box<House>) }
struct Row { score: i32, hit: Hit, icon: Icon, title: String, more: String, off: Option<String> }

/// How well a name fits what was typed: every word must be in it, a word start counts more.
fn fits(text: &str, words: &[String]) -> Option<i32> {
    let low = text.to_lowercase();
    words.iter().map(|w| low.match_indices(w.as_str()).map(|(i, _)| if i == 0 { 3 } else if !low.as_bytes()[i - 1].is_ascii_alphanumeric() { 2 } else { 1 }).max()).sum()
}
/// The same with the other words of a page or command. They count less than any word of its own name; only its other
/// word typed in full comes before a name that has it somewhere inside.
fn found(text: &str, more: &str, words: &[String]) -> Option<i32> {
    let n = words.len().max(1) as i32;
    let plain = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    // The very name, however it is written: "backup" is "Back Up".
    if !words.is_empty() && plain(text) == plain(&words.concat()) { return Some(60 * n) }
    if let Some(s) = fits(text, words) { return Some(s * 10 + 15 * n) }
    let has = |w: &String, whole: bool| more.split(' ').any(|a| if whole { a == w } else { a.starts_with(w.as_str()) });
    let all = |whole: bool| words.iter().all(|w| has(w, whole) || fits(text, std::slice::from_ref(w)).is_some());
    if all(true) { Some(28 * n) } else { all(false).then_some(10 * n) }
}
/// An agent by its name, else by the words of its page, with the word that led there. The name counts more.
fn agent(name: &str, driver: &str, words: &[String]) -> Option<(i32, String)> {
    let n = words.len().max(1) as i32;
    if let Some(s) = found(name, "", words) { return Some((s, String::new())) }
    let why = agent_words::reason(driver, &words.join(" "))?;
    // A word typed in full comes before a word that only begins like it.
    let whole = words.iter().all(|w| why.to_lowercase().split(' ').any(|t| t == w));
    Some((if whole { 28 * n } else { 10 * n }, why))
}
/// All other words for a command or page.
fn more_words(id: &str) -> String { let mut s = also(id).to_string(); for w in lead_to(id) { s += " "; s += &w.to_lowercase() } s }
/// Composer's word that led to a line with another name: `Composer: Bindings`. Empty when its own name was typed.
fn because(id: &str, title: &str, words: &[String]) -> String {
    if words.is_empty() || fits(title, words).is_some() { return String::new() }
    lead_to(id).find(|w| fits(w, words).is_some()).map_or(String::new(), |w| format!("Composer: {w}"))
}
/// The messages that open a part of a page. The tabs that only the project has go to the project first, whatever is
/// selected.
fn open_tab(cx: &mut Cx, page: &'static str, what: &'static str, tab: &str) -> [Msg; 2] {
    let of = if ["information", "lighting", "networks"].contains(&tab) { cx.read("system", "tree", json!({})).value.and_then(|v| v["project"]["id"].as_i64()) } else { None };
    [Msg::Show(page), Msg::Other { to: page, what, data: match of { Some(id) => json!({ "id": id, "tab": tab }), None => json!(tab) } }]
}
/// What can be done with an item without going to its page first.
fn jobs(id: i64, device: bool) -> Vec<Row> {
    let all: [(bool, &str, Icon, Hit, &str); 6] = [
        (true, "Properties", Icon::Settings, Hit::Item(id), "System Design"),
        (device, "Connections", Icon::AreaConnections, Hit::Job("connections", id, ""), "Connections"),
        (true, "Where Used", Icon::AreaFind, Hit::Uses(id), "Find in Project"),
        (true, "Rename...", Icon::Rename, Hit::Job("system", id, "system.rename"), "F2"),
        (device, "Identify...", Icon::Target, Hit::Job("system", id, "system.identify"), "Connections"),
        (device, "Replace Device...", Icon::Compare, Hit::Job("system", id, "system.replace"), "System Design"),
    ];
    all.into_iter().filter(|j| j.0).map(|(_, title, icon, hit, more)| Row { score: 0, hit, icon, title: title.into(), more: more.into(), off: None }).collect()
}

impl Parts {
    /// Everything that fits what is typed, best first.
    fn hits(&mut self, cx: &mut Cx) -> Vec<Row> {
        let find = self.palette.find.clone();
        let words: Vec<String> = find.to_lowercase().split_whitespace().map(str::to_string).collect();
        let there = cx.ops.is_connected();
        let mut hits = self.with_all(&words, cx);
        // Nothing has all the words: what has one of them, a few of each, instead of an empty window.
        self.palette.part = hits.is_empty() && words.len() > 1;
        if self.palette.part {
            for w in words.iter().filter(|w| w.len() > 2) { let mut some = self.with_all(std::slice::from_ref(w), cx); some.truncate(6); hits.append(&mut some) }
            let mut seen = std::collections::HashSet::new();
            hits.retain(|h| seen.insert((h.title.clone(), h.more.clone())));
            hits.sort_by_key(|h| std::cmp::Reverse(h.score));
            self.palette.part = !hits.is_empty();
        }
        if there && !words.is_empty() && cx.shared.pages.iter().any(|p| p.key == "find") { hits.push(Row { score: 0, hit: Hit::Find, icon: Icon::Search, title: format!("Search scripts and names for \"{}\"", find.trim()), more: "Find in Project".into(), off: None }) }
        hits
    }
    /// Everything that has all these words.
    fn with_all(&mut self, words: &[String], cx: &mut Cx) -> Vec<Row> {
        let there = cx.ops.is_connected();
        let mut hits: Vec<Row> = vec![];
        let all = Self::everything(cx);
        let ctx = cx.ctx;
        let mut rest = vec![];
        // Identify stands on two pages and opens the same window: the one of the open page, else the one of Connections.
        let two = if all.iter().any(|(k, page)| k.id == "system.identify" && page.is_empty()) { "connections.identify" } else { "system.identify" };
        for (k, page) in all {
            if k.id == two { continue }
            // What another page can do is a long list: only for who types.
            // The systems are found below, all of them and not only the last eight.
            if !words.is_empty() && crate::RECENT.contains(&k.id) { continue }
            if k.id == "shell.palette" || !page.is_empty() && words.is_empty() || words.is_empty() && k.off.is_some() { continue }
            let menu = k.menu.split('/').next().unwrap_or("");
            let keys = k.shortcut.as_ref().map(|s| kit::menu::keys(ctx, s)).unwrap_or_default();
            let why = because(k.id, &k.title, words);
            let more = if page.is_empty() { [why.as_str(), menu, &keys].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("   ") } else { page.clone() };
            let row = |score| Row { score, hit: Hit::Command(k.id), icon: k.icon, title: k.title.clone(), more: more.clone(), off: k.off.clone() };
            // Of other pages, what cannot run now stands behind everything else.
            let last = if !page.is_empty() && k.off.is_some() { -1000 } else { 0 };
            if let Some(s) = found(&k.title, &more_words(k.id), words) { hits.push(row(s + last + if page.is_empty() { 4 } else { 2 })) }
            // The start of a menu's name: all its lines, after what has the word in its name.
            else if let [w] = words && w.len() >= 3 && menu.to_lowercase().starts_with(w.as_str()) { rest.push(row(last - 100)) }
        }
        hits.extend(rest);
        for g in cx.shared.pages.iter().filter(|g| there || g.alone) { if let Some(s) = found(&g.name, &more_words(g.key), words) { hits.push(Row { score: s + 5, hit: Hit::Page(g.key), icon: g.icon, title: g.name.clone(), more: [because(g.key, &g.name, words), "View".into()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("   "), off: None }) } }
        if there && !words.is_empty() { for (w, _, to) in WORDS { if let To::Tab(page, what, tab, place) = to && let Some(s) = found(w, "", words) { hits.push(Row { score: s + 4, hit: Hit::Tab(page, what, tab), icon: cx.shared.pages.iter().find(|p| p.key == *page).map_or(Icon::Jump, |p| p.icon), title: w.to_string(), more: place.to_string(), off: None }) } } }
        if !words.is_empty() { for (w, _, to) in WORDS { if let To::Web(to) = to && let Some(s) = found(w, "", words) { hits.push(Row { score: s + 3, hit: Hit::Web(to), icon: Icon::Help, title: w.to_string(), more: ON_THE_WEB.into(), off: None }) } } }
        if !words.is_empty() { for (w, _, to) in WORDS { if let To::Say(t) = to && let Some(s) = found(w, "", words) { hits.push(Row { score: s, hit: Hit::Answer, icon: Icon::Info, title: w.to_string(), more: t.to_string(), off: None }) } } }
        // Every system of the list and every house in OvrC: Enter opens it.
        if !words.is_empty() {
            let status = cx.ops.status();
            let houses = self.houses(cx);
            let (systems, remote, link) = { let d = self.desk.get(); (d.keep.systems.clone(), d.keep.remote.clone(), d.link.as_ref().map(|l| l.id.clone())) };
            for s in &systems { if let Some(n) = found(if s.name.is_empty() { &s.host } else { &s.name }, &format!("{} system connect", s.host), words) {
                let off = self.is_open(&status, s).then(|| "It is open already".to_string());
                hits.push(Row { score: n + 1, hit: Hit::System(Box::new(Goal::to(s))), icon: Icon::Controller, title: format!("Connect to {}", if s.name.is_empty() { &s.host } else { &s.name }), more: s.host.clone(), off })
            } }
            for r in &remote { if let Some(n) = found(if r.name.is_empty() { &r.id } else { &r.name }, &format!("{} system connect remote", r.id.to_lowercase()), words) {
                let off = (there && link.as_deref() == Some(&r.id)).then(|| "It is open already".to_string());
                hits.push(Row { score: n + 1, hit: Hit::System(Box::new(Goal { remote: true, host: r.id.clone(), name: r.name.clone(), ..Default::default() })), icon: Icon::Cloud, title: format!("Connect to {}", if r.name.is_empty() { &r.id } else { &r.name }), more: "Remote".into(), off })
            } }
            for h in houses.iter() { if let Some(n) = found(&h.called(), &format!("{} ovrc customer", h.address.to_lowercase()), words) { hits.push(Row { score: n, hit: Hit::House(Box::new(h.clone())), icon: Icon::Site, title: h.called(), more: if h.address.is_empty() { "OvrC".into() } else { format!("{}   OvrC", h.address) }, off: None }) } }
        }
        if there && !words.is_empty() {
            for i in &self.palette.items { if let Some(s) = found(&i.name, "", words) { hits.push(Row { score: s, hit: Hit::Item(i.id), icon: Icon::Jump, title: i.name.clone(), more: i.room.clone(), off: None }) } }
            if let Some(v) = cx.read("agents", "list", json!({})).value { for a in v["agents"].as_array().into_iter().flatten().filter(|a| a["system"] != true) {
                if let (Some(id), Some(name)) = (a["id"].as_i64(), a["name"].as_str()) && let Some((s, why)) = agent(name, a["driver"].as_str().unwrap_or(name), words) { hits.push(Row { score: s + 3, hit: Hit::Agent(id), icon: Icon::AreaAgents, title: name.into(), more: if why.is_empty() { "Agent".into() } else { format!("{why}   Agent") }, off: None }) }
            } }
        }
        hits.sort_by_key(|h| std::cmp::Reverse(h.score));
        hits.truncate(60);
        hits
    }
    pub(crate) fn palette_ui(&mut self, ctx: &Context, cx: &mut Cx) {
        let (c, z) = (colors(), sizes());
        let there = cx.ops.is_connected();
        if there && let Some(v) = cx.read("system", "tree", json!({})).value && self.palette.made != std::sync::Arc::as_ptr(&v) as usize {
            fn walk(v: &Value, room: &str, out: &mut Vec<Item>) {
                match v {
                    Value::Array(a) => for v in a { walk(v, room, out) },
                    Value::Object(o) => {
                        let text = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("");
                        let name = text("name");
                        if let Some(id) = o.get("id").and_then(Value::as_i64) && !name.is_empty() { out.push(Item { id, name: name.into(), room: room.into(), kind: text("kind").into() }) }
                        for (k, v) in o { if v.is_array() || k == "tree" { walk(v, if name.is_empty() { room } else { name }, out) } }
                    }
                    _ => {}
                }
            }
            self.palette.made = std::sync::Arc::as_ptr(&v) as usize;
            self.palette.items.clear();
            walk(&v, "", &mut self.palette.items);
        }
        // The jobs of one item, or everything that fits.
        let hits = match &self.palette.of { Some((id, _, device)) => jobs(*id, *device), None => self.hits(cx) };
        let p = &mut self.palette;
        // The list got longer by an answer that came in (the agents): the window grows one frame later, so ask for that
        // frame. Without it the last line stayed cut off until the pointer moved (seen: "backup" without File > Back Up).
        if p.lines != hits.len() { p.lines = hits.len(); ctx.request_repaint() }
        let key = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let (up, down, enter) = (key(Key::ArrowUp), key(Key::ArrowDown), ctx.input(|i| i.key_pressed(Key::Enter)));
        if down { p.at = (p.at + 1).min(hits.len().saturating_sub(1)) }
        if up { p.at = p.at.saturating_sub(1) }
        p.at = p.at.min(hits.len().saturating_sub(1));
        // Into the jobs of the item, and back. Left and right go on working in the text until its end.
        if p.of.is_some() { if key(Key::ArrowLeft) || key(Key::Escape) { p.of = None; p.at = 0; ctx.request_repaint(); return } }
        else if let Some(Row { hit: Hit::Item(id), title, .. }) = hits.get(p.at) && (key(Key::Tab) || p.end && key(Key::ArrowRight)) {
            let device = p.items.iter().find(|i| i.id == *id).is_some_and(|i| !["project", "site", "building", "floor", "room"].contains(&i.kind.as_str()));
            p.of = Some((*id, title.clone(), device));
            p.at = 0;
            ctx.request_repaint();
            return;
        }
        let mut take = enter.then_some(p.at);
        let mut coming = false;
        let r = Modal::new(Id::unique("palette")).area(Modal::default_area(Id::unique("palette")).anchor(Align2::CENTER_TOP, vec2(0.0, 90.0))).backdrop_color(c.shade)
            .frame(egui::Frame::new().fill(c.raised).stroke(egui::Stroke::new(1.0, c.line_strong)).corner_radius(CornerRadius::same(10)).inner_margin(10.0)).show(ctx, |ui| {
            ui.set_width(600.0);
            if let Some((_, name, _)) = &p.of { ui.label(egui::RichText::new(name).font(kit::theme::title()).color(c.strong)); }
            else {
                let f = controls::field(ui, &mut p.find, "Type a command, a view, a room or a device", 0.0);
                f.request_focus();
                if f.changed() { p.at = 0 }
                let n = p.find.chars().count();
                p.end = n > 0 && egui::text_edit::TextEditState::load(ui.ctx(), f.id).and_then(|s| s.cursor.char_range()).is_some_and(|r| r.primary.index.0 == n && r.secondary.index.0 == n);
            }
            ui.add_space(4.0);
            let real = hits.iter().any(|h| !matches!(h.hit, Hit::Find));
            if !real { controls::hint(ui, if there { "Nothing found. Try one word, or the name of a device." } else { "Nothing found. Rooms, devices and most commands can be searched once you are connected." }); }
            else if p.part && p.of.is_none() { controls::hint(ui, "Nothing has all these words. These have one of them."); }
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (i, h) in hits.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), z.row + 4.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, h.off.is_none(), &h.title));
                    if i == p.at { ui.painter().rect_filled(r, CornerRadius::same(5), c.select); if up || down { resp.scroll_to_me(None) } } else if resp.hovered() { ui.painter().rect_filled(r, CornerRadius::same(5), c.hover); }
                    let ink = if i == p.at { c.select_text } else if h.off.is_some() { c.faint } else { c.text };
                    h.icon.paint(ui.painter(), pos2(r.left() + 16.0, r.center().y), z.icon, if h.off.is_some() { c.faint } else { h.icon.hue() });
                    let right = one_line(ui, h.off.as_deref().unwrap_or(&h.more), small(), if i == p.at { c.select_text } else { c.muted }, r.width() * 0.62);
                    let left = one_line(ui, &h.title, body(), ink, r.width() - right.size().x - 60.0);
                    ui.painter().galley(pos2(r.left() + 34.0, r.center().y - left.size().y / 2.0), left, ink);
                    ui.painter().galley(pos2(r.right() - 10.0 - right.size().x, r.center().y - right.size().y / 2.0), right, c.muted);
                    if resp.clicked() { take = Some(i) }
                    if let Some(why) = &h.off { resp.on_hover_text(why); }
                }
            });
            ui.add_space(4.0);
            // The line has room for a part of it: the whole reason or answer stands here.
            let whole = hits.get(p.at).and_then(|h| h.off.as_deref().or(matches!(h.hit, Hit::Answer).then_some(h.more.as_str())));
            match hits.get(p.at).map(|h| &h.hit) {
                _ if whole.is_some() => { ui.add(egui::Label::new(egui::RichText::new(whole.unwrap_or("")).font(small()).color(c.text)).wrap()); }
                _ if p.of.is_some() => { controls::hint(ui, "Left arrow goes back."); }
                Some(Hit::Item(_)) => { controls::hint(ui, &kit::keys::named("Enter opens it. Right arrow shows what can be done with it.")); }
                _ => ui.horizontal(|ui| { controls::hint(ui, "Composer's words work too."); coming = controls::link(ui, "Coming from Composer").clicked(); }).inner,
            }
        });
        if r.should_close() { self.window = None }
        if coming { self.window = Some(Window::Coming); return }
        let Some(h) = take.and_then(|i| hits.into_iter().nth(i)) else { return };
        self.window = None;
        self.palette.of = None;
        match h.hit {
            Hit::Command(id) => cx.publish(Msg::Run(id.into())),
            Hit::Page(k) => cx.publish(Msg::Show(k)),
            Hit::Item(id) => cx.publish(Msg::OpenItem { area: "system", id }),
            Hit::Agent(id) => cx.publish(Msg::OpenItem { area: "agents", id }),
            Hit::Find => cx.publish(Msg::Find(self.palette.find.trim().into())),
            Hit::Uses(id) => { cx.publish(Msg::Other { to: "find", what: "uses", data: json!({ "device": id }) }); cx.publish(Msg::Show("find")) }
            Hit::Job(area, id, run) => { cx.publish(Msg::OpenItem { area, id }); if !run.is_empty() { cx.publish(Msg::Run(run.into())) } }
            Hit::Tab(page, what, tab) => for m in open_tab(cx, page, what, tab) { cx.publish(m) },
            Hit::Web(to) => cx.ctx.open_url(egui::OpenUrl::new_tab(to)),
            Hit::Answer => {}
            Hit::System(g) => self.connect(*g, cx),
            Hit::House(h) => self.show_house(&h, cx),
        }
    }
    /// Help > Coming from Composer: Composer's word, what it is called here, and a button that goes there.
    pub(crate) fn coming_ui(&mut self, ctx: &Context, cx: &mut Cx) {
        let all = Self::everything(cx);
        let there = cx.ops.is_connected();
        let (mut close, mut go, mut more) = (false, vec![], false);
        let z = sizes();
        let height = (ctx.content_rect().height() - 240.0).clamp(160.0, 560.0);
        let open = dialog::show(ctx, "Coming from Composer", 640.0, |ui| {
            controls::hint(ui, &kit::keys::named("Where the things of Composer's menus and views are here. Every one of these words also works in Find Anything (Ctrl+K)."));
            let field = controls::search(ui, &mut self.coming, "Find a word of Composer", 0.0);
            if ui.memory(|m| m.focused().is_none()) { field.request_focus(); }
            let words: Vec<String> = self.coming.to_lowercase().split_whitespace().map(str::to_string).collect();
            egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let mut menu = "";
                let mut shown = 0;
                // By menu, in the order the menus come up in the table.
                let mut order: Vec<&str> = vec![];
                for w in WORDS { if !order.contains(&w.1) { order.push(w.1) } }
                let mut lines: Vec<_> = WORDS.iter().enumerate().collect();
                lines.sort_by_key(|(_, w)| order.iter().position(|o| *o == w.1));
                for (n, (word, at, to)) in lines {
                    let (here, msg) = match to {
                        To::Say(t) => (t.to_string(), None),
                        To::Web(_) => (ON_THE_WEB.to_string(), None),
                        To::Tab(page, what, tab, place) => (place.to_string(), there.then(|| open_tab(cx, page, what, tab).to_vec())),
                        To::Page(k) => (cx.shared.pages.iter().find(|p| p.key == *k).map_or(String::new(), |p| p.name.clone()), (there || cx.shared.pages.iter().any(|p| p.key == *k && p.alone)).then(|| vec![Msg::Show(k)])),
                        To::Run(id) => match all.iter().find(|c| c.0.id == *id) {
                            Some((c, page)) => { let menu = if *id == "tools.check" { "File" } else if page.is_empty() { c.menu.split('/').next().unwrap_or("") } else { page }; (if menu.is_empty() { c.title.clone() } else { format!("{menu} > {}", c.title) }, c.off.is_none().then(|| vec![Msg::Run(id.to_string())])) }
                            None => ("Opens after you connect".into(), None),
                        },
                    };
                    if !words.is_empty() && fits(&format!("{word} {here}"), &words).is_none() { continue }
                    shown += 1;
                    if menu != *at { menu = at; controls::heading(ui, at) }
                    ui.push_id(n, |ui| ui.horizontal(|ui| {
                        ui.set_min_height(z.control);
                        ui.allocate_ui_with_layout(vec2(220.0, z.control), egui::Layout::left_to_right(egui::Align::Center), |ui| { ui.set_min_width(220.0); ui.add(egui::Label::new(egui::RichText::new(*word).color(colors().muted)).truncate()) });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let To::Web(to) = to { if button_with(ui, Icon::None, "Go", Tone::Quiet, true, "").on_hover_text(*to).clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(*to)) } } else if !matches!(to, To::Say(_)) && button_with(ui, Icon::None, "Go", Tone::Quiet, msg.is_some(), "Not possible right now").clicked() { go = msg.unwrap_or_default() }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(&here).truncate()));
                        });
                    }));
                }
                if shown == 0 {
                    controls::hint(ui, "No word of Composer's menus has this in it. Find Anything knows more: pages, commands, rooms, devices and agents.");
                    if button_with(ui, Icon::Search, &format!("Look for \"{}\" everywhere", self.coming.trim()), Tone::Normal, true, "").clicked() { more = true }
                }
            });
        }, |ui| close = button_with(ui, Icon::None, "Close", Tone::Primary, true, "").clicked());
        if close || !open || !go.is_empty() { self.window = None }
        if more { self.palette = Palette { find: self.coming.trim().into(), ..Default::default() }; self.window = Some(Window::Palette) }
        for m in go { cx.publish(m) }
    }
}
fn one_line(ui: &Ui, text: &str, font: egui::FontId, ink: egui::Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut j = egui::text::LayoutJob::simple_singleline(text.into(), font, ink);
    j.wrap = egui::text::TextWrapping::truncate_at_width(width.max(40.0));
    ui.painter().layout_job(j)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn w(s: &str) -> Vec<String> { s.split(' ').map(str::to_string).collect() }
    #[test]
    fn another_name_says_why_it_is_there() {
        assert_eq!(because("connections", "Connections", &w("bindings")), "Composer: Bindings");
        assert_eq!(because("connections", "Connections", &w("connections")), "");
    }
    #[test]
    fn words_find_a_line() {
        assert!(fits("Back Up", &w("back")) > fits("Feedback", &w("back")));
        assert_eq!(fits("Back Up", &w("back x")), None);
        // The best place counts: "net" is inside "cabinet", and a word of its own.
        assert_eq!(fits("Cabinet Network", &w("net")), Some(2));
        // Other words find it as well, after the names.
        assert!(found("Network", also("net"), &w("onvif")).is_some() && found("Network", also("net"), &w("network scan")).is_some() && found("Network", also("net"), &w("network pizza")).is_none());
        assert_eq!(found("Connections", also("connections"), &w("ring")), None, "only from the start of a word");
        for (title, id, typed) in [("Look Only (nothing can be changed)", "shell.look_only", "allow changes"), ("Look Only (nothing can be changed)", "shell.look_only", "read only"), ("Undo History...", "app.history", "undo history"), ("Update Manager", "tools.update", "firmware"), ("Composer Logs", "shell.log", "live log")] {
            assert!(found(title, &more_words(id), &w(typed)).is_some(), "{typed} does not find {title}");
        }
    }
    #[test]
    fn an_agent_is_found_by_the_words_of_its_page() {
        let l = "control4_agent_adv_lighting.c4i";
        assert_eq!(agent("Advanced Lighting", l, &w("brightness rate")).map(|x| x.1).as_deref(), Some("Brightness Rate"));
        assert_eq!(agent("Scheduler", "control4_agent_scheduler.c4i", &w("sunset")).map(|x| x.1).as_deref(), Some("sunset"));
        assert_eq!(agent("Scheduler", "control4_agent_scheduler.c4i", &w("pizza")), None);
        // A hit in a name comes before a hit in other words.
        assert!(agent("Advanced Lighting", l, &w("lighting")).unwrap().0 > agent("Movies", l, &w("lighting")).unwrap().0);
    }
    #[test]
    fn the_line_with_the_name_comes_first() {
        let first = |typed: &str, lines: &[(&str, &str)]| { let s = |l: &(&str, &str)| found(l.0, &more_words(l.1), &w(typed)).unwrap_or(-1) + 4; let mut v = lines.to_vec(); v.sort_by_key(|l| std::cmp::Reverse(s(l))); v[0].0.to_string() };
        assert_eq!(first("zigbee", &[("Tools", "tools"), ("Zigbee Health", "tools.zigbee"), ("Wi-Fi", "net.wifi")]), "Zigbee Health");
        assert_eq!(first("identify", &[("Connections", "connections"), ("Identify...", "connections.identify")]), "Identify...");
        assert_eq!(first("backup", &[("Load Project...", "shell.load"), ("Backup and Restore", "tools.backup"), ("Back Up", "shell.backup"), ("Back Up As...", "shell.backup_as")]), "Back Up");
        assert_eq!(first("load project", &[("Backup and Restore", "tools.backup"), ("Load Project...", "shell.load")]), "Load Project...");
    }
    #[test]
    fn a_device_has_more_jobs_than_a_room() {
        let names = |d| jobs(7, d).into_iter().map(|r| r.title).collect::<Vec<_>>();
        assert_eq!(names(false), ["Properties", "Where Used", "Rename..."]);
        assert!(names(true).contains(&"Replace Device...".to_string()) && names(true).contains(&"Identify...".to_string()));
    }
}
