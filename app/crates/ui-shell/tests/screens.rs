//! The shell inside the whole program, worked the way a person does it, without a window.
use area::record::Recording;
use area::{Ops, Value, json};
use composer::App;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use ui_shell::desk::{Access, Shared};

/// A certificate made up for a test, good for so many days: its two files.
fn made_up(name: &str, days: i64) -> (String, String) {
    use openssl::{asn1::Asn1Time, ec::{EcGroup, EcKey}, hash::MessageDigest, nid::Nid, pkey::PKey, x509::{X509, X509NameBuilder}};
    let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("made-up-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let key = PKey::from_ec_key(EcKey::generate(&EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap()).unwrap()).unwrap();
    let mut n = X509NameBuilder::new().unwrap();
    n.append_entry_by_nid(Nid::COMMONNAME, name).unwrap();
    let (n, now) = (n.build(), ui_shell::desk::now());
    let mut b = X509::builder().unwrap();
    b.set_subject_name(&n).unwrap();
    b.set_issuer_name(&n).unwrap();
    b.set_pubkey(&key).unwrap();
    b.set_not_before(&Asn1Time::from_unix(now - 400 * 86_400).unwrap()).unwrap();
    b.set_not_after(&Asn1Time::from_unix(now + days * 86_400 + 60).unwrap()).unwrap();
    b.sign(&key, MessageDigest::sha256()).unwrap();
    let put = |end: &str, t: Vec<u8>| { let p = d.join(format!("{}-{end}.pem", name.replace(' ', "-"))); std::fs::write(&p, t).unwrap(); p.display().to_string() };
    (put("cert", b.build().to_pem().unwrap()), put("key", key.private_key_to_pem_pkcs8().unwrap()))
}
/// It is a copy in the settings folder, of these files.
#[track_caller]
fn kept(is: &str, of: &str) {
    assert!(is.contains("shell-home"), "{is}");
    assert_eq!(std::fs::read(is).unwrap(), std::fs::read(of).unwrap());
}
/// Stands for a page this shell leads to: it keeps what it was told.
#[derive(Clone)]
struct Page(&'static str, std::rc::Rc<std::cell::RefCell<Vec<(&'static str, Value)>>>);
impl area::Area for Page {
    fn key(&self) -> &'static str { self.0 }
    fn name(&self) -> &'static str { if self.0 == "ovrc" { "OvrC" } else { "Network" } }
    fn icon(&self) -> kit::Icon { kit::Icon::Site }
    fn alone(&self) -> bool { true }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut area::Cx) { ui.label("The page of the test"); }
    fn receive(&mut self, m: area::Msg, _: &mut area::Cx) { if let area::Msg::Other { what, data, .. } = m { self.1.borrow_mut().push((what, data)) } }
}
/// OvrC with two houses. One has its controller registered.
fn with_ovrc(r: Recording) -> Recording {
    r.on("ovrc", "status", |_| Ok(json!({ "signed_in": true, "user": "someone@example.com" })))
        .on("ovrc", "customers", |_| Ok(json!({ "at": 1, "customers": [{ "id": "c1", "name": "Miller", "locations": [{ "id": "l1", "name": "Lake Cabin", "address": "1 Shore Rd" }] }, { "id": "c2", "name": "Smith", "locations": [{ "id": "l2", "name": "Harbor House", "address": "2 Pier St" }] }] })))
        .on("ovrc", "account_list", |_| Ok(json!({ "at": 1, "of": 1, "accounts": [{ "name": "Miller", "customer": "c1", "location": { "id": "l1", "name": "Lake Cabin" }, "controller": "control4_ea1_000FFF000000" }] })))
        .on("ovrc", "this_house", |_| Ok(json!({ "project": true, "found": { "customer": "c1", "location": "l1", "device": "d1", "names": { "customer": "Miller", "location": "Lake Cabin" } }, "several": [], "looked": 1, "of": 2, "controller": { "mac": "000FFF000000", "name": "control4_ea1_000FFF000000", "project": "Demo Project" } })))
}
struct World { h: Harness<'static, Option<App>>, desk: Shared }
fn start_world(r: Recording) -> World { start_with(r, vec![]) }
fn start_with(r: Recording, pages: Vec<Page>) -> World {
    // Never look at, or write to, the settings of the person who runs the tests.
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| { let d = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("shell-home"); std::fs::create_dir_all(&d).unwrap(); unsafe { std::env::set_var("COMPOSER_CONFIG", d) } });
    let desk = Shared::default();
    let d = desk.clone();
    let mut r = Some(r);
    let h = Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(move |ui, app: &mut Option<App>| {
        let ctx = ui.ctx().clone();
        app.get_or_insert_with(|| App::new(&ctx, { let mut m = vec![ui_system::module(), ui_shell::module_with(d.clone())]; m.extend(pages.iter().map(|p| area::Module::new().area(p.clone()))); m }, |_| Ops::recorded(r.take().unwrap()), None)).show(ui);
    }, None);
    let mut w = World { h, desk };
    w.settle();
    w
}
fn house() -> Recording { Recording::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui-system/tests/session.json")).unwrap().on("shell", "account_status", |_| Ok(json!({ "ready": true, "remote_ready": true, "why": null, "signed_in": false, "systems": [] }))) }
fn nobody() -> Recording { let mut r = house(); r.status = json!({ "state": "disconnected", "configured": false, "wanted": false }); r }
impl World {
    fn settle(&mut self) { self.h.run_steps(8) }
    fn sees(&self, name: &str) -> bool { self.h.query_all_by_label(name).next().is_some() }
    fn reads(&self, part: &str) -> bool { self.h.query_all_by_label_contains(part).next().is_some() }
    fn uses(&mut self, pair: &(String, String)) { { let mut d = self.desk.get(); (d.keep.cert, d.keep.key) = pair.clone(); } self.settle() }
    fn click(&mut self, name: &str) { if let Some(n) = self.h.query_all_by_label(name).last() { n.scroll_to_me() } self.settle(); self.h.get_all_by_label(name).last().unwrap_or_else(|| panic!("no \"{name}\"")).click(); self.settle() }
    fn hover(&mut self, name: &str) { let at = self.h.get_all_by_label(name).last().unwrap().rect().center(); self.h.hover_at(at); self.settle() }
    fn write(&mut self, field: &str, text: &str) { self.h.get_all_by_label(field).last().unwrap_or_else(|| panic!("no field \"{field}\"")).focus(); self.settle(); self.h.key_press_modifiers(Modifiers::COMMAND, Key::A); self.h.event(egui::Event::Text(text.into())); self.settle() }
    fn key(&mut self, m: Modifiers, k: Key) { self.h.key_press_modifiers(m, k); self.settle() }
    fn command(&mut self, id: &str) { self.h.state_mut().as_mut().unwrap().publish(area::Msg::Run(id.into())); self.settle() }
    fn asked(&mut self, op: &str) -> Vec<Value> { self.h.state_mut().as_mut().unwrap().ops.asked().into_iter().filter(|(_, o, _)| o == op).map(|a| a.2).collect() }
    fn off(&self, name: &str) -> bool { self.h.get_all_by_label(name).last().unwrap().accesskit_node().is_disabled() }
}

/// Letter by letter, as a person types: the cursor stays in its box while the note above it goes.
#[test]
fn a_certificate_path_can_be_typed() {
    let mut w = start_world(nobody());
    w.h.get_all_by_label("/folder/client-cert.pem").last().unwrap().focus();
    w.settle();
    for c in "/tmp/x.pem".chars() { w.h.event(egui::Event::Text(c.to_string())); w.settle() }
    let value = |w: &World, f: &str| w.h.get_all_by_label(f).last().unwrap().accesskit_node().value().unwrap_or_default();
    assert_eq!((value(&w, "/folder/client-cert.pem").as_str(), value(&w, "/folder/client-key.pem").as_str()), ("/tmp/x.pem", ""));
}

#[test]
fn connecting_by_address() {
    let mut w = start_world(nobody().on("shell", "connect", |_| Err(area::AreaError::new(502, "connect", "connection refused"))));
    assert!(w.sees("Connect to a system") && w.off("Connect"));
    w.write("Address of the controller", "192.0.2.44:6000");
    assert!(w.off("Connect to 192.0.2.44:6000"), "no certificate yet");
    assert!(w.reads("Without it no controller answers"), "and the reason is there to read");
    let (cert, key) = made_up("Connect By Address", 800);
    w.write("/folder/client-cert.pem", &cert);
    assert!(w.off("Connect to 192.0.2.44:6000") && w.reads("The key file is still missing"));
    w.write("/folder/client-key.pem", &key);
    assert!(w.reads("Certificate good until ") && !w.sees("Certificate file"), "in order: one quiet line");
    w.click("Connect to 192.0.2.44:6000");
    assert_eq!(w.asked("connect"), [json!({ "host": "192.0.2.44", "port": 6000 })]);
    // What to do stands there in plain words; what the computer said is one pointer away.
    assert!(w.reads("Nothing answers at that address") && w.sees("Try again") && !w.reads("connection refused"));
    let keep = w.desk.get().keep.clone();
    kept(&keep.cert, &cert);
    kept(&keep.key, &key);
}
/// The kept sign-in is looked for as the window opens, not first when somebody opens Remote System.
#[test]
fn a_kept_sign_in_counts_on_the_local_side_without_opening_the_remote_one() {
    use c4_core::cloud::{Cloud, StoredAccount};
    // As the real operation does: what was kept is put on the desk when the status is asked for.
    let desk: std::sync::Arc<std::sync::Mutex<Option<Shared>>> = Default::default();
    let to = desk.clone();
    let mut w = start_world(nobody().on("shell", "account_status", move |_| {
        if let Some(d) = to.lock().unwrap().as_ref() {
            let mut c = Cloud::new("made-up-key");
            c.restore(&StoredAccount { user: "someone@example.com".into(), token: "made-up".into(), expires_at: ui_shell::desk::now() as u64 + 3600, name: None }).unwrap();
            d.get().cloud = Some(c);
        }
        Ok(json!({ "ready": true, "remote_ready": true, "signed_in": true, "user": "someone@example.com", "systems": [] }))
    }));
    assert!(!w.asked("account_status").is_empty(), "asked for with nothing clicked");
    *desk.lock().unwrap() = Some(w.desk.clone());
    w.h.state_mut().as_mut().unwrap().ops.refresh("shell");
    w.settle();
    w.write("Address of the controller", "192.0.2.44");
    assert!(w.reads("It gets one from Control4 with your sign-in when you connect") && !w.sees("Sign in to get it"));
    assert!(!w.off("Connect to 192.0.2.44"), "a certificate comes with the connection");
    assert!(w.sees("someone@example.com") && !w.sees("Dealer Account"), "the status bar names the account");
}
#[test]
fn a_system_of_another_dealer_leads_to_the_tab_ovrc() {
    let mut w = start_world(house());
    w.command("shell.connect");
    assert!(w.sees("Connect to a system"));
    w.click("Another dealer has this system. Take it over...");
    assert!(!w.sees("Connect to a system") && w.asked("connect").is_empty(), "nothing is connected for that");
}
#[test]
fn systems_are_listed_opened_and_taken_out() {
    let mut w = start_world(nobody().on("shell", "connect", |a| Ok(a.clone())));
    w.desk.get().remember("192.0.2.77", 5021, "Lake Cabin", "3.4.2");
    w.uses(&made_up("Listed", 800));
    w.click("Lake Cabin");
    // Typing another address lets go of the row, and the button always names what it opens.
    w.write("Address of the controller", "192.0.2.78");
    assert!(w.sees("Connect to 192.0.2.78") && !w.sees("Connect to Lake Cabin") && w.off("Remove"));
    w.write("Address of the controller", "192.0.2.77");
    w.click("Connect to Lake Cabin");
    assert_eq!(w.asked("connect")[0]["host"], "192.0.2.77");
    w.click("Remove");
    w.click("Cancel");
    assert_eq!(w.desk.get().keep.systems.len(), 1);
    w.click("Remove");
    w.click("Remove");
    assert!(w.desk.get().keep.systems.is_empty());
}
#[test]
fn a_password_is_never_in_an_argument_or_the_log() {
    let mut w = start_world(nobody().on("shell", "account_sign_in", |_| Err(area::AreaError::new(502, "account", "The account name or password was not accepted."))));
    w.uses(&made_up("Signs In", 800));
    w.click("Remote System");
    assert!(w.off("Sign in"));
    w.write("Email of the account", "someone@example.com");
    w.write("Password of the account", "Correct-Horse-9");
    w.click("Sign in");
    assert!(w.reads("not accepted"));
    let calls = w.asked("account_sign_in");
    assert_eq!(calls, [json!({ "user": "someone@example.com", "keep": true })]);
    assert!(!area::log::log().find(&Default::default(), area::log::KEEP).iter().any(|e| e.line().contains("Correct-Horse")));
    let kept = serde_json::to_string(&w.desk.get().keep).unwrap();
    assert!(!kept.contains("Correct-Horse"));
}
#[test]
fn one_sign_in_under_remote_system_gets_the_certificate_too() {
    let mut w = start_world(nobody().on("shell", "account_status", |_| Ok(json!({ "ready": true, "remote_ready": true, "signed_in": false, "systems": [] }))).on("shell", "account_certificate", |_| Err(area::AreaError::new(502, "certificate", "All Composer Pro licenses of this dealer account are in use."))));
    w.click("Sign in to get it");
    assert!(w.off("Sign in") && w.reads("takes one Composer Pro license"));
    w.write("Email of the account", "someone@example.com");
    w.write("Password of the account", "Correct-Horse-7");
    w.click("Sign in");
    assert_eq!(w.asked("account_certificate"), [json!({ "user": "someone@example.com", "keep": true })], "the password is no argument");
    assert!(w.asked("account_sign_in").is_empty(), "one request, not two");
    assert!(w.reads("licenses of this dealer account are in use") && w.off("Sign in"), "why it did not work, and the password is asked for again");
    assert!(!area::log::log().find(&Default::default(), area::log::KEEP).iter().any(|e| e.line().contains("Correct-Horse")));
    // With a certificate the same form only signs in, unless a new one is wanted.
    w.uses(&made_up("Got One", 800));
    assert!(!w.reads("takes one Composer Pro license"));
    w.click("Get a new certificate too");
    assert!(w.reads("takes one Composer Pro license"));
}
#[test]
fn somebody_who_is_signed_in_types_nothing_again() {
    let mut w = start_world(nobody().on("shell", "account_status", |_| Ok(json!({ "ready": true, "remote_ready": true, "signed_in": true, "keep": true, "user": "someone@example.com", "systems": [] }))).on("shell", "account_certificate", |_| Ok(json!({ "until": 1900000000, "sign_in": null }))));
    w.click("Remote System");
    w.click("Get my certificate");
    assert_eq!(w.asked("account_certificate"), [json!({ "user": "someone@example.com", "keep": true, "kept": true })]);
    w.uses(&made_up("Got Another", 800));
    assert!(w.reads("Certificate good until") && !w.sees("Get my certificate"));
    w.click("Get a new one...");
    assert!(w.sees("Get my certificate"));
    w.click("Not now");
    assert!(!w.sees("Get my certificate"));
}
#[test]
fn a_theme_is_previewed_chosen_and_shared() {
    let mut w = start_world(house());
    let first = kit::colors();
    assert_eq!(first.window, egui::Color32::from_rgb(0x1B, 0x1B, 0x1B), "Dark is what it starts with");
    w.command("shell.appearance");
    assert!(w.sees("Classic Composer") && w.sees("Follow the Computer") && !w.sees("Forest"));
    w.click("More themes (18)");
    w.click("Make your own");
    w.hover("Forest");
    assert_ne!(kit::colors(), first);
    w.hover("Save To File...");
    assert_eq!(kit::colors(), first, "moving away puts it back");
    w.click("Forest");
    w.hover("Save To File...");
    assert_eq!(w.desk.get().keep.look.theme, "Forest");
    assert_ne!(kit::colors(), first);
    w.click("Duplicate");
    assert_eq!(w.desk.get().keep.look.theme, "Forest 2");
    let line = w.desk.get().current(None).line();
    w.click("Delete");
    w.click("Delete");
    assert_eq!(w.desk.get().keep.look.theme, "Dark");
    w.write("Paste a theme, or the place of a theme file", &line);
    w.click("Add");
    assert_eq!(w.desk.get().keep.look.theme, "Forest 2");
    w.click("Close settings");
    assert!(!w.sees("Surprise me"));
}
#[test]
fn the_theme_menu_of_the_frame_is_taken_over() {
    let mut w = start_world(house());
    w.desk.get().theme_set(&json!({ "name": "Dusk" })).unwrap();
    w.settle();
    w.command("app.theme.light");
    assert_eq!(w.desk.get().keep.look.theme, "Light");
    w.command("app.density.compact");
    let l = w.desk.get().keep.look.clone();
    assert_eq!((l.theme.as_str(), l.density), ("Light", kit::theme::Density::Compact));
}
#[test]
fn every_theme_on_every_window_keeps_its_contrast() {
    let mut w = start_world(house());
    let names: Vec<String> = w.desk.get().designs().into_iter().map(|d| d.name).collect();
    assert!(names.len() >= 18);
    for id in ["shell.appearance", "shell.settings", "shell.ai", "shell.account", "shell.about", "shell.shortcuts", "shell.palette"] {
        w.command(id);
        for n in &names {
            w.desk.get().theme_set(&json!({ "name": n })).unwrap();
            w.h.run_steps(3);
            let c = kit::colors();
            for (a, b) in [(c.text, c.pane), (c.strong, c.raised), (c.text, c.raised), (c.text, c.input), (c.select_text, c.select)] { let least = if n == "Classic Composer" { 4.0 } else { 4.5 }; assert!(ui_shell::themes::contrast(a, b) >= least, "{n}: {a:?} on {b:?}") }
        }
        w.key(Modifiers::NONE, Key::Escape);
    }
}
#[test]
fn a_system_is_put_in_the_list_and_found_without_the_mouse() {
    let mut w = start_world(nobody().on("shell", "connect", |a| Ok(a.clone())));
    assert!(w.sees("No systems here yet"));
    w.click("Add...");
    w.write("192.0.2.10 or a name on this network", "192.0.2.91");
    w.write("Lake Cabin", "North Office");
    w.click("Add");
    assert!(w.asked("connect").is_empty(), "nothing is sent");
    w.desk.get().remember("192.0.2.77", 5021, "Lake Cabin", "3.4.2");
    w.uses(&made_up("In Use", 800));
    w.write("Find a system", "north");
    assert!(w.sees("Connect to North Office"), "one left: that one is meant");
    w.key(Modifiers::NONE, Key::Enter);
    assert_eq!(w.asked("connect")[0]["host"], "192.0.2.91");
}
/// Look only is decided before anything is sent, also for a system that is reached through the account.
#[test]
fn a_remote_system_can_be_opened_look_only() {
    let mut w = start_world(nobody().on("shell", "account_status", |_| Ok(json!({ "ready": true, "remote_ready": true, "why": null, "signed_in": true, "user": "someone@example.com", "systems": [] }))).on("shell", "remote_connect", |a| Ok(a.clone())));
    w.desk.get().keep.remote.push(ui_shell::desk::Remote { id: "control4_ea1_000FFF000000".into(), name: "Harbor House".into(), ..Default::default() });
    w.settle();
    w.click("Harbor House");
    w.click("Look only");
    w.click("Connect to Harbor House");
    assert_eq!(w.asked("remote_connect"), [json!({ "id": "control4_ea1_000FFF000000", "look_only": true })]);
}
/// The account sends its systems in an order of its own; a person looks for a name.
#[test]
fn the_systems_of_the_account_stand_in_the_order_of_their_names() {
    let mut w = start_world(nobody().on("shell", "account_status", |_| Ok(json!({ "ready": true, "remote_ready": true, "why": null, "signed_in": true, "user": "someone@example.com", "systems": [] }))));
    for (n, name) in ["Willow House", "harbor house", "Lake 10", "Lake 2"].into_iter().enumerate() { w.desk.get().keep.remote.push(ui_shell::desk::Remote { id: format!("control4_ea1_000FFF00000{n}"), name: name.into() }) }
    w.settle();
    let top = |name: &str| w.h.query_all_by_label(name).next().unwrap().rect().top();
    let tops = ["harbor house", "Lake 2", "Lake 10", "Willow House"].map(top);
    assert!(tops.windows(2).all(|t| t[0] < t[1]), "{tops:?}");
}
#[test]
fn every_menu_line_has_its_place() {
    // The page's own lines may stand among the others; what belongs to the program itself has a fixed place.
    let mut w = start_world(house());
    let ctx = w.h.ctx.clone();
    let all = w.h.state_mut().as_mut().unwrap().commands(&ctx);
    let lost: Vec<&str> = all.iter().filter(|c| !c.menu.is_empty() && !c.menu.contains('/') && c.menu != "Go" && ["app", "shell"].contains(&c.id.split('.').next().unwrap()) && !composer::has_a_place(c)).map(|c| c.id).collect();
    assert!(lost.is_empty(), "not in the table of the menus: {lost:?}");
}
/// #152: a version of the controller nobody tried yet: said once, and changes are allowed only after a second question.
#[test]
fn a_controller_with_a_version_nobody_tried_is_said() {
    let mut r = house().on("session", "allow_changes", |_| Ok(json!({ "read_only": false })));
    r.status["director"]["version"] = json!("4.9.0.800000-res");
    r.status["read_only"] = json!(true);
    r.status["untested"] = json!("4.9.0");
    let mut w = start_world(r);
    assert!(w.reads("This controller runs version 4.9.0.") && w.reads("Changes are switched off"));
    w.click("Allow changes...");
    assert!(w.reads("Composer was not tested with that version yet") && w.asked("allow_changes").is_empty());
    w.click("Cancel");
    w.settle();
    assert!(!w.reads("This controller runs version 4.9.0."), "said once");
    assert!(w.asked("allow_changes").is_empty());
}
#[test]
fn a_page_clicked_too_early_opens_after_connecting() {
    let mut w = start_world(nobody());
    w.click("Go to System Design");
    assert!(w.reads("System Design opens as soon as you are connected.") && w.sees("Disconnected"));
}
#[test]
fn refresh_navigators_tells_the_screens() {
    let mut w = start_world(house().on("session", "refresh_navigators", |_| Ok(json!({ "version": 8, "before": 7 }))));
    w.key(Modifiers::SHIFT, Key::F5);
    assert_eq!(w.asked("refresh_navigators").len(), 1);
    assert!(w.reads("read the project again"));
    // Without a system there is nobody to tell.
    let mut w = start_world(nobody());
    w.key(Modifiers::SHIFT, Key::F5);
    assert!(w.asked("refresh_navigators").is_empty() && w.reads("Connect to a system first"));
}
/// What the words in "Find a system" hide is not what Enter, Connect or Remove work on.
#[test]
fn a_hidden_system_is_not_connected_to() {
    let mut w = start_world(nobody().on("shell", "connect", |a| Ok(a.clone())));
    w.desk.get().remember("192.0.2.77", 5021, "Lake Cabin", "3.4.2");
    w.uses(&made_up("Hidden", 800));
    w.click("Lake Cabin");
    assert!(w.sees("Connect to Lake Cabin"));
    w.write("Find a system", "zzz");
    assert!(w.reads("No system matches") && !w.sees("Connect to Lake Cabin"));
    w.key(Modifiers::NONE, Key::Enter);
    assert!(w.asked("connect").is_empty());
    // Nothing is looked for any more: the system is back, in the list and at the right.
    w.click("Find a system");
    w.key(Modifiers::COMMAND, Key::A);
    w.key(Modifiers::NONE, Key::Backspace);
    assert!(w.sees("Connect to Lake Cabin"));
}
#[test]
fn a_failed_connection_names_the_port() {
    let mut w = start_world(nobody().on("shell", "connect", |_| Err(area::AreaError::new(502, "director_unreachable", "Connection refused"))));
    w.uses(&made_up("In Use", 800));
    w.write("Address of the controller", "192.0.2.10:6000");
    w.key(Modifiers::NONE, Key::Enter);
    assert!(w.reads("192.0.2.10:6000: Nothing answers"));
}
#[test]
fn a_search_that_could_not_run_found_nothing_out() {
    let mut w = start_world(nobody().on("shell", "discover", |_| Err(area::AreaError::conflict("Another program is already listening."))));
    w.click("Refresh");
    assert!(w.reads("already listening") && !w.reads("Nothing found on this network") && !w.reads("No controller answered"));
}
/// Beside Remote System only the account is asked: a network that cannot be searched is no trouble there.
#[test]
fn refresh_on_remote_system_leaves_the_network_alone() {
    use c4_core::cloud::{Cloud, StoredAccount};
    let mut w = start_world(nobody().on("shell", "discover", |_| Err(area::AreaError::conflict("The network could not be searched."))).on("shell", "account_systems", |_| Ok(json!({ "systems": [] }))));
    w.click("Remote System");
    w.click("Refresh");
    assert!(w.asked("discover").is_empty() && w.asked("account_systems").is_empty(), "nobody is signed in: nothing to ask");
    assert!(!w.sees("Look on this network") && w.reads("After you sign in at the right"), "the empty list offers no search of this network either");
    let mut c = Cloud::new("made-up-key");
    c.restore(&StoredAccount { user: "someone@example.com".into(), token: "made-up".into(), expires_at: ui_shell::desk::now() as u64 + 3600, name: None }).unwrap();
    w.desk.get().cloud = Some(c);
    w.settle();
    w.click("Refresh");
    assert_eq!(w.asked("account_systems").len(), 1);
    w.click("Ask the account");
    assert_eq!(w.asked("account_systems").len(), 2);
    assert!(w.asked("discover").is_empty() && !w.reads("could not be searched"));
    w.click("Local System");
    assert!(w.sees("Look on this network"));
    w.click("Refresh");
    assert_eq!(w.asked("discover").len(), 1, "there it looks around");
}
#[test]
fn the_start_screen_has_composers_ways() {
    let mut w = start_world(nobody());
    assert!(w.reads("Version ") && w.sees("Check for Updates") && w.sees(kit::keys::quit()));
    w.click("Virtual System");
    assert!(w.reads("pretend controller") && w.sees("Open Plan"));
}
/// A sign-in that cannot work says what is missing, takes the file, and says what works until then.
#[test]
fn a_missing_sign_in_file_can_be_chosen() {
    let mut w = start_world(nobody().on("shell", "account_status", |_| Ok(json!({ "ready": false, "remote_ready": false, "needs": "app-key", "folder": "/made/up", "why": "Signing in needs a small file.", "signed_in": false, "systems": [] }))));
    w.click("Remote System");
    assert!(w.sees("Choose the file...") && !w.sees("Sign in") && w.sees("Get my certificate"), "the certificate needs no file");
    w.click("Use Local System");
    assert!(w.reads("192.0.2.10 or a name on this network") || w.sees("Address of the controller"));
}
#[test]
fn a_chosen_file_is_kept_for_this_person_only() {
    let d = tempfile::tempdir().unwrap();
    let from = d.path().join("given.txt");
    let keep = d.path().join("settings");
    std::fs::write(&from, "two words\n").unwrap();
    assert!(ui_shell::take_file("app-key", &from, &keep).is_err(), "not a key");
    std::fs::write(&from, "made-up-key\n").unwrap();
    ui_shell::take_file("app-key", &from, &keep).unwrap();
    assert_eq!(std::fs::read_to_string(keep.join("app-key")).unwrap().trim(), "made-up-key");
    #[cfg(unix)]
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(keep.join("app-key")).unwrap().permissions()) & 0o777, 0o600);
}
#[test]
fn composers_settings_are_there() {
    let mut w = start_world(house());
    w.command("shell.settings");
    w.click("General");
    assert!(w.sees("Load project tree collapsed on open") && w.sees("Composer log level"));
    w.click("Load project tree collapsed on open");
    assert!(w.h.state().as_ref().unwrap().settings.flag("tree.collapsed"));
    w.click("Delete log files older than (days)");
    assert_eq!(w.desk.get().keep.log_days, 30);
}
/// Composer's words that are not here say so, and a word nobody knows is not a dead end.
#[test]
fn every_word_gets_an_answer() {
    let mut w = start_world(house());
    for (typed, title) in [("what's new", "What's New - Composer"), ("chat with support", "Chat with Support"), ("driver suggestions", "Driver Suggestions"), ("tech community", "Tech Community"), ("online user guide", "Online User Guide")] {
        w.key(Modifiers::COMMAND, Key::K);
        w.h.event(egui::Event::Text(typed.into()));
        w.settle();
        assert!(w.sees(title), "\"{typed}\" does not offer {title}");
        w.key(Modifiers::NONE, Key::Escape);
    }
    w.command("shell.coming");
    w.write("Find a word of Composer", "televis");
    w.click("Look for \"televis\" everywhere");
    assert!(w.reads("Television"));
}
/// Every name of the project gets letters in front that no program text has.
fn marked(mut r: Recording) -> Recording {
    fn names(v: &Value, out: &mut std::collections::HashSet<String>) { match v { Value::Array(a) => a.iter().for_each(|v| names(v, out)), Value::Object(o) => { if o.contains_key("id") && let Some(n) = o.get("name").and_then(Value::as_str) { out.insert(n.into()); } o.values().for_each(|v| names(v, out)) } _ => {} } }
    fn put(v: &mut Value, all: &std::collections::HashSet<String>) { match v { Value::Array(a) => a.iter_mut().for_each(|v| put(v, all)), Value::Object(o) => o.values_mut().for_each(|v| put(v, all)), Value::String(s) if all.contains(s) => { *s = format!("Zq{s}") }, _ => {} } }
    let mut all = Default::default();
    names(r.answers.iter().find(|a| a.op == "tree").unwrap().ok.as_ref().unwrap(), &mut all);
    for a in &mut r.answers { if let Some(v) = &mut a.ok { put(v, &all) } }
    r
}
#[test]
fn demo_mode_leaves_no_real_name_on_screen() {
    let mut w = start_world(marked(house()));
    assert!(w.sees("ZqTelevision") && w.reads("Zq"));
    w.click("ZqTelevision");
    w.command("shell.demo");
    w.settle();
    let seen = |w: &World| -> Vec<String> { w.h.root().children_recursive().flat_map(|n| { let n = n.accesskit_node(); [n.label(), n.value()] }).flatten().filter(|t| t.contains("Zq")).collect() };
    assert_eq!(seen(&w), Vec::<String>::new());
    w.key(Modifiers::COMMAND, Key::K);
    w.h.event(egui::Event::Text("tele".into()));
    w.settle();
    assert_eq!(seen(&w), Vec::<String>::new());
    w.key(Modifiers::NONE, Key::Escape);
    w.click("Demo Mode");
    assert!(w.sees("ZqTelevision"));
}
#[test]
fn the_palette_finds_commands_and_devices() {
    let mut w = start_world(house());
    w.key(Modifiers::COMMAND, Key::K);
    w.h.event(egui::Event::Text("composer logs".into()));
    w.settle();
    w.key(Modifiers::NONE, Key::Enter);
    assert!(w.desk.get().keep.log_open && w.sees("Close the log"));
    w.click("Errors");
    w.click("Close the log");
    assert!(!w.desk.get().keep.log_open);
    w.key(Modifiers::COMMAND, Key::K);
    w.h.event(egui::Event::Text("televis".into()));
    w.settle();
    w.key(Modifiers::NONE, Key::Enter);
    w.settle();
    assert_eq!(w.h.state_mut().as_mut().unwrap().shared.items.len(), 1);
    // Composer's words: "backup" offers File > Back up, "undo history" the list of steps, "look only" the mark.
    for (typed, title) in [("backup", "Back Up"), ("undo history", "Undo History..."), ("allow changes", "Look Only (nothing can be changed)")] {
        w.key(Modifiers::COMMAND, Key::K);
        w.h.event(egui::Event::Text(typed.into()));
        w.settle();
        assert!(w.sees(title), "\"{typed}\" does not offer {title}");
        w.key(Modifiers::NONE, Key::Escape);
    }
}
/// The house is slow because the controller has no memory left: said at the bottom, on every page. A healthy one says nothing.
#[test]
fn a_controller_without_memory_is_told_at_the_bottom() {
    let w = |state: &'static str| start_world(house().on("tools", "memory_left", move |_| Ok(json!({ "state": state, "says": "The controller is almost out of memory." }))));
    assert!(w("bad").sees("Controller almost out of memory"));
    for fine in ["ok", "look", "unknown"] { assert!(!w(fine).reads("out of memory"), "{fine}") }
}
/// #103: whatever the connection does, the window is gone a few seconds later.
#[test]
fn exit_does_not_wait_for_a_connection_that_hangs() {
    let mut w = start_world(house().on("shell", "disconnect", |_| Err(area::AreaError::conflict("It hangs."))));
    // The window takes the word away at once and orders the end: that order is what counts.
    let closes = |w: &World| w.h.output().viewport_output.values().any(|v| v.commands.contains(&egui::ViewportCommand::Close));
    w.command("shell.exit");
    // The click and the frames after it count as well, about two and a half seconds here.
    let begun = w.h.ctx.input(|i| i.time);
    w.click(&format!("{} without a backup", kit::keys::quit()));
    assert!(!closes(&w));
    for _ in 0..2000 { w.h.step(); if closes(&w) { let t = w.h.ctx.input(|i| i.time) - begun; assert!((4.0..8.0).contains(&t), "{t}"); return } }
    panic!("it still waits");
}
#[test]
fn leaving_offers_a_backup_first() {
    let done = |_: &Value| Ok(json!({ "id": 1, "state": "done", "complete": true, "name": "Test copy" }));
    let mut w = start_world(house().on("tools", "backup_start", done).on("shell", "disconnect", |_| Ok(json!({ "state": "disconnected" }))));
    w.command("shell.disconnect");
    w.click("Cancel");
    assert!(w.asked("disconnect").is_empty());
    w.command("shell.disconnect");
    w.click("Back up first");
    assert_eq!((w.asked("backup_start").len(), w.asked("disconnect").len()), (1, 1));
}
#[test]
fn a_backup_can_get_a_name_where_it_is_told() {
    let done = |_: &Value| Ok(json!({ "id": 1, "state": "done", "complete": true, "name": "Test copy", "folder": "/home/user/copy" }));
    let mut w = start_world(house().on("tools", "backup_start", done));
    w.command("shell.backup");
    assert!(w.sees("Open folder"));
    w.click("Name it...");
    assert!(!w.sees("Name it..."), "it leads to the list of backups, and the message is gone");
}
#[test]
fn a_failed_backup_does_not_disconnect() {
    let mut w = start_world(house().on("tools", "backup_start", |_| Ok(json!({ "state": "failed", "error": "The disk is full" }))).on("shell", "disconnect", |_| Ok(json!({}))));
    w.command("shell.disconnect");
    w.click("Back up first");
    assert!(w.sees("The disk is full") && w.asked("disconnect").is_empty());
    w.click("Disconnect anyway");
    assert_eq!(w.asked("disconnect").len(), 1);
}
#[test]
fn an_ai_may_only_look_until_it_is_allowed() {
    let mut w = start_world(house());
    w.command("shell.ai");
    assert_eq!(w.desk.get().keep.ai, Access::Look);
    w.click("AI can change things");
    assert_eq!(w.desk.get().keep.ai, Access::Look, "it asks first");
    w.click("Allow changes");
    assert_eq!(w.desk.get().keep.ai, Access::Change);
    w.click("Off");
    assert_eq!(w.desk.get().keep.ai, Access::Off);
    assert!(w.sees("Copy prompt"));
}
#[test]
fn a_connected_ai_is_shown_and_can_run_commands() {
    let mut w = start_world(house());
    w.desk.get().ai.clients.push(ui_shell::desk::Client { id: 1, name: "Test AI".into(), since: 0 });
    w.settle();
    assert!(w.sees("Test AI") && w.desk.get().commands.iter().any(|c| c.0 == "shell.log") && w.desk.get().commands.iter().any(|c| c.0 == "go.system"));
    // What it changed is taken back like something the person did.
    w.desk.get().ai.made.push(area::Step { title: "add timer (Test AI)".into(), back: vec![area::Call::new("agents", "timer_delete", json!({ "id": 3 }))], again: vec![] });
    w.settle();
    assert_eq!(w.h.state().as_ref().unwrap().undo.next_undo(), Some("add timer (Test AI)"));
    w.command("app.undo");
    assert_eq!(w.asked("timer_delete"), [json!({ "id": 3 })]);
    w.desk.get().wants.push("shell.shortcuts".into());
    w.settle();
    assert!(w.sees("Keyboard Shortcuts") && w.sees("In trees and lists"));
}
/// After a restart: what is kept is looked at before anything is sent, and said by what it is.
#[test]
fn a_kept_certificate_that_is_not_in_order_says_so() {
    let mut w = start_world(nobody().on("shell", "connect", |a| Ok(a.clone())));
    let (cert, key) = made_up("Kept", 800);
    let (_, other) = made_up("Other Key", 800);
    w.write("Address of the controller", "192.0.2.44");
    w.uses(&(cert.clone(), other.clone()));
    assert!(w.reads("do not belong together") && w.reads("Kept-cert.pem") && w.off("Connect to 192.0.2.44"));
    w.uses(&(key.clone(), cert.clone()));
    assert!(w.reads("in each other's place"));
    w.click("Swap them");
    kept(&w.desk.get().keep.cert, &cert);
    assert!(!w.off("Connect to 192.0.2.44"));
    w.uses(&(cert.clone(), "/made/up/gone.pem".into()));
    assert!(w.reads("\"gone.pem\" is not there any more") && w.off("Connect to 192.0.2.44"));
    // It ends soon: said in time, and nothing is in the way.
    w.uses(&made_up("Soon", 20));
    assert!(w.reads("ends in 20 days") && !w.sees("Certificate file") && !w.off("Connect to 192.0.2.44"));
    // It has ended: a clear stop, and the person has the last word (the clock may be wrong).
    w.uses(&made_up("Over", -3));
    assert!(w.reads("This certificate ended on") && w.sees("Certificate file") && w.off("Connect to 192.0.2.44"));
    w.key(Modifiers::NONE, Key::Enter);
    assert!(w.asked("connect").is_empty());
    w.click("Try with it all the same");
    w.click("Connect to 192.0.2.44");
    assert_eq!(w.asked("connect").len(), 1);
}
#[test]
fn another_certificate_only_takes_over_when_it_is_good() {
    let mut w = start_world(nobody());
    let (good, over, next) = (made_up("Good One", 800), made_up("Ended", -3), made_up("Next One", 900));
    w.uses(&good);
    w.command("shell.settings");
    w.click("General");
    assert!(w.reads("Good One") && w.reads("Good until "));
    w.write("/folder/client-cert.pem", &over.0);
    w.write("/folder/client-key.pem", &over.1);
    assert!(w.reads("ended on") && w.reads("the one you had stays in use") && w.desk.get().keep.cert == good.0);
    w.click("Keep the one in use");
    assert!(w.reads("Good until ") && !w.sees("Use it all the same"));
    w.write("/folder/client-cert.pem", &next.0);
    w.write("/folder/client-key.pem", &next.1);
    kept(&w.desk.get().keep.cert, &next.0);
    w.click("Use the one before again");
    kept(&w.desk.get().keep.cert, &good.0);
}
#[test]
fn a_refused_certificate_is_still_told_after_a_restart() {
    let mut w = start_world(nobody().on("shell", "connect", |_| Err(area::AreaError::new(502, "connect", "tls: tlsv1 alert unknown ca"))));
    w.uses(&made_up("Refused", 800));
    w.write("Address of the controller", "192.0.2.44");
    w.click("Connect to 192.0.2.44");
    assert!(w.reads("does not know who issued this certificate (\"Refused\")") && w.sees("Certificate file"));
    let kept = w.desk.get().keep.clone();
    let mut w = start_world(nobody().on("shell", "connect", |a| Ok(a.clone())));
    w.desk.get().keep = kept;
    w.write("Address of the controller", "192.0.2.44");
    assert!(w.reads("did not accept this certificate the last time"));
    w.click("Connect to 192.0.2.44");
    assert!(w.desk.get().keep.cert_no.is_empty(), "one took it: all is well");
}
/// The sign-in had run out while a system was opened. After a new one the red bar is not true any more.
#[test]
fn signing_in_again_takes_the_red_bar_away() {
    use c4_core::cloud::{Cloud, StoredAccount};
    let mut r = nobody();
    r.status = json!({ "state": "disconnected", "configured": true, "wanted": true, "host": "control4_core5_000FFF000000", "port": 5021, "error": c4_ctx::ENDED });
    let mut w = start_world(r);
    assert!(w.reads("Control4 has ended this sign-in"));
    let mut c = Cloud::new("made-up-key");
    c.restore(&StoredAccount { user: "someone@example.com".into(), token: "made-up".into(), expires_at: ui_shell::desk::now() as u64 + 3600, name: None }).unwrap();
    w.desk.get().cloud = Some(c);
    w.settle();
    assert!(!w.reads("Control4 has ended this sign-in"));
    assert!(w.reads("type its address at the right"));
    w.click("Remote System");
    assert!(w.reads("type its controller id at the right") && !w.reads("type its address at the right"));
}
/// The session still has the refusal of the one before. The new one was never tried, so nothing is said about it.
#[test]
fn a_refusal_is_not_held_against_the_next_certificate() {
    let mut r = nobody();
    r.status = json!({ "state": "disconnected", "configured": true, "wanted": true, "host": "192.0.2.44", "port": 5021, "error": "tls: tlsv1 alert unknown ca" });
    let mut w = start_world(r);
    let (old, new) = (made_up("Refused Before", 800), made_up("Never Tried", 800));
    w.uses(&old);
    assert!(w.reads("does not know who issued this certificate"));
    let mark = openssl::x509::X509::from_pem(&std::fs::read(&old.0).unwrap()).unwrap().digest(openssl::hash::MessageDigest::sha256()).unwrap().iter().take(6).map(|b| format!("{b:02x}")).collect::<String>();
    w.desk.get().keep.cert_no = mark;
    w.settle();
    assert!(w.reads("does not know who issued this certificate"), "the refused one is still in use");
    w.uses(&new);
    assert!(!w.reads("does not know who issued"), "never tried");
    w.uses(&old);
    w.command("shell.settings");
    w.click("General");
    assert!(w.reads("A controller did not accept this certificate the last time."));
}

