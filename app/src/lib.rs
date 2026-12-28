//! The program: puts the parts together, draws the frame around them, passes messages.
pub mod app;
pub mod display;
mod files;
mod frame;
pub mod hand;
pub mod live;
pub mod mac_keys;
/// The native macOS application menu (About/Settings/Quit in the screen menu bar). macOS only.
#[cfg(target_os = "macos")]
pub mod mac_menu;
pub mod modules;
pub mod only_one;
pub mod parting;
pub mod pilot;
pub mod saved;
pub mod window;
#[cfg(target_os = "linux")]
mod zenity;

pub use app::App;
/// Whether a command has a fixed line in the menus.
pub use frame::placed as has_a_place;
