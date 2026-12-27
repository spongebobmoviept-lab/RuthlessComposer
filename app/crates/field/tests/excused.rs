//! A panic because the screen is gone is nobody's report; every other one is.
//! One test, because the panic hook and the folders belong to the whole process.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static GONE: AtomicBool = AtomicBool::new(false);

#[test]
fn only_an_excused_panic_is_left_out() {
    let d = std::env::temp_dir().join(format!("field-excused-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    unsafe { std::env::set_var("COMPOSER_CONFIG", &d) }
    let s = field::service::service().clone();
    field::crash::hook(s.clone());
    field::crash::excuse(|| GONE.load(Relaxed));
    let marks = || std::fs::read_dir(&d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("running-")).count();
    let run = field::crash::Running::begin(&d).unwrap();
    GONE.store(true, Relaxed);
    let _ = std::thread::spawn(|| panic!("the screen is gone")).join();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(s.store.all().is_empty());
    // The program ends without dropping anything: no mark stays, so the next start finds nobody gone.
    std::mem::forget(run);
    assert_eq!(marks(), 1);
    field::crash::closed();
    assert_eq!((marks(), field::crash::look_back(&s, &d, &d)), (0, 0));
    GONE.store(false, Relaxed);
    let _ = std::thread::spawn(|| panic!("a real mistake")).join();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let all = s.store.all();
    assert_eq!(all.len(), 1);
    assert!(all[0].message.contains("a real mistake"));
    let _ = std::fs::remove_dir_all(&d);
}
