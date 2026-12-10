//! Popover, menu and sheet morphs (plan §4.3): shape animations, not image effects.
//!
//! The caller drives `progress` with a spring (`motion.morph_open` d 0.48 b 0.10 opening,
//! `motion.morph_close` closing, from the animation crate) and draws the anchor and the panel in
//! one container whose spacing comes from [`MorphFrame::spacing`]: during the first part of the
//! morph they smooth-union, which gives the "blob leaves the bar" look.

use crate::shape::Rect;

/// The geometry of one morph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Morph {
    /// The control the panel grows out of, and its corner radius (px).
    pub anchor: Rect,
    pub anchor_radius: f32,
    /// The panel at rest.
    pub panel: Rect,
    pub panel_radius: f32,
    /// Merge radius (px) between anchor and panel while they are joined.
    pub spacing: f32,
    /// Progress until which anchor and panel stay merged (spec: ≈ 0.4).
    pub merge_until: f32,
    /// Content fades in across this progress range (spec: from ≈ 0.35).
    pub content_from: f32,
    pub content_to: f32,
    /// How long the panel stays blob-like (round) before taking its own corner radius.
    pub round_until: f32,
}

impl Morph {
    pub fn new(anchor: Rect, anchor_radius: f32, panel: Rect, panel_radius: f32, spacing: f32) -> Self {
        Self {
            anchor,
            anchor_radius,
            panel,
            panel_radius,
            spacing,
            merge_until: 0.4,
            content_from: 0.35,
            content_to: 0.75,
            round_until: 0.85,
        }
    }

    /// The frame at `progress` (0 = at the anchor, 1 = open; a spring may overshoot slightly).
    /// With `reduce_motion` the panel cross-fades in place instead (lensing ramps with
    /// progress, no shape change).
    pub fn frame(&self, progress: f32, reduce_motion: bool) -> MorphFrame {
        if reduce_motion {
            let p = progress.clamp(0.0, 1.0);
            return MorphFrame {
                rect: self.panel,
                radius: self.panel_radius,
                spacing: 0.0,
                lensing: p,
                content_opacity: p,
            };
        }
        let p = progress.max(0.0);
        let rect = self.anchor.lerp(&self.panel, p);
        // Blob first: as round as the growing rectangle allows, then the panel's own corner.
        let round = 0.5 * rect.w.min(rect.h);
        let shape_t = smoothstep(0.0, self.round_until, p);
        let radius = (round + (self.panel_radius - round) * shape_t).clamp(0.0, round);
        let spacing = self.spacing * (1.0 - smoothstep(0.6 * self.merge_until, self.merge_until, p));
        MorphFrame {
            rect,
            radius,
            spacing,
            lensing: 1.0,
            content_opacity: smoothstep(self.content_from, self.content_to, p),
        }
    }
}

/// One frame of a morph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MorphFrame {
    /// The panel's glass rectangle and corner radius (px).
    pub rect: Rect,
    pub radius: f32,
    /// Container spacing for anchor + panel (0 once they separated).
    pub spacing: f32,
    /// Lensing ramp of the panel glass.
    pub lensing: f32,
    /// Opacity of the panel's content (rows, text).
    pub content_opacity: f32,
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn morph() -> Morph {
        Morph::new(Rect::new(100.0, 10.0, 36.0, 36.0), 18.0, Rect::new(60.0, 56.0, 240.0, 300.0), 14.0, 24.0)
    }

    #[test]
    fn starts_at_the_anchor_and_ends_at_the_panel() {
        let m = morph();
        let a = m.frame(0.0, false);
        assert_eq!(a.rect, m.anchor);
        assert_eq!(a.content_opacity, 0.0);
        assert!(a.spacing > 0.0);
        let b = m.frame(1.0, false);
        assert_eq!(b.rect, m.panel);
        assert!((b.radius - 14.0).abs() < 1e-4);
        assert_eq!(b.spacing, 0.0);
        assert_eq!(b.content_opacity, 1.0);
    }

    #[test]
    fn separates_after_merge_window() {
        let m = morph();
        assert!(m.frame(0.2, false).spacing > 0.0);
        assert_eq!(m.frame(0.41, false).spacing, 0.0);
        assert_eq!(m.frame(0.3, false).content_opacity, 0.0);
        assert!(m.frame(0.5, false).content_opacity > 0.0);
    }

    #[test]
    fn reduce_motion_cross_fades_in_place() {
        let m = morph();
        let f = m.frame(0.5, true);
        assert_eq!(f.rect, m.panel);
        assert_eq!(f.lensing, 0.5);
        assert_eq!(f.spacing, 0.0);
    }
}
