//! The real engine behind the parts Control and Cameras, with its pretended OvrC (`c4_area_ovrc::testing`): what is pressed here goes the whole
//! way, from the window to the bytes that would leave. The house, the controller and the camera of `ovrc.rs` have other numbers there.
use super::id;
use area::record::Recording;
use area::{Ctx, Value, json};
use c4_area_ovrc::testing::{self as made_up, AMP, BOAT, CAMERA, EA1, LAKE, MAIN, Stand};
use std::sync::Arc;

const OPS: &[&str] = &["control", "routines", "routine", "programs", "program_log", "cloud_backups", "room_setup", "cameras", "camera", "camera_page", "camera_picture", "camera_ptz", "recorder", "bridge_areas", "recorder_sign_in",
    "routine_add", "routine_change", "routine_set", "routine_delete", "cec_set", "program_set", "director_stop", "program_log_level", "controller_check_in", "controller_sync", "controller_logs", "controller_command", "cloud_backup_now", "cloud_backup_clock", "cloud_backup_restore", "room_add", "room_rename", "room_delete", "rooms_take",
    "camera_set", "camera_messages", "camera_back", "camera_picture_reset", "camera_siren", "camera_name", "camera_move", "camera_do", "camera_delete", "recorder_erase", "recorder_raid", "recorder_raid_new", "recorder_raid_delete", "bridge_area", "recorder_users", "cameras_hand_over", "cameras_ask_access", "answer"];
/// The parts Entertainment, Client Services, and "You and your company".
const MORE: &[&str] = &["av", "av_device", "av_page", "av_set", "av_set_own", "av_back", "av_do", "av_delete", "av_wall_new", "av_profile_new", "av_message_new", "av_sound_new", "av_picture", "av_secrets", "av_sign_in_set", "av_key_set", "lynk", "lynk_set", "lutron", "lutron_remote",
    "client", "client_page", "client_invite", "client_invite_again", "client_reach", "client_change", "client_delete", "client_buttons", "button_new", "button_change", "button_place", "button_delete", "button_run", "plan", "plan_new", "plan_mail_again", "plan_four", "customer_data",
    "house_links", "house_link_set", "house_link_delete", "bulbs", "bulb_flash", "people", "group_reach", "group_new", "group_change", "group_delete", "colleague_free", "colleague_link", "colleague_change", "colleague_mail_again", "colleague_delete", "company_owner", "dealer_link", "dealer_unlink",
    "my_settings", "my_settings_set", "banner_seen", "password_good", "password_change", "code_sure", "terms", "company_page", "company_change", "company_logo", "company_logo_delete", "reports", "report_file"];

pub struct Real { pub stand: Arc<Stand>, pub ctx: Ctx, rt: Arc<tokio::runtime::Runtime>, _dir: tempfile::TempDir }
impl Real {
    pub fn new() -> Real {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Ctx::new(c4_ctx::CtxConfig { data_dir: dir.path().into(), ..Default::default() });
        let stand = made_up::install(&ctx, made_up::Start { signed_in: true, dealer_code: true });
        Real { stand, ctx, rt: Arc::new(tokio::runtime::Runtime::new().unwrap()), _dir: dir }
    }
    pub fn behind(&self, rec: Recording) -> Recording {
        OPS.iter().chain(MORE).fold(rec, |rec, op| {
            let (ctx, rt) = (self.ctx.clone(), self.rt.clone());
            rec.on("ovrc", op, move |a| {
                let a = turn(a, false);
                let r = std::thread::scope(|s| s.spawn(|| rt.block_on(c4_area_ovrc::dispatch(op, a, &ctx))).join().unwrap());
                r.map(|v| turn(&v, true)).map_err(|mut e| { e.detail = e.detail.map(|d| turn(&d, true)); e })
            })
        })
    }
    /// What went out last that changes something, and its body with the numbers of the screen.
    pub fn last(&self) -> (String, Value) { self.stand.changes().last().map(|a| (a.call(), turn(&a.body, true))).unwrap_or_default() }
}
/// The same thing under the numbers of the other side.
fn turn(v: &Value, back: bool) -> Value {
    let mut t = v.to_string();
    for (ours, theirs) in [(id(0x11), MAIN), (id(0x101), EA1), (id(0x106), CAMERA), (id(0x107), AMP), (id(1), LAKE), (id(0x12), BOAT)] { t = if back { t.replace(theirs, &ours) } else { t.replace(&ours, theirs) } }
    t.parse().unwrap_or(json!(null))
}
