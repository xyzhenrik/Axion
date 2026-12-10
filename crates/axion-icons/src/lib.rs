//! Axion's icon set: [Phosphor](https://phosphoricons.com) icons (MIT, see `THIRD_PARTY_LICENSES`)
//! in the weights regular, bold and fill, vendored under `svg/` and turned into path tables by
//! `cargo run -p axion-icons --bin gen-icons` (checked in as `src/generated.rs`). The glyphs that
//! carry the browser's look (sidebar, share, back, reload, ...) and the window buttons' are our
//! own artwork from `custom.txt`. The crate has no rendering code: the compositor rasterizes the
//! paths.

#[rustfmt::skip]
mod generated;
mod replace;

pub use generated::{Icon, Shape};
pub use replace::LEGACY;

/// The side of the box every Phosphor path is drawn in.
pub const PHOSPHOR_BOX: f32 = 256.0;
/// The side of the box the window button glyphs are drawn in.
pub const CUSTOM_BOX: f32 = 24.0;

/// Phosphor's weights as Axion uses them.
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

/// One filled outline in Phosphor's 256-unit box (hero glyphs are generated into the same box).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlyphPath {
    /// SVG path data (all of the icon's outlines joined).
    pub d: &'static str,
    /// Fill rule: even-odd when the SVG said so, else non-zero.
    pub even_odd: bool,
}
