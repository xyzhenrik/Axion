//! The controls (docs/macos plan §9, Phase C), one file each. [`common`] holds what they share.
//!
//! A control is a [`crate::Widget`] type, an `impl<M> Ui<M>` constructor and methods on
//! `Builder<'_, M, ThatWidget>`, all in its own file; nothing outside needs editing.

pub mod address_field;
pub mod alert;
pub mod button;
pub mod checkbox;
pub mod common;
pub mod editor;
pub mod empty_state;
pub mod form;
pub mod glass_group;
pub mod list;
pub mod media;
pub mod menu;
pub mod modal;
pub mod picker;
pub mod picture;
pub mod playlist;
pub mod popover;
pub mod popup;
pub mod progress;
pub mod radio;
pub mod scroll;
pub mod search_field;
pub mod segmented;
pub mod sheet;
pub mod sidebar;
pub mod slider;
pub mod split;
pub mod stepper;
pub mod switch;
pub mod text_field;
pub mod tiles;
pub mod tooltip;
pub mod window_buttons;
