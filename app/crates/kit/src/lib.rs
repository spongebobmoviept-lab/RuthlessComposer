//! The shared look and widgets of the native Composer. It knows nothing about controllers.
//!
//! Colours, sizes and fonts come from [`theme`] only. Lists are [`Tree`] and [`Table`], panes are
//! [`split`], everything that can be dragged goes through [`drag`]. See all of it with
//! `composer --gallery`.
pub mod about;
pub mod ask;
pub mod code;
pub mod controls;
pub mod dialog;
pub mod doc;
pub mod drag;
pub mod files;
pub mod gallery;
pub mod graph;
pub mod icon;
pub mod keys;
mod letters;
pub mod kind;
pub mod menu;
pub mod outside;
pub mod pan;
pub mod pickers;
pub mod progress;
pub mod props;
pub mod say;
pub mod scroll;
pub mod signin;
pub mod split;
pub mod states;
pub mod switch;
pub mod table;
pub mod tabs;
pub mod talk;
pub mod theme;
pub mod toast;
pub mod tree;
pub mod when;

pub use about::About;
pub use ask::AskBox;
pub use controls::*;
pub use dialog::Ask;
pub use doc::Doc;
pub use drag::Held;
pub use files::Files;
pub use icon::Icon;
pub use kind::{Facts, Kind};
pub use pickers::Item;
pub use progress::Progress;
pub use props::{Change, Prop, Props};
pub use say::same_name;
pub use scroll::scroll;
pub use split::{Size, pane};
pub use switch::Waits;
pub use table::{Column, Table};
pub use tabs::{tabs, tabs_with};
pub use theme::{colors, sizes};
pub use tree::{Node, Place, Tree};

/// Call once at the end of every frame: draws what is held and the messages.
pub fn end_frame(ctx: &egui::Context) { toast::end_frame(ctx); drag::end_frame(ctx) }
