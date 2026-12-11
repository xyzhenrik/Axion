//! Axion's icon set: our own artwork, drawn in `custom.txt` in the weights regular, bold and fill
//! and turned into path tables by `cargo run -p axion-icons --bin gen-icons` (checked in as
//! `src/generated.rs`), plus the window buttons' glyphs. The crate has no rendering code: the
//! compositor rasterizes the paths.

#[rustfmt::skip]
mod generated;
mod replace;

pub use generated::{Icon, Shape};
pub use replace::ALIASES;

/// The side of the box every filled outline (`Shape::Fill`) is drawn in.
pub const OUTLINE_BOX: f32 = 256.0;
/// The side of the box the window button glyphs are drawn in.
pub const CUSTOM_BOX: f32 = 24.0;

/// The icon weights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Weight {
    #[default]
    Regular,
    Bold,
    /// Selected or toggled states (a bookmarked star, play and pause in the player).
    Fill,
}

impl Weight {
    pub const ALL: [Weight; 3] = [Weight::Regular, Weight::Bold, Weight::Fill];
}

/// One filled outline in the 256-unit box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlyphPath {
    /// SVG path data (all of the icon's outlines joined).
    pub d: &'static str,
    /// Fill rule: even-odd if set, else non-zero.
    pub even_odd: bool,
}
