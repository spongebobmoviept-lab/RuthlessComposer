//! #72: the search says of a building block that no device is behind it. A folder of the test is the whole library: not the drivers of a Composer that is installed here either (Windows).
use c4_ctx::{json, Ctx, CtxConfig};

#[tokio::test(flavor = "multi_thread")]
async fn the_search_says_what_is_only_a_part() {
    let d = tempfile::tempdir().unwrap();
    for (k, sub) in [("HOME", "home"), ("XDG_CONFIG_HOME", "config"), ("C4_DRIVER_LIBRARY", "none"), ("ProgramFiles", "none"), ("ProgramFiles(x86)", "none")] { std::env::set_var(k, d.path().join(sub)) }
    let here = d.path().join("drivers");
    std::fs::create_dir(&here).unwrap();
    for (f, x) in [("thermostatV2.c4i", ""), ("example_stat.c4i", "<proxy>thermostatV2</proxy>")] { std::fs::write(here.join(f), format!("<devicedata><name>Example Thermostat</name>{x}</devicedata>")).unwrap() }
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..Default::default() });
    c4_area_drivers::library::folder_change(&ctx, here.to_str().unwrap(), true).await.unwrap();
    let v = Box::pin(c4_area_drivers::dispatch("search", json!({ "q": "example thermostat", "with_file": true }), &ctx)).await.unwrap();
    let of = |f: &str| v["results"].as_array().unwrap().iter().find(|r| r["file"] == f).unwrap_or_else(|| panic!("{f} {v:#}"))["no_device"].clone();
    assert!(of("thermostatV2.c4i").as_str().unwrap().contains("no device behind it") && of("example_stat.c4i").is_null(), "{v:#}");
}

/// System Design keeps a list of the driver files for its search: a file that is added here is in it at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_file_is_no_secret_to_the_search_of_system_design() {
    let d = tempfile::tempdir().unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..Default::default() });
    let kept = |n: i32| { let ctx = ctx.clone(); async move { *ctx.cached("system:library", std::time::Duration::from_secs(300), || async move { Ok(n) }).await.unwrap() } };
    assert_eq!((kept(1).await, kept(2).await), (1, 1));
    c4_area_drivers::library::folder_change(&ctx, d.path().to_str().unwrap(), true).await.unwrap();
    assert_eq!(kept(3).await, 3);
}

/// A file somebody copies into the folder by hand is in the list the next time it is asked for, without a rescan.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_copied_in_by_hand_is_found() {
    let d = tempfile::tempdir().unwrap();
    let here = d.path().join("mine");
    std::fs::create_dir(&here).unwrap();
    let ctx = Ctx::new(CtxConfig { data_dir: d.path().join("data"), ..Default::default() });
    c4_area_drivers::library::folder_change(&ctx, here.to_str().unwrap(), true).await.unwrap();
    let names = || async { Box::pin(c4_area_drivers::dispatch("library", json!({}), &ctx)).await.unwrap()["drivers"].as_array().unwrap().iter().filter(|x| x["file"] == "by_hand.c4i").count() };
    assert_eq!(names().await, 0);
    std::fs::write(here.join("by_hand.c4i"), "<devicedata><name>By Hand</name></devicedata>").unwrap();
    assert_eq!(names().await, 1);
}
