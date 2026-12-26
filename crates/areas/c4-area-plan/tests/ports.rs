//! Ports and outlets with made-up houses, the way the screen, the papers and an AI get them: from `look`.
use c4_area_plan::{example::Here, ports::{self, Gear, Kind, Ports, Socket, Waiting}, racks}; 
use c4_ctx::{json, Value};
use std::path::Path;

fn look(plan: &Value) -> Value { c4_area_plan::shown(plan, &Here::of_folder(Path::new("/nowhere")), Path::new("/")) }
fn ports(plan: &Value) -> Ports { serde_json::from_value(look(plan)["ports"].clone()).unwrap() }
fn gear<'a>(p: &'a Ports, name: &str) -> &'a Gear { p.gear.iter().find(|g| g.name == name || g.full == name).unwrap_or_else(|| panic!("no {name}")) }
fn on<'a>(p: &'a Ports, name: &str, socket: &str) -> &'a Socket { let g = gear(p, name); g.sockets.iter().find(|s| s.name == socket).unwrap_or_else(|| panic!("{name} has no {socket}: {:?}", g.sockets.iter().map(|s| &s.name).collect::<Vec<_>>())) }
fn waits<'a>(p: &'a Ports, full: &str, kind: &str) -> Option<&'a Waiting> { p.waiting.iter().find(|w| w.full == full && w.kind == kind) }
/// What is wrong, then `?` and what is only worth a look.
fn wrong(p: &Ports) -> Vec<String> { p.problems.iter().map(|x| format!("{}{}", if x.soft { "?" } else { "" }, x.text)).collect() }
fn d(full: &str, kind: &str, more: Value) -> Value {
    let (room, name) = full.split_once('/').unwrap();
    let mut d = json!({ "name": name, "room": room, "driver": "none", "kind": kind });
    for (k, v) in more.as_object().unwrap() { d[k] = v.clone() }
    d
}
fn net(from: &str, to: &str) -> Value { json!({ "from": from, "to": to, "kind": "network" }) }
fn cord(from: &str, to: &str) -> Value { json!({ "from": from, "to": to, "kind": "power", "note": "x" }) }
fn house(devices: Vec<Value>, cables: Vec<Value>) -> Value {
    json!({ "house": "Lake House", "floors": [{ "name": "Main", "rooms": ["Rack", "Kitchen", "Office", "Den", "Garage", "Basement"] }], "devices": devices, "cables": cables })
}
/// A rack with everything, and nothing plugged in.
fn gears() -> Vec<Value> {
    vec![d("Rack/Router", "router", json!({ "ports": ["WAN", "LAN 1", "LAN 2", "LAN 3", "LAN 4"] })), d("Rack/Switch", "network switch", json!({ "ports": 24, "poe": true })), d("Rack/Patch Panel", "patch panel", json!({ "ports": 24 })), d("Rack/WattBox", "power", json!({ "outlets": 12 })), d("Office/Access Point", "access point", json!({})), d("Kitchen/TV", "tv", json!({})), d("Garage/Garage Switch", "network switch", json!({ "ports": 8, "poe": false }))]
}
/// The example of PLAN-FORMAT.md as it stands there, in a house with a TV.
fn example() -> Value {
    let text = c4_area_plan::FORMAT.split("## Ports and outlets").nth(1).unwrap().split("```json").nth(1).unwrap().split("```").next().unwrap();
    let v: Value = serde_json::from_str(&format!("{{{text}}}")).unwrap();
    let mut p = house(v["devices"].as_array().unwrap().clone(), v["cables"].as_array().unwrap().clone());
    p["devices"].as_array_mut().unwrap().insert(0, d("Den/TV", "tv", json!({ "key": "TV1" })));
    p["devices"].as_array_mut().unwrap().push(d("Kitchen/TV", "tv", json!({})));
    p
}