/// Two customers can have the same address in their house: both stay in the list, and one is taken off alone.
#[test]
fn two_houses_with_one_address_are_two_rows() {
    let mut w = start_world(nobody().on("shell", "connect", |a| Ok(a.clone())));
    { let mut d = w.desk.get(); d.opened("192.0.2.10", 5021, "Lake Cabin", "3.4.2", "id-a", true); d.opened("192.0.2.10", 5021, "Harbor House", "4.0.0", "id-b", true); }
    w.uses(&made_up("Two Houses", 800));
    w.click("Lake Cabin");
    assert!(w.sees("Connect to Lake Cabin"));
    w.click("Harbor House");
    assert!(w.sees("Connect to Harbor House") && !w.sees("Connect to Lake Cabin"), "the button names the one that is selected");
    w.click("Remove");
    w.click("Remove");
    let left: Vec<String> = w.desk.get().keep.systems.iter().map(|s| s.name.clone()).collect();
    assert_eq!(left, ["Lake Cabin"]);
}
/// What answers at an address that did not work is shown under the error, and the address is not typed again.
#[test]
fn what_answers_there_is_told_on_the_spot() {
    let r = nobody().on("shell", "connect", |_| Err(area::AreaError::new(502, "connect", "connection refused")))
        .on("net", "controller_check", |a| Ok(json!({ "address": a["address"], "good": false, "text": "Its Director does not run: it is starting, stopped, or this is not the main controller.", "steps": [{ "what": "Ping", "ok": true, "ms": 2, "says": "It answers." }, { "what": "Director", "port": 5021, "why": "Composer", "ok": false, "says": "Closed: nothing runs there." }] })));
    let mut w = start_world(r);
    w.uses(&made_up("Asks There", 800));
    w.write("Address of the controller", "192.0.2.10");
    w.click("Connect to 192.0.2.10");
    w.click("What answers there?");
    assert_eq!(w.asked("controller_check"), [json!({ "address": "192.0.2.10" })]);
    assert!(w.reads("Its Director does not run") && w.reads("Ping: It answers.") && w.reads("Director (port 5021): Closed") && w.sees("Try again"));
}
/// The houses of the dealer in OvrC stand in the list, without the ones that are in it already.
#[test]
fn the_houses_in_ovrc_are_in_the_list() {
    let page = Page("ovrc", Default::default());
    let r = with_ovrc(nobody()).on("shell", "account_status", |_| Ok(json!({ "ready": true, "remote_ready": true, "signed_in": true, "user": "someone@example.com", "systems": [] }))).on("shell", "remote_connect", |a| Ok(a.clone()));
    let mut w = start_with(r, vec![page.clone()]);
    w.uses(&made_up("Has OvrC", 800));
    assert!(w.reads("Miller, Lake Cabin") && w.reads("Smith, Harbor House"));
    // Found by its street, and opened by the id of its controller.
    w.write("Find a system", "shore");
    w.key(Modifiers::NONE, Key::Enter);
    assert_eq!(w.asked("remote_connect"), [json!({ "id": "control4_ea1_000FFF000000" })]);
    // OvrC names no controller for this one: it is shown there.
    w.write("Find a system", "smith");
    w.key(Modifiers::NONE, Key::Enter);
    assert_eq!(w.asked("remote_connect").len(), 1);
    assert_eq!(page.1.borrow().last(), Some(&("open", json!({ "customer": "c2", "location": "l2" }))));
}
/// A remote system without a name gets the one of OvrC, and nobody types an id that is known.
#[test]
fn ovrc_names_a_remote_system_and_its_id() {
    let r = with_ovrc(nobody()).on("shell", "account_status", |_| Ok(json!({ "ready": true, "remote_ready": true, "signed_in": true, "user": "someone@example.com", "systems": [] }))).on("shell", "remote_add", |a| Ok(a.clone()));
    let mut w = start_with(r, vec![Page("ovrc", Default::default())]);
    w.click("Remote System");
    w.click("Miller, Lake Cabin");
    w.click("Add system");
    assert_eq!(w.asked("remote_add"), [json!({ "id": "control4_ea1_000FFF000000", "name": "Miller, Lake Cabin" })]);
    w.desk.get().keep.remote.push(ui_shell::desk::Remote { id: "control4_ea1_000FFF000000".into(), ..Default::default() });
    w.settle();
    assert_eq!(w.desk.get().keep.remote[0].name, "Miller, Lake Cabin");
}
/// A controller that answers on this network says whose it is, and "Add a system" offers it.
#[test]
fn a_controller_on_the_network_has_the_name_of_its_house() {
    let mut w = start_with(with_ovrc(nobody()), vec![Page("ovrc", Default::default())]);
    w.desk.get().found = vec![json!({ "ip": "192.0.2.60", "host": "ea1-000FFF000000", "model": "EA-1", "likely": true })];
    w.settle();
    assert!(w.h.query_all_by_label("Miller, Lake Cabin").count() == 1 && !w.sees("ea1-000FFF000000"), "one row for it, with the name of the house");
    w.click("Add...");
    w.click("Miller, Lake Cabin");
    w.click("Add");
    let s = w.desk.get().keep.systems.clone();
    assert_eq!((s.len(), s[0].host.as_str(), s[0].name.as_str()), (1, "192.0.2.60", "Miller, Lake Cabin"));
}
#[test]
fn the_status_bar_says_whose_house_it_is() {
    let page = Page("ovrc", Default::default());
    let mut w = start_with(with_ovrc(house()), vec![page.clone()]);
    assert!(w.sees("Miller, Lake Cabin"));
    w.command("app.narrow");
    assert_eq!(w.asked("this_house").len(), 1, "asked once for a house");
    w.click("Miller, Lake Cabin");
    assert_eq!(page.1.borrow().as_slice(), [("this_house", json!({}))]);
    // Real names never stand there in Demo Mode, and without a sign-in it says so.
    w.command("shell.demo");
    assert!(!w.sees("Miller, Lake Cabin"));
    let w = start_with(house().on("ovrc", "status", |_| Ok(json!({ "signed_in": false }))), vec![page]);
    assert!(w.sees("OvrC: not signed in"));
}
/// The takeover knows the address, the name and the MAC address that stand here.
#[test]
fn a_takeover_gets_what_is_known() {
    let page = Page("ovrc", Default::default());
    let mut w = start_with(nobody().on("ovrc", "status", |_| Ok(json!({ "signed_in": false }))), vec![page.clone()]);
    { let mut d = w.desk.get(); d.remember("192.0.2.77", 5021, "Lake Cabin", "3.4.2"); d.found = vec![json!({ "ip": "192.0.2.77", "host": "ea1-000FFF000000", "model": "EA-1", "likely": true })]; }
    w.settle();
    w.click("Lake Cabin");
    w.click("Another dealer has this system. Take it over...");
    assert_eq!(page.1.borrow().as_slice(), [("takeover", json!({ "address": "192.0.2.77", "name": "Lake Cabin", "mac": "000FFF000000" }))]);
}
#[test]
fn find_anything_opens_systems_and_customers() {
    let page = Page("ovrc", Default::default());
    let mut w = start_with(with_ovrc(nobody()).on("shell", "connect", |a| Ok(a.clone())), vec![page.clone()]);
    w.uses(&made_up("Finds It", 800));
    for i in 0..12 { w.desk.get().remember(&format!("192.0.2.{}", 100 + i), 5021, &format!("Office {i}"), "3.4.2") }
    w.settle();
    // It stands in the open, and the oldest system is found too.
    w.click("Find Anything");
    w.h.event(egui::Event::Text("office 0".into()));
    w.settle();
    w.key(Modifiers::NONE, Key::Enter);
    assert_eq!(w.asked("connect")[0]["host"], "192.0.2.100");
    w.click("Find Anything");
    w.h.event(egui::Event::Text("pier".into()));
    w.settle();
    w.key(Modifiers::NONE, Key::Enter);
    assert_eq!(page.1.borrow().last(), Some(&("open", json!({ "customer": "c2", "location": "l2" }))));
}
fn ais() -> Value { json!({ "says": "Claude Code is not signed in. Press Sign In beside it in Settings, then try again.", "ready": false, "using": "claude", "chosen": null, "all": [
    { "ai": "claude", "name": "Claude Code", "installed": true, "signed_in": false, "says": "On this computer, not signed in yet.", "page": "https://example.com/a", "used": true, "tried": true, "can_sign_in": true },
    { "ai": "codex", "name": "Codex", "installed": true, "signed_in": true, "says": "On this computer and signed in.", "page": "https://example.com/b", "used": false, "tried": false, "can_sign_in": true },
    { "ai": "gemini", "name": "Gemini CLI", "installed": false, "signed_in": null, "says": "Not on this computer.", "page": "https://example.com/c", "used": false, "tried": false, "can_sign_in": false }] }) }
