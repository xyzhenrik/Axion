//! Icons as coverage masks in a [`MaskAtlas`]: the outlines and window-button glyphs from the
//! `axion-icons` path tables, rasterised with tiny-skia at the exact pixel size they are
//! drawn at, once per (icon, weight, px size). A new display scale simply asks for new sizes.

use std::collections::HashMap;

use axion_icons::{CUSTOM_BOX, Icon, OUTLINE_BOX, Shape, Weight};

use crate::atlas::{AtlasSlot, MaskAtlas};

/// Starting and largest side of the icon atlas (texels).
const ATLAS_SIDE: u32 = 256;
const ATLAS_MAX_SIDE: u32 = 2048;
/// Icons larger than this (px) are drawn at this size and scaled.
pub const MAX_ICON_PX: u32 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct IconKey {
    icon: Icon,
    weight: Weight,
    px: u32,
    /// Clockwise turn in steps of `TURN_STEP` degrees, 0 up to a whole turn.
    turn: u16,
}

/// Turned icons (a skip arrow going round) are rasterised in steps of this many degrees.
const TURN_STEP: f32 = 4.0;

/// Rasterised icons, packed into one atlas.
pub struct IconCache {
    atlas: MaskAtlas,
    slots: HashMap<IconKey, Option<AtlasSlot>>,
    generation: u64,
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new()
    }
}

impl IconCache {
    pub fn new() -> Self {
        Self { atlas: MaskAtlas::new(ATLAS_SIDE, ATLAS_MAX_SIDE), slots: HashMap::new(), generation: 0 }
    }

    /// The pixel size an icon drawn `side` px large is rasterised at.
    pub fn raster_px(side: f32) -> u32 {
        (side.round().max(1.0) as u32).min(MAX_ICON_PX)
    }

    /// The icon's slot at `px` × `px`, rasterising it on first use. `None` for an icon that has
    /// no outline (or cannot be placed).
    pub fn get(&mut self, icon: Icon, weight: Weight, px: u32) -> Option<AtlasSlot> {
        self.get_turned(icon, weight, px, 0.0)
    }

    /// Like [`IconCache::get`], the icon turned `degrees` clockwise about its centre (in steps
    /// of 4 degrees; any number of turns).
    pub fn get_turned(&mut self, icon: Icon, weight: Weight, px: u32, degrees: f32) -> Option<AtlasSlot> {
        if self.atlas.generation() != self.generation {
            self.slots.clear();
            self.generation = self.atlas.generation();
        }
        let steps = (360.0 / TURN_STEP) as i64;
        let turn = if degrees.is_finite() { (degrees / TURN_STEP).round() as i64 } else { 0 };
        let turn = turn.rem_euclid(steps) as u16;
        let key = IconKey { icon, weight, px: px.clamp(1, MAX_ICON_PX), turn };
        if let Some(slot) = self.slots.get(&key) {
            return *slot;
        }
        let slot = rasterize_turned(icon, weight, key.px, f32::from(key.turn) * TURN_STEP).and_then(|mask| {
            let slot = self.atlas.allocate(key.px, key.px)?;
            self.atlas.write(slot, &mask);
            Some(slot)
        });
        if self.atlas.generation() != self.generation {
            // The atlas started over to make room: only this slot is valid.
            self.slots.clear();
            self.generation = self.atlas.generation();
        }
        self.slots.insert(key, slot);
        slot
    }

    pub fn atlas(&self) -> &MaskAtlas {
        &self.atlas
    }

    pub fn atlas_mut(&mut self) -> &mut MaskAtlas {
        &mut self.atlas
    }
}

