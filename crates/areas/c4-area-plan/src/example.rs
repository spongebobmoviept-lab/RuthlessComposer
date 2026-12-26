//! The made-up house that comes with the program, and the drivers it needs. They only pretend to be devices, so
//! everything in this house works without anything being there. They are made in `engine/pretend`.

use c4_area_drivers::library::{self, Entry, Library};
use c4_ctx::{AreaError, AreaResult, Ctx};
use std::sync::Arc;
use std::time::Duration;

/// Its name, when nobody has a plan of that name.
pub const NAME: &str = "Example House";
pub const HOUSE: &str = include_str!("../example/house.json");
const DRIVERS: &[(&str, &[u8])] = &[
    ("pretend_alarm.c4z", include_bytes!("../example/pretend_alarm.c4z")),
    ("pretend_blind.c4z", include_bytes!("../example/pretend_blind.c4z")),
    ("pretend_camera.c4z", include_bytes!("../example/pretend_camera.c4z")),
    ("pretend_color_light.c4z", include_bytes!("../example/pretend_color_light.c4z")),
    ("pretend_dimmer.c4z", include_bytes!("../example/pretend_dimmer.c4z")),
    ("pretend_door_contact.c4z", include_bytes!("../example/pretend_door_contact.c4z")),
    ("pretend_fan.c4z", include_bytes!("../example/pretend_fan.c4z")),
    ("pretend_garage_door.c4z", include_bytes!("../example/pretend_garage_door.c4z")),
    ("pretend_keypad.c4z", include_bytes!("../example/pretend_keypad.c4z")),
    ("pretend_lock.c4z", include_bytes!("../example/pretend_lock.c4z")),
    ("pretend_media_player.c4z", include_bytes!("../example/pretend_media_player.c4z")),
    ("pretend_motion.c4z", include_bytes!("../example/pretend_motion.c4z")),
    ("pretend_receiver.c4z", include_bytes!("../example/pretend_receiver.c4z")),
    ("pretend_relay.c4z", include_bytes!("../example/pretend_relay.c4z")),
    ("pretend_shade.c4z", include_bytes!("../example/pretend_shade.c4z")),
    ("pretend_switch.c4z", include_bytes!("../example/pretend_switch.c4z")),
    ("pretend_thermostat.c4z", include_bytes!("../example/pretend_thermostat.c4z")),
    ("pretend_tv.c4z", include_bytes!("../example/pretend_tv.c4z")),
];

/// Its floor plans, drawn by `engine/pretend/floor_plan.py`.
const DRAWING: (&str, &[u8]) = ("example-house-plans.pdf", include_bytes!("../example/example-house-plans.pdf"));

/// The drivers a plan can use: the library of this computer, and those of the made-up house. Those are never in the
/// library itself: nobody should find them among the real ones.
pub struct Here { pub lib: Arc<Library>, example: Arc<Library> }

impl Here {
    pub async fn new(ctx: &Ctx) -> AreaResult<Here> {
        let (dir, drawing) = (ctx.data_dir(crate::KEY)?.join("example-drivers"), crate::blueprint::folder(ctx)?.join(DRAWING.0));
        let example = ctx.cached("plan:example", Duration::from_secs(86_400), || async move {
            let read = move || {
                for (p, bytes) in DRIVERS.iter().map(|(name, bytes)| (dir.join(name), bytes)).chain([(drawing.clone(), &DRAWING.1)]) {
                    if std::fs::read(&p).map_or(true, |b| b != **bytes) { crate::load::write_private(&p, bytes)? }
                }
                std::io::Result::Ok(library::of_folder(&dir))
            };
            Ok(tokio::task::spawn_blocking(read).await.map_err(|e| AreaError::internal(e.to_string()))??)
        }).await?;
        Ok(Here { lib: library::get(ctx).await?, example })
    }
    /// The driver of this file name: a file on this computer, or only what is known about it.
    pub fn find(&self, file: &str) -> Option<&Entry> {
        let real = library::find(&self.lib, file);
        real.filter(|e| e.source == "file").or_else(|| library::find(&self.example, file)).or(real)
    }
    pub fn file(&self, file: &str) -> Option<&Entry> { self.find(file).filter(|e| e.source == "file") }
    /// The drivers of one folder and no others: a house that brings everything it needs, and the tests.
    pub fn of_folder(dir: &std::path::Path) -> Here { let all = Arc::new(library::of_folder(dir)); Here { lib: all.clone(), example: all } }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_house_has_all_of_its_drivers() {
        let plan = crate::keep::read(super::HOUSE).unwrap();
        assert_eq!(plan["house"], super::NAME);
        for d in plan["devices"].as_array().unwrap() { assert!(super::DRIVERS.iter().any(|x| d["driver"] == x.0), "{d}") }
        let n = crate::look::Names::new(&plan);
        for b in crate::blueprint::told(&plan, std::path::Path::new("/"), |d| n.full(d, "").map(str::to_string)) { assert!(b["file"] == super::DRAWING.0 && b["gone"] == serde_json::json!([]) && b["pins"].as_array().unwrap().iter().all(|p| p["at"][0].is_array()) && b["rooms"].as_array().unwrap().iter().all(|r| r["known"] == true), "{b}") }
    }
}