#[test]
fn the_ai_is_picked_and_signed_in_once() {
    let mut w = start_world(house().on("ai", "list", |_| Ok(ais())).on("ai", "choose", |a| Ok(a.clone())).on("ai", "sign_in", |a| Ok(json!({ "ai": a["ai"], "open": true, "says": "Sign in there." }))));
    w.command("shell.ai");
    assert!(w.reads("Claude Code is not signed in") && w.sees("How to get it: Gemini CLI") && !w.sees("Use this one: Claude Code") && w.reads("Not tried inside this program yet"));
    w.click("Sign in: Claude Code");
    assert_eq!(w.asked("sign_in"), [json!({ "ai": "claude" })]);
    w.click("Use this one: Codex");
    assert_eq!(w.asked("choose"), [json!({ "ai": "codex" })]);
}
#[test]
fn every_sign_in_stands_in_one_list() {
    let r = with_ovrc(house()).on("ai", "list", |_| Ok(ais())).on("net", "sign_ins", |_| Ok(json!({ "sign_ins": [{ "device": "camera:192.0.2.40@000FFF000001", "user": "admin", "saved": true }] }))).on("net", "sign_out", |a| Ok(a.clone()));
    let mut w = start_with(r, vec![Page("ovrc", Default::default()), Page("net", Default::default())]);
    w.command("shell.sign_ins");
    assert!(w.sees("Dealer account (Control4)") && w.sees("someone@example.com") && w.sees("Your AI: Claude Code") && w.sees("Camera 192.0.2.40"));
    w.click("Camera 192.0.2.40: Forget");
    assert_eq!(w.asked("sign_out"), [json!({ "device": "camera:192.0.2.40@000FFF000001" })]);
    // The form itself is only under the dealer account.
    assert!(!w.sees("Password of the account"));
    w.click("Dealer account (Control4): Sign in...");
    assert!(w.sees("Password of the account"));
}
/// A page that a link opened says what it is, and the way back is there with its key.
#[test]
fn there_is_always_a_way_back() {
    let mut w = start_with(house().on("ovrc", "status", |_| Ok(json!({ "signed_in": false }))), vec![Page("ovrc", Default::default()), Page("net", Default::default())]);
    let at = |w: &mut World| w.h.state_mut().as_mut().unwrap().area_key();
    assert!(w.off("Back (Alt+Left)"));
    w.click("Go to Network");
    w.h.state_mut().as_mut().unwrap().publish(area::Msg::Show("ovrc"));
    w.settle();
    w.click("Back to Network (Alt+Left)");
    assert_eq!(at(&mut w), "net");
    w.key(Modifiers::ALT, Key::ArrowLeft);
    assert_eq!(at(&mut w), "system");
    w.key(Modifiers::ALT, Key::ArrowRight);
    assert_eq!(at(&mut w), "net");
    // Somewhere else from here: what was ahead is over.
    w.click("Go to OvrC");
    assert!(w.off("Forward (Alt+Right)"));
}
/// The bar tells the key of what was done with the mouse, three times, and counts what was done with the keyboard.
#[test]
fn the_keys_are_learned_on_the_way() {
    let mut w = start_with(house(), vec![Page("net", Default::default())]);
    for i in 0..4 { w.click("Go to Network"); assert_eq!(w.reads("Next time Ctrl+8: Go to Network"), i < 3, "{i}"); w.h.state_mut().as_mut().unwrap().told_over(); w.click("Go to System Design"); w.h.state_mut().as_mut().unwrap().told_over(); }
    for _ in 0..5 { w.key(Modifiers::COMMAND, Key::Num8) }
    assert!(w.reads("5 in a row without the mouse"));
    w.command("shell.shortcuts");
    assert!(w.reads("5 by key so far"));
    w.click("Practice");
    w.key(Modifiers::COMMAND, Key::Num1);
    assert!(w.reads("1 right, 1 in a row"), "the first question is the first page");
    w.click("Show me");
    assert!(w.reads("It is ") && w.reads("0 in a row"));
}
#[test]
fn the_top_bar_says_which_house_is_open() {
    let mut w = start_world(house());
    assert!(w.sees("Open system: Demo Project"));
    w.click("Open system: Demo Project");
    assert!(w.sees("Connect to a system"));
    assert!(start_world(nobody()).sees("No system open"));
}
/// Look only of a remote system can be marked in the list, like that of any other.
#[test]
fn a_remote_row_has_the_look_only_line() {
    let mut w = start_world(nobody());
    w.desk.get().keep.remote.push(ui_shell::desk::Remote { id: "control4_ea1_000FFF000000".into(), name: "Harbor House".into(), ..Default::default() });
    w.settle();
    w.h.get_all_by_label("Harbor House").last().unwrap().click_secondary();
    w.settle();
    assert!(w.sees("Look only (nothing can be changed)") && w.sees("Copy the controller id"));
}