/// An SVG path scaled by `scale` as a tiny-skia path.
fn skia_path(d: &str, scale: f64) -> Option<tiny_skia::Path> {
    let path = kurbo::BezPath::from_svg(d).ok()?;
    let mut builder = tiny_skia::PathBuilder::new();
    let p = |pt: kurbo::Point| ((pt.x * scale) as f32, (pt.y * scale) as f32);
    for el in path.elements() {
        match *el {
            kurbo::PathEl::MoveTo(a) => {
                let (x, y) = p(a);
                builder.move_to(x, y);
            }
            kurbo::PathEl::LineTo(a) => {
                let (x, y) = p(a);
                builder.line_to(x, y);
            }
            kurbo::PathEl::QuadTo(a, b) => {
                let ((x1, y1), (x, y)) = (p(a), p(b));
                builder.quad_to(x1, y1, x, y);
            }
            kurbo::PathEl::CurveTo(a, b, c) => {
                let ((x1, y1), (x2, y2), (x, y)) = (p(a), p(b), p(c));
                builder.cubic_to(x1, y1, x2, y2, x, y);
            }
            kurbo::PathEl::ClosePath => builder.close(),
        }
    }
    builder.finish()
}

/// The icon as `px` × `px` coverage values.
pub fn rasterize(icon: Icon, weight: Weight, px: u32) -> Option<Vec<u8>> {
    rasterize_turned(icon, weight, px, 0.0)
}

/// The icon turned `degrees` clockwise about its centre, as `px` × `px` coverage values.
pub fn rasterize_turned(icon: Icon, weight: Weight, px: u32, degrees: f32) -> Option<Vec<u8>> {
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    paint.anti_alias = true;
    let half = px as f32 / 2.0;
    let identity = if degrees == 0.0 {
        tiny_skia::Transform::identity()
    } else {
        tiny_skia::Transform::from_rotate_at(degrees, half, half)
    };
    let stroke = |width_units: f32, scale: f64| tiny_skia::Stroke {
        width: width_units * scale as f32,
        line_cap: tiny_skia::LineCap::Round,
        line_join: tiny_skia::LineJoin::Round,
        ..Default::default()
    };
    let side = f64::from(px);
    match icon.shape(weight) {
        Shape::Fill(glyph) => {
            let path = skia_path(glyph.d, side / f64::from(OUTLINE_BOX))?;
            let rule =
                if glyph.even_odd { tiny_skia::FillRule::EvenOdd } else { tiny_skia::FillRule::Winding };
            pixmap.fill_path(&path, &paint, rule, identity, None);
        }
        Shape::Stroke { d, width } => {
            let scale = side / f64::from(CUSTOM_BOX);
            let path = skia_path(d, scale)?;
            pixmap.stroke_path(&path, &paint, &stroke(width, scale), identity, None);
        }
        Shape::Solid { d, rounding } => {
            let scale = side / f64::from(CUSTOM_BOX);
            let path = skia_path(d, scale)?;
            pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, identity, None);
            pixmap.stroke_path(&path, &paint, &stroke(rounding, scale), identity, None);
        }
    }
    Some(pixmap.pixels().iter().map(|p| p.alpha()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_rasterised_once_per_size() {
        let mut cache = IconCache::new();
        let a = cache.get(Icon::Plus, Weight::Regular, 20).unwrap();
        assert_eq!((a.w, a.h), (20, 20));
        assert_eq!(cache.get(Icon::Plus, Weight::Regular, 20), Some(a));
        let b = cache.get(Icon::Plus, Weight::Regular, 40).unwrap();
        assert_ne!(a, b);
        let c = cache.get(Icon::Plus, Weight::Bold, 20).unwrap();
        assert_ne!(a, c);
        // Something was drawn.
        let atlas = cache.atlas();
        let w = atlas.size()[0] as usize;
        let covered = (0..a.h as usize)
            .flat_map(|y| (0..a.w as usize).map(move |x| (x, y)))
            .filter(|&(x, y)| atlas.pixels()[(a.y as usize + y) * w + a.x as usize + x] > 128)
            .count();
        assert!(covered > 20, "{covered}");
    }

    #[test]
    fn every_icon_rasterises() {
        for icon in Icon::ALL {
            for weight in Weight::ALL {
                assert!(rasterize(*icon, weight, 24).is_some(), "{icon:?} {weight:?}");
            }
        }
    }
}
