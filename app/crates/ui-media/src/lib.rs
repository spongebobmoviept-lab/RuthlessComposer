//! Media and Navigator: two pages in one crate.
//!
//! * `media/`: the media view of Composer: what every room can play, the media devices, scanning,
//!   playlists, recently played, media sessions.
//! * `navigator/`: the house as the homeowner sees it, room by room, live, with a remote, and what
//!   each room's menus show.
//! * `live.rs`: the state of the house, kept current by the controller's events.
mod live;
mod media;
mod navigator;

use area::{Module, op_set};
pub use navigator::Control;

pub fn module() -> Module {
    Module::new().area(media::Media::default()).area(navigator::Navigator::default())
        .ops(op_set!(c4_area_media)).ops(op_set!(c4_area_navigator)).ops(op_set!(c4_area_system)).ops(op_set!(c4_area_agents))
}

/// Why nothing can be changed: the system is marked look only. The same words as in the property forms.
pub(crate) const LOOK_ONLY: &str = "This system is marked look only. File > Look Only allows changes again.";
pub(crate) fn look_only(ops: &area::Ops) -> bool { ops.status()["read_only"] == true }

/// One line of text that ends in dots when it does not fit.
pub(crate) fn clip(text: &str, font: egui::FontId, ink: egui::Color32, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    job
}