/// A controller that was found in Network is opened by the program itself: with the question about the one that is open.
#[test]
fn another_page_opens_a_system_by_its_address() {
    let ask = |w: &mut World| { w.h.state_mut().as_mut().unwrap().publish(area::Msg::Other { to: "shell", what: "connect", data: json!({ "address": "192.0.2.77" }) }); w.settle() };
    let mut w = start_world(house().on("shell", "disconnect", |_| Ok(json!({}))));
    ask(&mut w);
    assert!(w.sees("Make a backup first?") && w.asked("disconnect").is_empty() && w.asked("connect").is_empty());
    // Nothing is open: at once, as the system that is kept here with this address.
    let mut w = start_world(nobody().on("shell", "connect", |a| Ok(a.clone())));
    w.desk.get().remember("192.0.2.77", 5021, "Lake Cabin", "3.4.2");
    ask(&mut w);
    assert_eq!(w.asked("connect"), [json!({ "host": "192.0.2.77", "port": 5021 })]);
}
/// Somebody drew on another computer: the plan is here already, and it is an older one.
#[test]
fn a_newer_plan_on_the_system_is_said_when_connecting() {
    let page = Page("plan", Default::default());
    let with = |newer: &'static str| house().on("plan", "pull_extras", |_| Ok(json!({ "found": true, "name": "Lake Cabin", "kept_as": null, "already_here": true }))).on("plan", "extras_state", move |a| Ok(json!({ "found": true, "newer": newer, "asked": a["name"] })));
    let mut w = start_with(with("system"), vec![page.clone()]);
    assert_eq!(w.asked("extras_state"), [json!({ "name": "Lake Cabin" })]);
    assert!(w.reads("The system has a newer version of the drawings and labels of \"Lake Cabin\""));
    w.click("Open the plan");
    assert_eq!(page.1.borrow().as_slice(), [("open", json!({ "name": "Lake Cabin" }))]);
    assert!(!start_with(with("here"), vec![page]).reads("The system has a newer version"));
}

