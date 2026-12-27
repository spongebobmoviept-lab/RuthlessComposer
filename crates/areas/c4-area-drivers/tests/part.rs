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