#[test]
fn the_example_of_the_format() {
    let plan = example();
    let l = look(&plan);
    let p = ports(&plan);
    assert!(p.problems.iter().all(|x| x.soft), "{:?}", wrong(&p));
    let says = |g: &str, s: &str| on(&p, g, s).says.clone();
    assert_eq!([says("Switch", "Port 8"), says("Switch", "Port 1"), says("Switch", "Port 5"), says("WattBox", "Outlet 3")], ["Kitchen TV, through Patch Panel 12", "LAN 2 of Router", "Port 2 of Office Access Point", "Router"]);
    assert_eq!([says("Patch Panel", "Port 12 in"), says("Patch Panel", "Port 12 out"), says("Router", "LAN 2")], ["Port 8 of Switch", "Kitchen TV", "Port 1 of Switch"]);
    // The labels at both ends: what is at the very end, and where it comes from.
    let labels = |g: &str, s: &str| { let s = on(&p, g, s); [s.text.clone(), s.label_there.clone()] };
    assert_eq!(labels("Switch", "Port 8"), ["TV2 Kitchen", "SW1-8"]);
    assert_eq!(labels("Patch Panel", "Port 12 out"), ["TV2 Kitchen", "PP1-12"]);
    assert_eq!(labels("Patch Panel", "Port 12 in"), ["SW1-8", "TV2 Kitchen"]);
    assert_eq!(labels("Switch", "Port 5"), ["AP1 Office", "SW1-5"]);
    assert_eq!(labels("WattBox", "Outlet 3"), ["RT1 Router", "PW1-3"]);
    let five = on(&p, "Switch", "Port 5");
    assert_eq!((five.label.as_str(), five.typed, five.typed_there), ("Office ceiling", true, false));
    // The next thing, and the one at the very end.
    let eight = on(&p, "Switch", "Port 8");
    assert_eq!((eight.to.full.as_str(), eight.to.end.as_str(), eight.far.full.as_str(), eight.far.end.as_str(), &eight.via[..]), ("Rack/Patch Panel", "Port 12", "Kitchen/TV", "Network port", &["Patch Panel 12".to_string()][..]));
    // A panel: 24 ports, and two sockets for each.
    let g = gear(&p, "Patch Panel");
    assert_eq!((g.ports, g.free_ports, g.sockets.len(), g.number.as_str(), g.role.as_str(), g.gives_poe.as_str(), g.outlets), (24, 23, 48, "PP1", "patch panel", "no", 0));
    assert_eq!((g.sockets[22].name.as_str(), g.sockets[22].way.as_str(), g.sockets[23].name.as_str(), g.sockets[23].way.as_str(), g.sockets[23].write.as_str()), ("Port 12 in", "in", "Port 12 out", "out", "12"));
    assert_eq!(p.gear.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Router", "Switch", "Patch Panel", "WattBox", "Access Point"]);
    // The rest of what look tells.
    let device = |full: &str| l["floors"][0]["rooms"].as_array().unwrap().iter().flat_map(|r| r["devices"].as_array().unwrap()).find(|d| d["full"] == full).unwrap().clone();
    assert_eq!(device("Kitchen/TV")["plugged"], json!({ "network": "Port 8 of Switch, through Patch Panel 12", "power": "" }));
    assert_eq!(device("Rack/Router")["plugged"]["power"], json!("Outlet 3 of WattBox"));
    assert_eq!(device("Rack/Patch Panel")["plugged"], json!({ "network": "", "power": "" }));
    assert_eq!(device("Office/Access Point")["plugged"]["network"], json!("Port 5 of Switch"));
    let ends: Vec<(String, bool, String)> = device("Rack/Patch Panel")["ends"].as_array().unwrap().iter().skip(22).take(2).map(|e| (e["name"].as_str().unwrap().into(), e["gives"] == true, e["write"].as_str().unwrap().into())).collect();
    assert_eq!(ends, [("Port 12 in".to_string(), false, "12".to_string()), ("Port 12 out".to_string(), true, "12".to_string())]);
    assert_eq!(device("Rack/Patch Panel")["ends"].as_array().unwrap().len(), 48);
    let line = |i: usize| l["joined"].as_array().unwrap().iter().find(|j| j["cable"] == json!(i)).unwrap().clone();
    assert_eq!((&line(3)["into"], &line(3)["says"]), (&json!("Port 12 in"), &json!(["Kitchen TV, through Patch Panel 12", "Port 8 of Switch"])));
    assert_eq!((&line(4)["out"], &line(4)["says"]), (&json!("Port 12 out"), &json!(["Kitchen TV", "Port 8 of Switch, through Patch Panel 12"])));
    assert_eq!(p.papers, ["NETWORK", "POWER"]);
}

#[test]
fn a_cable_through_a_panel_may_be_written_either_way() {
    let runs = |cables: Vec<Value>, more: Vec<Value>| { let mut g = gears(); g.extend(more); ports(&house(g, cables)) };
    let turned = |v: &Value| net(v["to"].as_str().unwrap(), v["from"].as_str().unwrap());
    let (a, b) = (net("Rack/Switch:8", "Rack/Patch Panel:12"), net("Rack/Patch Panel:12", "Kitchen/TV"));
    for v in [vec![a.clone(), b.clone()], vec![turned(&a), b.clone()], vec![a.clone(), turned(&b)], vec![turned(&b), turned(&a)]] {
        let p = runs(v.clone(), vec![]);
        assert_eq!((on(&p, "Switch", "Port 8").says.as_str(), on(&p, "Patch Panel", "Port 12 in").to.full.as_str(), on(&p, "Patch Panel", "Port 12 out").to.full.as_str()), ("Kitchen TV, through Patch Panel 12", "Rack/Switch", "Kitchen/TV"), "{v:?}");
        assert!(wrong(&p).is_empty(), "{:?}", wrong(&p));
    }
    // A second switch behind it: the one that is written behind the panel, else the later one.
    for v in [vec![net("Switch:3", "Patch Panel:4"), net("Patch Panel:4", "Garage Switch:8")], vec![net("Patch Panel:4", "Garage Switch:8"), net("Switch:3", "Patch Panel:4")], vec![net("Switch:3", "Patch Panel:4"), net("Garage Switch:8", "Patch Panel:4")]] {
        let p = runs(v, vec![]);
        assert_eq!((on(&p, "Switch", "Port 3").says.as_str(), on(&p, "Switch", "Port 3").text.as_str(), on(&p, "Garage Switch", "Port 8").says.as_str()), ("Port 8 of Garage Switch, through Patch Panel 4", "SW2-8", "Port 3 of Switch, through Patch Panel 4"));
        assert_eq!((on(&p, "Garage Switch", "Port 8").from, wrong(&p).len()), (false, 0));
    }
    // The modem stands in the basement and comes up through the panel, however it is written.
    let modem = || vec![d("Basement/Modem", "modem", json!({}))];
    let (a, b) = (net("Modem", "Patch Panel:1"), net("Patch Panel:1", "Router:WAN"));
    for v in [vec![a.clone(), b.clone()], vec![turned(&b), a.clone()], vec![turned(&b), turned(&a)]] {
        let p = runs(v, modem());
        assert_eq!((on(&p, "Router", "WAN").says.as_str(), on(&p, "Router", "WAN").from, on(&p, "Router", "WAN").text.as_str()), ("LAN of Modem, through Patch Panel 1", false, "PP1-1"));
        assert_eq!(on(&p, "Modem", "LAN").says, "WAN of Router, through Patch Panel 1");
        assert!(wrong(&p).is_empty() && waits(&p, "Rack/Router", "NETWORK").is_none());
    }
    // Two panels one after the other, each cable either way.
    let more = || vec![d("Garage/Garage Panel", "patch panel", json!({ "model": "CAT6 12 Port" }))];
    let all = [net("Switch:9", "Patch Panel:2"), net("Patch Panel:2", "Garage Panel:7"), net("Garage Panel:7", "Den/Player")];
    for n in 0..8 {
        let v: Vec<Value> = all.iter().enumerate().map(|(i, c)| if n >> i & 1 == 1 { turned(c) } else { c.clone() }).collect();
        for v in [v.clone(), v.into_iter().rev().collect()] {
            let mut m = more();
            m.push(d("Den/Player", "media player", json!({})));
            let p = runs(v, m);
            let s = on(&p, "Switch", "Port 9");
            assert_eq!((s.says.as_str(), s.via.len(), s.far.full.as_str(), s.text.as_str(), s.label_there.as_str()), ("Den Player, through Patch Panel 2 and Garage Panel 7", 2, "Den/Player", "AV1 Player", "SW1-9"), "{n}");
            assert_eq!((on(&p, "Garage Panel", "Port 7 in").text.as_str(), gear(&p, "Garage Panel").ports, wrong(&p).len()), ("PP1-2", 12, 0));
        }
    }
    // One side of a port by its own name.
    let p = runs(vec![net("Patch Panel:Port 5 in", "Switch:2"), net("Patch Panel:Port 5 out", "TV")], vec![]);
    assert_eq!(on(&p, "Switch", "Port 2").says, "Kitchen TV, through Patch Panel 5");
    // Without a port: the first one with nothing on either side.
    let p = runs(vec![net("Patch Panel", "TV"), net("Switch:1", "Patch Panel:1")], vec![]);
    assert_eq!((on(&p, "Patch Panel", "Port 2 out").to.full.as_str(), on(&p, "Switch", "Port 1").says.as_str()), ("Kitchen/TV", "Patch Panel 1, with nothing behind it yet"));
    assert_eq!(on(&p, "Switch", "Port 1").text, "PP1-1");
}

#[test]
fn what_is_wrong_in_plain_sentences() {
    let says = |cables: Vec<Value>| wrong(&ports(&house(gears(), cables)));
    assert_eq!(says(vec![net("Switch:30", "TV")]), ["Kitchen TV is on port 30 of Switch, and it has only 24"]);
    assert_eq!(says(vec![net("Router:LAN 9", "Switch:24")]), ["Router has no port \"LAN 9\" for port 24 of Switch. It has WAN, LAN 1, LAN 2, LAN 3, LAN 4"]);
    assert_eq!(says(vec![net("Patch Panel:40", "TV")]), ["Kitchen TV is on port 40 of Patch Panel, and it has only 24"]);
    assert_eq!(says(vec![net("Switch:5", "Office/Access Point"), net("Switch:5", "TV")]), ["Port 5 of Switch has two cables: Office Access Point and Kitchen TV. Move one of them"]);
    assert_eq!(says(vec![json!({ "from": "WattBox:1", "to": "WattBox", "kind": "power" })]), ["WattBox is plugged into itself. It gets no power that way"]);
    assert_eq!(says(vec![json!({ "from": "WattBox:3", "to": "Router", "kind": "power" })]), ["?Outlet 3 feeds Router. Switched off from far away, nobody could switch it on again. Write a note on it"]);
    assert_eq!(says(vec![net("Switch:1", "Patch Panel:12"), net("Patch Panel:12", "TV"), net("Patch Panel:12", "Office/Access Point")])[0], "Port 12 of Patch Panel has two cables that go out: Kitchen TV and Office Access Point. Move one of them");
    assert_eq!(says(vec![net("Patch Panel:12", "TV"), net("Switch:1", "Patch Panel:12"), net("Router:LAN 1", "Patch Panel:12")]), ["Port 12 of Patch Panel has two cables that come in: Port 1 of Switch and LAN 1 of Router. Move one of them"]);
    assert_eq!(says(vec![net("Switch:5", "Patch Panel:12"), net("Patch Panel:12", "Switch:6")]), ["Port 5 and port 6 of Switch are joined through Patch Panel 12. That is a loop, and it can stop the whole network"]);
    assert_eq!(says(vec![net("Switch:5", "Switch:6")]), ["Both ends of this cable are on Switch. That is a loop, and it can stop the whole network"]);
    // Power over the cable is asked of the port where it begins.
    let through = |p: &str| vec![net(p, "Patch Panel:9"), net("Patch Panel:9", "Office/Access Point")];
    assert_eq!(says(through("Switch:2")), Vec::<String>::new());
    assert_eq!(says(through("Garage Switch:2")), ["Office Access Point gets no power: port 2 of Garage Switch does not give any. Use a port with PoE, or an outlet"]);
    assert_eq!(says(through("Router:LAN 3")), ["?Nobody knows yet whether LAN 3 of Router gives power. Office Access Point needs it"]);
    // A panel port that nothing feeds is no mistake.
    assert_eq!(says(vec![net("Patch Panel:9", "Office/Access Point")]), Vec::<String>::new());
    // Panels that only go to each other: it is said once, and it ends.
    let mut g = gears();
    g.push(d("Garage/Garage Panel", "patch panel", json!({})));
    let v = wrong(&ports(&house(g, vec![net("Patch Panel:1", "Garage Panel:1"), net("Garage Panel:1", "Patch Panel:1")])));
    assert!(v.len() == 1 && v[0].ends_with("go round in a ring, and nothing feeds them"), "{v:?}");
    // Every form that is wrong, and nothing of it keeps a project from being made.
    let mut p = house(gears(), vec![json!({ "from": "Switch:1", "to": "TV", "kind": "network", "label": 5 })]);
    p["devices"][1]["ports"] = json!(500);
    p["devices"][0]["ports"] = json!(["WAN", "wan"]);
    p["devices"][2]["labels"] = json!({ "30": "x" });
    p["devices"][2]["outlets"] = json!(4);
    let l = look(&p);
    let v = wrong(&ports(&p));
    for t in ["Rack/Switch: \"ports\" is a number up to 128, or a list of names", "Rack/Router: \"ports\" has \"wan\" twice", "Rack/Patch Panel: \"labels\" has a port 30, and it has 24", "Rack/Patch Panel: a patch panel has no \"outlets\"", "The cable Switch:1 and TV: \"label\" is a text, or two"] { assert!(v.iter().any(|x| x == t), "{t}: {v:#?}") }
    assert_eq!((&l["ok"], &l["problems"]), (&json!(true), &json!([])));
    // The label of a panel port stands for both of its sides.
    let mut p = house(gears(), vec![]);
    p["devices"][2]["labels"] = json!({ "7": "Gate" });
    let p = ports(&p);
    assert_eq!((on(&p, "Patch Panel", "Port 7 in").label.as_str(), on(&p, "Patch Panel", "Port 7 out").label.as_str(), wrong(&p).len()), ("Gate", "Gate", 0));
}

#[test]
fn what_is_a_patch_panel() {
    let role = |v: Value| c4_area_plan::ports::role(&v);
    assert_eq!(role(json!({ "name": "Rack Panel", "kind": "patch panel", "icon": "network" })), "patch panel");
    assert_eq!(role(json!({ "name": "Patch Panel", "kind": "", "icon": "device" })), "patch panel");
    assert_eq!(role(json!({ "name": "Patch Panel Light", "kind": "light", "icon": "light" })), "");
    let count = |model: &str| gear(&ports(&house(vec![d("Rack/Panel", "patch panel", json!({ "model": model }))], vec![])), "Panel").clone();
    assert_eq!([count("CAT6-48").ports, count("CAT 6 12 port").ports, count("").ports], [48, 12, 24]);
    assert!(count("CAT6-48").guess_ports);
    // It waits for nothing, and it is a number of its own: PP.
    let p = ports(&house(gears(), vec![]));
    assert!(p.waiting.iter().all(|w| w.full != "Rack/Patch Panel"));
    assert_eq!(gear(&p, "Patch Panel").number, "PP1");
    // A switch that is N2 on printed papers stays N2.
    let mut h = house(gears(), vec![net("Switch:5", "Office/Access Point")]);
    h["devices"][1]["key"] = json!("N2");
    assert_eq!(on(&ports(&h), "Switch", "Port 5").label_there, "N2-5");
}

#[test]
fn what_restarts_with_an_outlet() {
    let list = |devices: Vec<Value>, cables: Vec<Value>| { let mut g = gears(); g.extend(devices); on(&ports(&house(g, cables)), "WattBox", "Outlet 1").restarts.clone() };
    let ap = |of: &str| net(of, "Office/Access Point");
    assert_eq!(list(vec![], vec![cord("WattBox:1", "Kitchen/TV")]), ["Kitchen/TV"]);
    // The switch, and the access point that has its power from it, also behind a panel. The TV has a plug of its own.
    assert_eq!(list(vec![], vec![cord("WattBox:1", "Switch"), ap("Switch:5"), net("Switch:6", "TV")]), ["Rack/Switch", "Office/Access Point"]);
    assert_eq!(list(vec![], vec![cord("WattBox:1", "Switch"), net("Switch:5", "Patch Panel:3"), ap("Patch Panel:3")]), ["Rack/Switch", "Office/Access Point"]);
    assert_eq!(list(vec![], vec![cord("WattBox:1", "Switch"), cord("WattBox:2", "Office/Access Point"), ap("Switch:5")]), ["Rack/Switch"]);
    // A power strip hands it on. A battery does not: what hangs on it keeps running.
    let more = |kind: &str| vec![d("Rack/Extra", kind, json!({ "outlets": 4 })), d("Rack/Player", "media player", json!({}))];
    let cables = || vec![cord("WattBox:1", "Extra"), cord("Extra:1", "Switch"), cord("Extra:2", "Player"), ap("Switch:5")];
    assert_eq!(list(more("power strip"), cables()), ["Rack/Extra", "Rack/Switch", "Office/Access Point", "Rack/Player"]);
    assert_eq!(list(more("battery"), cables()), ["Rack/Extra"]);
    // A ring ends.
    assert_eq!(list(more("power strip"), vec![cord("WattBox:1", "Extra"), cord("Extra:1", "WattBox")]), ["Rack/Extra", "Rack/WattBox"]);
    // Only on an outlet that has something.
    let p = ports(&house(gears(), vec![cord("WattBox:1", "Switch")]));
    assert!(on(&p, "WattBox", "Outlet 2").restarts.is_empty() && p.gear.iter().flat_map(|g| &g.sockets).filter(|s| s.kind == "NETWORK").all(|s| s.restarts.is_empty()));
}

fn fill(plan: &mut Value, what: Option<Kind>) -> ports::Filled { let now = ports(plan); ports::fill(plan, &now, what) }
fn did(f: &ports::Filled) -> Vec<String> { f.plugged.iter().map(|p| format!("{} > {}", p.from, p.to)).collect() }

#[test]
fn filling_goes_through_the_panel() {
    let mut g = gears();
    g.extend([d("Rack/Modem", "modem", json!({})), d("Rack/Controller", "controller", json!({ "model": "CORE 5" })), d("Den/TV", "tv", json!({}))]);
    // The TV of the den is on the panel already.
    let mut plan = house(g, vec![net("Patch Panel:3", "Den/TV")]);
    let before = ports(&plan);
    let w = waits(&before, "Den/TV", "NETWORK").unwrap();
    assert_eq!((w.panel.as_str(), w.panel_says.as_str(), w.rest), ("Rack/Patch Panel:3", "Patch Panel 3", false));
    assert_eq!(look(&plan)["floors"][0]["rooms"][3]["devices"][0]["plugged"]["network"], json!("Patch Panel 3, which nothing feeds yet"));
    let f = fill(&mut plan, None);
    assert_eq!(did(&f)[..10], [
        "Rack/Modem:LAN > Rack/Router:WAN", "Rack/Router:LAN 1 > Rack/Switch:24",
        // The switch in the garage stands in another room.
        "Rack/Switch:1 > Rack/Patch Panel:1", "Rack/Patch Panel:1 > Garage/Garage Switch:8",
        "Rack/Switch:2 > Rack/Patch Panel:3",
        "Rack/Switch:3 > Rack/Patch Panel:2", "Rack/Patch Panel:2 > Office/Access Point",
        "Rack/Switch:4 > Rack/WattBox", "Rack/Switch:5 > Rack/Controller", "Rack/Switch:6 > Rack/Patch Panel:4",
    ], "{f:#?}");
    // A patch cord says nothing, so that they can be counted: but a missing one is what plugs its device in.
    assert_eq!([2, 3, 4, 5].map(|i| f.plugged[i].says.as_str()), ["", "Garage Switch on port 1 of Switch, through Patch Panel 1", "Den TV on port 2 of Switch, through Patch Panel 3", ""]);
    let after = ports(&plan);
    // The labels it tells are those that are there afterwards.
    for p in &f.plugged { let s = after.gear.iter().flat_map(|g| g.sockets.iter().map(move |s| (g, s))).find(|(g, s)| s.from && (p.from == format!("{}:{}", g.full, s.write) || p.from == g.full && s.write.is_empty())).unwrap().1; assert_eq!([&s.text, &s.label_there], [&p.labels[0], &p.labels[1]], "{p:?}") }
    assert!(after.problems.iter().all(|p| p.soft), "{:?}", wrong(&after));
    assert!(!after.waiting.iter().any(|w| !w.rest), "{:?}", after.waiting);
    assert!(did(&f).iter().all(|c| !(c.contains("WattBox") && c.contains("Patch Panel"))));
    let old = plan.clone();
    assert_eq!((fill(&mut plan, None).plugged.len(), plan == old), (0, true));
    // A panel that is full: straight there, and it is said once.
    let mut g = gears();
    g.push(d("Den/TV", "tv", json!({})));
    g[2]["ports"] = json!(1);
    let mut plan = house(g, vec![]);
    let f = fill(&mut plan, Some(Kind::Network));
    assert!(did(&f).contains(&"Rack/Switch:2 > Office/Access Point".to_string()), "{:?}", did(&f));
    assert!(f.notes.contains(&"Patch Panel has no free port: Office Access Point, Kitchen TV and Den TV go straight to Switch".to_string()), "{:?}", f.notes);
    // The same room needs no panel, and a labelled port stays free.
    let mut g = gears();
    g[2]["labels"] = json!({ "1": "Gate" });
    let mut plan = house(g, vec![]);
    assert!(did(&fill(&mut plan, None)).contains(&"Rack/Switch:1 > Rack/Patch Panel:2".to_string()));
    // A receiver that belongs to the den and stands in the rack is beside the switch.
    let mut g = gears();
    g.push(d("Den/Receiver", "receiver", json!({})));
    let mut plan = house(g, vec![]);
    plan["racks"] = json!([{ "room": "Rack", "gear": [{ "at": 9, "device": "Rack/Switch" }, { "at": 1, "device": "Den/Receiver" }] }]);
    assert!(did(&fill(&mut plan, None)).iter().any(|c| c.starts_with("Rack/Switch:") && c.ends_with(" > Den/Receiver")));
    // The modem comes up through the panel, and only the last piece is missing.
    let mut g = gears();
    g.push(d("Basement/Modem", "modem", json!({})));
    let mut plan = house(g, vec![net("Modem", "Patch Panel:20")]);
    let f = fill(&mut plan, None);
    assert_eq!((did(&f)[0].as_str(), f.plugged[0].labels.clone()), ("Rack/Patch Panel:20 > Rack/Router:WAN", vec!["RT1-WAN".to_string(), "PP1-20".into()]));
}

#[test]
fn a_drawn_panel_gets_its_ports() {
    let mut plan = house(gears(), vec![]);
    plan["racks"] = json!([{ "name": "Main", "room": "rack", "spaces": 12, "gear": [{ "at": 12, "is": "patch panel" }, { "at": 9, "is": "power", "name": "Service Strip", "back": true }, { "at": 5, "is": "battery", "size": 3 }, { "at": 1, "is": "shelf" }] }]);
    assert_eq!(racks::with_ports(&mut plan, 0, 0).as_deref(), Some("Rack/Patch Panel 2"));
    assert_eq!(racks::with_ports(&mut plan, 0, 1).as_deref(), Some("Rack/Service Strip"));
    assert_eq!(racks::with_ports(&mut plan, 0, 2).as_deref(), Some("Rack/Battery Backup"));
    let was = plan.clone();
    // A shelf has none, one that is a device already is done, and nothing is there.
    assert!(racks::with_ports(&mut plan, 0, 3).is_none() && racks::with_ports(&mut plan, 0, 0).is_none() && racks::with_ports(&mut plan, 0, 9).is_none() && racks::with_ports(&mut plan, 4, 0).is_none());
    assert_eq!(plan, was);
    assert_eq!(plan["racks"][0]["gear"], json!([{ "at": 12, "device": "Rack/Patch Panel 2" }, { "at": 9, "back": true, "device": "Rack/Service Strip" }, { "at": 5, "size": 3, "device": "Rack/Battery Backup" }, { "at": 1, "is": "shelf" }]));
    let l = look(&plan);
    assert_eq!((&l["racks"][0]["gear"][0]["kind"], &l["racks"][0]["gear"][1]["kind"], &l["racks"][0]["gear"][2]["kind"], &l["ok"]), (&json!("patch panel"), &json!("power"), &json!("battery"), &json!(true)));
    let p = ports(&plan);
    assert_eq!((gear(&p, "Patch Panel 2").ports, gear(&p, "Service Strip").outlets, gear(&p, "Battery Backup").role.as_str()), (24, 8, "power"));
    // A rack without a room: where the gear is.
    let mut plan = house(gears(), vec![]);
    plan["racks"] = json!([{ "gear": [{ "at": 1, "is": "patch panel" }] }]);
    assert_eq!(racks::with_ports(&mut plan, 0, 0).as_deref(), Some("Rack/Patch Panel 2"));
    // Ports written on a part: where they belong.
    let bad = racks::wrong(&json!({ "racks": [{ "name": "Main", "gear": [{ "at": 1, "is": "patch panel", "ports": 24 }, { "at": 2, "is": "battery", "outlets": 4 }, { "at": 3, "is": "shelf", "ports": 2 }] }] }));
    assert_eq!(bad.len(), 3, "{bad:?}");
    assert!(bad[0].ends_with("\"ports\" belongs to a device: write the patch panel under \"devices\" with the kind \"patch panel\", and name it here as \"device\"") && bad[1].contains("the kind \"battery\"") && bad[2].contains("not known there"), "{bad:?}");
}

#[test]
fn the_others_stay_when_one_goes() {
    let d = c4_area_plan::drivers::Drivers::new(|_| None);
    let old = house(gears(), vec![net("Patch Panel", "TV"), net("Patch Panel", "Office/Access Point"), net("Switch", "Patch Panel:2")]);
    let mut new = old.clone();
    new["cables"].as_array_mut().unwrap().remove(0);
    c4_area_plan::steady::steady(&old, &mut new, &d, &c4_area_plan::writer::Stamp::new());
    let p = ports(&new);
    assert_eq!(on(&p, "Patch Panel", "Port 3 out").to.full, "Office/Access Point");
    assert_eq!(on(&p, "Switch", "Port 1").to.end, "Port 2");
}

/// Whoever is renamed, moved or deleted: its cables follow, or go with it.
#[test]
fn a_panel_with_another_name() {
    use c4_area_plan::names::{apply, Do};
    let plan = example();
    let after = |d: Do| ports(&apply(&plan, &d).unwrap().0);
    let p = after(Do::RenameDevice("Rack/Patch Panel".into(), "Wall Panel".into()));
    assert_eq!(on(&p, "Switch", "Port 8").to.end, "Port 12");
    assert_eq!(on(&p, "Switch", "Port 8").far.full, "Kitchen/TV");
    let p = after(Do::MoveDevice("Rack/Patch Panel".into(), "Den".into()));
    assert_eq!((on(&p, "Switch", "Port 8").to.full.as_str(), on(&p, "Switch", "Port 8").says.as_str()), ("Den/Patch Panel", "Kitchen TV, through Patch Panel 12"));
    let p = after(Do::DeleteDevice("Rack/Patch Panel".into()));
    assert!(on(&p, "Switch", "Port 8").free && wrong(&p).iter().all(|x| x.starts_with('?')), "{:?}", wrong(&p));
    let p = after(Do::RenameRoom("Rack".into(), "Closet".into()));
    assert_eq!((on(&p, "Closet/Switch", "Port 1").says.as_str(), on(&p, "WattBox", "Outlet 3").says.as_str()), ("LAN 2 of Router", "Router"));
}

/// What is read in the makers' sheets, and what is a guess until somebody says it is right.
#[test]
fn how_many_there_are() {
    let of = |kind: &str, maker: &str, model: &str| gear(&ports(&house(vec![d("Rack/Thing", kind, json!({ "maker": maker, "model": model })), d("Rack/Box", "power", json!({ "outlets": 2 }))], vec![])), "Thing").clone();
    let names = |g: &Gear, k: &str| g.sockets.iter().filter(|s| s.kind == k).map(|s| s.short.clone()).collect::<Vec<_>>().join(" ");
    for (model, ports) in [("CORE 1", "In Out"), ("C4-CORE3", "In Out"), ("CA-10", "Network 1 Network 2"), ("EA-3", "In Out"), ("C4-EA5", "In 1 2 3 4")] { let g = of("controller", "Control4", model); assert_eq!((names(&g, "NETWORK").as_str(), g.guess_ports), (ports, false), "{model}") }
    let g = of("network switch", "Control4", "C4-DIN-8ESW-E");
    assert_eq!((g.ports, g.guess_ports), (8, false));
    let g = of("network switch", "Araknis", "AN-310-SW-24-POE");
    assert_eq!((g.ports, g.guess_ports, g.gives_poe.as_str(), g.guess_poe), (24, true, "yes", true));
    let g = of("network switch", "", "");
    assert_eq!((g.ports, g.guess_ports, g.gives_poe.as_str()), (8, true, ""));
    assert_eq!(names(&of("router", "Araknis", "AN-310-RT-4L2W"), "NETWORK"), "WAN 1 WAN 2 LAN 1 LAN 2 LAN 3 LAN 4");
    let g = of("power", "WattBox", "WB-800-IPVM-12");
    assert_eq!((g.outlets, g.guess_outlets, g.ports), (12, true, 1));
    // A WattBox belongs on the network, a plain strip does not.
    let p = ports(&house(vec![d("Rack/WattBox", "power", json!({})), d("Rack/Strip", "power strip", json!({})), d("Rack/UPS", "battery", json!({}))], vec![]));
    assert_eq!(["Rack/WattBox", "Rack/Strip", "Rack/UPS"].map(|f| waits(&p, f, "NETWORK").unwrap().rest), [false, true, true]);
    // One port and nothing else is no gear. A light switch and an HDMI switch are no network switches.
    let p = ports(&house(["CORE 5", "CORE lite", "CA-1", "AMS8", "EA-RSP-12D-100"].iter().enumerate().map(|(i, m)| d(&format!("Rack/T{i}"), "other", json!({ "model": m }))).chain([d("Kitchen/Light Switch", "light", json!({})), d("Rack/HDMI Switch", "video switch", json!({})), d("Rack/WattBox", "power", json!({}))]).collect(), vec![]));
    assert_eq!(p.gear.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["WattBox"]);
    assert_eq!(["T0", "T1", "T2"].map(|t| waits(&p, &format!("Rack/{t}"), "NETWORK").map(|w| (w.rest, w.poe.clone())).unwrap()), [(false, "".to_string()), (false, "".into()), (false, "can".into())]);
}

fn papers(plan: &Value) -> (Vec<(String, usize)>, Vec<String>) {
    let l = look(plan);
    let (pdf, pages) = c4_area_plan::papers::draw(&l, "US", "today", &c4_area_plan::papers::Numbers::of(&l));
    if let Ok(p) = std::env::var("PORTS_PDF") { std::fs::write(p, &pdf).unwrap() }
    (pages, c4_area_docs::pdf::words(&c4_area_docs::pdf::load(pdf).unwrap()))
}

#[test]
fn the_pages_for_the_installers() {
    let mut plan = example();
    plan["devices"][3].as_object_mut().unwrap().remove("ports");
    plan["cables"].as_array_mut().unwrap().extend([net("Patch Panel:12", "Den/TV"), cord("WattBox:4", "Switch"), net("Den/TV", "Kitchen/TV")]);
    let (pages, words) = papers(&plan);
    assert_eq!(pages.iter().map(|p| p.0.as_str()).filter(|t| !t.contains("Overview") && !t.contains("Devices")).collect::<Vec<_>>(), ["Network ports", "Power outlets", "Labels", "Cables"]);
    let text = |title: &str| { let i = pages.iter().position(|p| p.0 == title).unwrap(); let end = pages.get(i + 1).map_or(words.len() + 1, |p| p.1); words[pages[i].1 - 1..end - 1].join("\n").split_whitespace().collect::<Vec<_>>().join(" ") };
    let has = |title: &str, all: &[&str]| { let t = text(title); for w in all { assert!(t.contains(w), "{w} is not under {title}: {t}") } };
    has("Network ports", &["SW1 Switch, Rack, Araknis AN-310-SW-24-POE, 26 ports", "through Patch Panel 12", "Spare for the gate", "Office ceiling", "SFP 2", "PP1 Patch Panel, Rack, 24 ports?", "Fed by", "SW1-8", "With a question mark", "Port 12 of Patch Panel has two cables that go out"]);
    has("Power outlets", &["Feeds the network: restart only, never switch off", "Restarts with it: Office Access Point", "PW1 WattBox"]);
    has("Labels", &["On the port or outlet", "TV2 Kitchen", "PP1-12", "PW1-3", "RT1 Router", "Look at this first", "neither of them has a port to give"]);
    has("Cables", &["Port 12"]);
    assert!(!text("Cables").contains("Port 12 in") && !text("Cables").contains("Port 12 out"));
    // Only a guess of ours: no page. Only one kind: no page for the other.
    let titles = |p: &Value| papers(p).0.into_iter().map(|p| p.0).collect::<Vec<_>>();
    let quiet = house(vec![d("Rack/Switch", "network switch", json!({})), d("Rack/WattBox", "power", json!({}))], vec![]);
    assert!(titles(&quiet).iter().all(|t| !["Network ports", "Power outlets", "Labels"].contains(&t.as_str())));
    let one = house(vec![d("Rack/Switch", "network switch", json!({})), d("Rack/WattBox", "power", json!({ "outlets": 2 }))], vec![]);
    let t = titles(&one);
    assert!(t.contains(&"Power outlets".to_string()) && !t.contains(&"Network ports".to_string()) && !t.contains(&"Labels".to_string()), "{t:?}");
    // The client's guide has none of it.
    let l = look(&plan);
    let g = c4_area_plan::guide::draw(&l, "US", "today", &c4_area_plan::papers::Numbers::of(&l), &c4_area_plan::guide::Wish { parts: c4_area_plan::guide::PARTS.iter().map(|p| p.0.to_string()).collect(), from: String::new() });
    let words = c4_area_docs::pdf::words(&c4_area_docs::pdf::load(g.pdf).unwrap()).join(" ");
    assert!(!words.contains("Patch Panel") && !words.contains("WattBox") && !words.contains("Outlet"), "{words}");
}

/// A plan with only these cables, and what is told about them.
fn told(cables: Vec<Value>) -> Ports { ports(&house(gears(), cables)) }

#[test]
fn a_cable_in_the_words_people_have_for_it() {
    for w in ["network", "Ethernet", "cat6", "Cat 6A", "CAT5e cable", "lan", "LAN cable", "RJ-45", "patch cord", "PoE", "power over ethernet", "fiber"] {
        assert_eq!(Kind::said(w), Some(Kind::Network), "{w}");
        let p = told(vec![json!({ "from": "Rack/Switch:1", "to": "Kitchen/TV", "kind": w })]);
        assert_eq!(on(&p, "Switch", "Port 1").says, "Kitchen TV", "{w}");
        assert!(wrong(&p).is_empty(), "{w}: {:?}", wrong(&p));
    }
    for w in ["power", "outlet", "AC", "power cord", "Mains", "120V", "230 V"] {
        if w != "230 V" { assert_eq!(Kind::said(w), Some(Kind::Power), "{w}") }
    }
    let p = told(vec![json!({ "from": "Rack/WattBox:3", "to": "Kitchen/TV", "kind": "AC" })]);
    assert_eq!(on(&p, "WattBox", "Outlet 3").says, "Kitchen TV");
    // What is another kind of cable stays one, and a word that nobody knows is told.
    for w in ["HDMI", "speaker wire", "coax", "cat", "blue", "12V trigger", "hdmi over cat6", ""] { assert!(Kind::said(w).is_none() || w == "cat", "{w}") }
    let p = told(vec![json!({ "from": "Rack/Switch:1", "to": "Kitchen/TV", "kind": "blue wire" })]);
    assert_eq!(wrong(&p), ["The cable Rack/Switch:1 and Kitchen/TV: nobody knows the kind \"blue wire\". Into a port it is \"network\", into an outlet \"power\""]);
    assert_eq!(p.problems[0].full, "Rack/Switch");
    assert!(told(vec![json!({ "from": "Rack/Receiver", "to": "Kitchen/TV", "kind": "blue wire" }), json!({ "from": "Rack/Switch", "to": "Kitchen/TV", "kind": "HDMI" })]).problems.is_empty(), "only at what has ports");
}

#[test]
fn two_numbers_are_not_one() {
    for (port, says) in [("1.5", "1.5"), ("-1", "-1"), ("port 1.5", "1.5"), ("1/2", "1/2"), ("0", "0")] {
        assert_eq!(wrong(&told(vec![net(&format!("Rack/Switch:{port}"), "Kitchen/TV")])), [format!("Switch has no port {says} for Kitchen TV. It has 24")], "{port}");
    }
    assert_eq!(wrong(&told(vec![cord("Rack/WattBox:-1", "Kitchen/TV")]))[0], "WattBox has no outlet -1 for Kitchen TV. It has 12");
    for (port, name) in [("03", "Port 3"), ("port-5", "Port 5"), ("#7", "Port 7"), (" Port 8 ", "Port 8")] { assert_eq!(on(&told(vec![net(&format!("Rack/Switch:{port}"), "Kitchen/TV")]), "Switch", name).says, "Kitchen TV", "{port}"); }
}

#[test]
fn fewer_ports_leave_nobody_out() {
    let small = |mut p: Value| { for d in p["devices"].as_array_mut().unwrap() { if d["name"] == "Switch" || d["name"] == "WattBox" { d["ports"] = json!(1); d["outlets"] = Value::Null; } if d["name"] == "Switch" { d["ports"] = json!(8) } if d["name"] == "WattBox" { d["outlets"] = json!(2) } } p };
    let mut tv = net("Rack/Switch:9", "Kitchen/TV");
    (tv["label"], tv["note"], tv["key"]) = (json!("Wall"), json!("Behind it"), json!("W7"));
    let mut plan = small(house(gears(), vec![tv, net("Rack/Switch:30", "Rack/Patch Panel:4"), net("Rack/Patch Panel:4", "Office/Access Point"), cord("Rack/WattBox:3", "Rack/Router")]));
    let p = ports(&plan);
    let all = wrong(&p);
    for t in ["Kitchen TV is on port 9 of Switch, and it has only 8", "Office Access Point is on port 30 of Switch, and it has only 8", "Router is on outlet 3 of WattBox, and it has only 2"] { assert!(all.iter().any(|x| x == t), "{t}: {all:#?}") }
    // They wait for another place, and say where they were.
    let w = |full: &str, kind: &str| waits(&p, full, kind).unwrap_or_else(|| panic!("{full}"));
    assert_eq!((w("Kitchen/TV", "NETWORK").cable, w("Kitchen/TV", "NETWORK").was.as_str(), w("Kitchen/TV", "NETWORK").rest), (Some(0), "port 9 of Switch", false));
    assert_eq!((w("Office/Access Point", "NETWORK").cable, w("Office/Access Point", "NETWORK").panel.as_str()), (Some(1), "Rack/Patch Panel:4"));
    assert_eq!((w("Rack/Router", "POWER").cable, w("Rack/Router", "POWER").was.as_str()), (Some(3), "outlet 3 of WattBox"));
    // Filled: it is the same cable, with all that was said of it, and there is no second one.
    let f = ports::fill(&mut plan, &p, None);
    let c = &plan["cables"][0];
    assert!(c["from"].as_str().unwrap().starts_with("Rack/Switch:"), "{c}");
    assert_eq!((&c["to"], &c["label"], &c["note"], &c["key"]), (&json!("Kitchen/TV"), &json!("Wall"), &json!("Behind it"), &json!("W7")));
    let to = |d: &str| plan["cables"].as_array().unwrap().iter().filter(|c| c["to"] == d).count();
    assert_eq!([to("Kitchen/TV"), to("Rack/Patch Panel:4"), to("Office/Access Point")], [1, 1, 1], "{:#?} {:?}", plan["cables"], f.left);
    assert_eq!(on(&ports(&plan), "WattBox", "Outlet 1").says, "Router");
    assert!(!wrong(&ports(&plan)).iter().any(|x| x.contains("only")), "{:?}", wrong(&ports(&plan)));
}

#[test]
fn two_cables_say_where_they_are() {
    assert_eq!(wrong(&told(vec![net("Rack/Switch:1", "Kitchen/TV"), net("Rack/Switch:2", "Kitchen/TV")])), ["Network port of TV has two cables: Port 1 of Switch and Port 2 of Switch. Move one of them"]);
    // Between two switches, whichever way they are written, and through a patch panel.
    let hint = "?Switch and Garage Switch have two cables between them, on port 1 and port 2 of Switch. That is a loop, unless they are set up as one link";
    assert_eq!(wrong(&told(vec![net("Rack/Switch:1", "Garage/Garage Switch:1"), net("Garage/Garage Switch:2", "Rack/Switch:2")])).len(), 1);
    assert_eq!(wrong(&told(vec![net("Rack/Switch:1", "Garage/Garage Switch:1"), net("Rack/Switch:2", "Rack/Patch Panel:7"), net("Rack/Patch Panel:7", "Garage/Garage Switch:2")])), [hint]);
    assert!(wrong(&told(vec![net("Rack/Router:LAN 1", "Rack/Switch:24"), net("Rack/Switch:1", "Garage/Garage Switch:8")])).is_empty());
    assert!(wrong(&told(vec![net("Rack/Router:LAN 1", "Rack/Switch:24"), net("Rack/Switch:1", "Rack/Router:WAN")])).is_empty(), "the internet may come over the switch");
}

#[test]
fn the_modem_gets_the_first_outlet() {
    let mut g = gears();
    g.retain(|d| d["name"] != "WattBox");
    g.push(d("Rack/WattBox", "wattbox", json!({ "outlets": 3 })));
    for i in 1..5 { g.push(d(&format!("Rack/Amplifier {i}"), "amplifier", json!({}))) }
    g.push(d("Rack/Modem", "modem", json!({})));
    let mut plan = house(g, vec![]);
    plan["racks"] = json!([{ "name": "Main", "room": "Rack", "spaces": 20, "gear": (1..5).map(|i| json!({ "at": i + 10, "device": format!("Rack/Amplifier {i}") })).chain([json!({ "at": 1, "device": "Rack/WattBox" }), json!({ "at": 3, "device": "Rack/Switch" }), json!({ "at": 2, "device": "Rack/Router" })]).collect::<Vec<_>>() }]);
    let f = fill(&mut plan, Some(Kind::Power));
    let p = ports(&plan);
    let has = ["Outlet 1", "Outlet 2", "Outlet 3"].map(|o| on(&p, "WattBox", o).to.name.clone());
    assert_eq!(has, ["Modem", "Router", "Switch"], "{:?}", f.plugged);
    assert!(f.left.iter().all(|l| l.device.contains("Amplifier") || l.device.contains("Garage")), "{:?}", f.left);
}