/// In the smallest window that is looked after everything with a name is whole.
#[test]
fn nothing_is_cut_off_in_a_small_window() {
    let mut cut = vec![];
    for (who, r) in [("nobody", nobody()), ("house", house())] {
        let mut w = start_world(r);
        w.h.set_size(egui::vec2(900.0, 600.0));
        w.settle();
        cut.extend(area::testing::cut_in(&w.h).into_iter().map(|t| format!("{who}: {t}")));
        for name in ["Remote System", "Virtual System", "Local System", "Settings"] {
            if !w.sees(name) { continue }
            w.click(name);
            cut.extend(area::testing::cut_in(&w.h).into_iter().map(|t| format!("{who} > {name}: {t}")));
        }
    }
    assert!(cut.is_empty(), "{cut:#?}");
}
/// A step with a long name does not push the X of Undo History out of the window.
#[test]
fn a_long_step_leaves_undo_history_as_wide_as_it_is() {
    let mut w = start_world(house());
    let long = format!("Rename {}", "a lamp with a very long name ".repeat(8));
    w.h.state_mut().as_mut().unwrap().undo.push(area::Step { title: long.clone(), back: vec![area::Call::new("system", "rename", json!({}))], again: vec![] });
    w.key(Modifiers::COMMAND, Key::K);
    w.h.event(egui::Event::Text("undo history".into()));
    w.settle();
    w.key(Modifiers::NONE, Key::Enter);
    let step = w.h.get_all_by_label_contains("Rename a lamp").last().unwrap().rect();
    let close = w.h.get_all_by_label("Close").map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    assert!(step.width() < 460.0 && close.left() - step.left() < 460.0 && close.right() < 1440.0 / 2.0 + 240.0, "{step:?} {close:?}");
}
