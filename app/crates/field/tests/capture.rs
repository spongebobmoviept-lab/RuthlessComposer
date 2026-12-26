//! Real panics and a really frozen window, written to disk by the code the program uses.
//! One test, because the panic hook and the folders belong to the whole process.
use field::report::{Kind, State};

#[test]
fn a_panic_and_a_frozen_window_are_on_disk() {
    let d = std::env::temp_dir().join(format!("field-capture-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    unsafe { std::env::set_var("COMPOSER_CONFIG", &d) }
    let s = field::service::service().clone();
    field::crash::hook(s.clone());
    for i in 0..2 { let _ = std::thread::spawn(move || { let v: Vec<u8> = vec![]; let _ = v[std::hint::black_box(i + 5)]; }).join(); }
    std::thread::sleep(std::time::Duration::from_millis(500));
    let all = s.store.all();
    assert_eq!((all.len(), all[0].kind, all[0].count, all[0].state.clone()), (1, Kind::Crash, 2, State::Waiting));
    assert!(all[0].place.starts_with("crates/field/tests/capture.rs:") || all[0].place.contains("capture.rs:"), "{}", all[0].place);
    assert!(all[0].message.contains("index out of bounds"));
    assert!(all[0].frames.contains("capture"), "{}", all[0].frames);
    let r = s.call("report", area::json!({ "id": all[0].id })).unwrap();
    let home = std::env::var("HOME").unwrap_or("/home/x".into());
    assert!(!r.to_string().contains(&home), "{r}");

    let mut slept = false;
    let mut h = egui_kittest::Harness::builder().build_ui(move |ui| { field::crash::watch(ui.ctx()); if ui.input(|i| i.key_pressed(egui::Key::A)) && !slept { slept = true; std::thread::sleep(std::time::Duration::from_secs(16)) } });
    h.run_steps(3);
    assert_eq!(s.store.all().len(), 1);
    h.key_press(egui::Key::A);
    h.step();
    assert_eq!(s.store.all().iter().filter(|r| r.kind == Kind::Frozen).count(), 1);
    let _ = std::fs::remove_dir_all(&d);
}
