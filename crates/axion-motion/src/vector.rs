//! `VectorArithmetic`: what an animation can interpolate (SwiftUI's protocol of the same name).

use std::fmt::Debug;

use glam::Vec2;

/// A value with vector-space arithmetic. Springs, curves and velocities all live in it.
pub trait VectorArithmetic: Copy + PartialEq + Debug {
    fn zero() -> Self;
    fn add(self, other: Self) -> Self;
    fn sub(self, other: Self) -> Self;
    fn scale(self, k: f32) -> Self;
    fn dot(self, other: Self) -> f32;

    /// Squared magnitude (SwiftUI's `magnitudeSquared`).
    fn mag2(self) -> f32 {
        self.dot(self)
    }
    fn magnitude(self) -> f32 {
        self.mag2().sqrt()
    }
    fn is_finite(self) -> bool {
        self.mag2().is_finite()
    }
    /// `self + (to - self) * t`.
    fn lerp(self, to: Self, t: f32) -> Self {
        self.add(to.sub(self).scale(t))
    }
}

impl VectorArithmetic for f32 {
    fn zero() -> Self {
        0.0
    }
    fn add(self, o: Self) -> Self {
        self + o
    }
    fn sub(self, o: Self) -> Self {
        self - o
    }
    fn scale(self, k: f32) -> Self {
        self * k
    }
    fn dot(self, o: Self) -> f32 {
        self * o
    }
}

impl VectorArithmetic for Vec2 {
    fn zero() -> Self {
        Vec2::ZERO
    }
    fn add(self, o: Self) -> Self {
        self + o
    }
    fn sub(self, o: Self) -> Self {
        self - o
    }
    fn scale(self, k: f32) -> Self {
        self * k
    }
    fn dot(self, o: Self) -> f32 {
        Vec2::dot(self, o)
    }
}

/// A rectangle as four animatable numbers (origin and size, two paired vectors).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
}

impl VectorArithmetic for Rect {
    fn zero() -> Self {
        Self::default()
    }
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.w + o.w, self.h + o.h)
    }
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.w - o.w, self.h - o.h)
    }
    fn scale(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k, self.w * k, self.h * k)
    }
    fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.w * o.w + self.h * o.h
    }
}

/// A colour in OKLab plus alpha: interpolating it passes through perceptually even steps
/// instead of the muddy midpoints of sRGB.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub l: f32,
    pub a: f32,
    pub b: f32,
    pub alpha: f32,
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

impl Color {
    /// From non-premultiplied sRGB channels in 0..=1 (Ottosson's OKLab matrices).
    pub fn from_srgb(rgba: [f32; 4]) -> Self {
        let [r, g, b] = [rgba[0], rgba[1], rgba[2]].map(srgb_to_linear);
        let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        Self {
            l: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            a: 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            b: 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
            alpha: rgba[3],
        }
    }

    /// Back to sRGB, clamped to the gamut.
    pub fn to_srgb(self) -> [f32; 4] {
        let l = (self.l + 0.396_337_78 * self.a + 0.215_803_76 * self.b).powi(3);
        let m = (self.l - 0.105_561_35 * self.a - 0.063_854_17 * self.b).powi(3);
        let s = (self.l - 0.089_484_18 * self.a - 1.291_485_5 * self.b).powi(3);
        let r = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_93 * s;
        let g = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s;
        let b = -0.004_196_086 * l - 0.703_418_6 * m + 1.707_614_7 * s;
        let [r, g, b] = [r, g, b].map(|c| linear_to_srgb(c.clamp(0.0, 1.0)));
        [r, g, b, self.alpha]
    }
}

impl VectorArithmetic for Color {
    fn zero() -> Self {
        Self::default()
    }
    fn add(self, o: Self) -> Self {
        Self { l: self.l + o.l, a: self.a + o.a, b: self.b + o.b, alpha: self.alpha + o.alpha }
    }
    fn sub(self, o: Self) -> Self {
        Self { l: self.l - o.l, a: self.a - o.a, b: self.b - o.b, alpha: self.alpha - o.alpha }
    }
    fn scale(self, k: f32) -> Self {
        Self { l: self.l * k, a: self.a * k, b: self.b * k, alpha: self.alpha * k }
    }
    fn dot(self, o: Self) -> f32 {
        self.l * o.l + self.a * o.a + self.b * o.b + self.alpha * o.alpha
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_round_trips_through_oklab() {
        for c in [[1.0, 0.0, 0.0, 1.0], [0.2, 0.5, 0.9, 0.5], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 1.0]] {
            let back = Color::from_srgb(c).to_srgb();
            for i in 0..4 {
                assert!((back[i] - c[i]).abs() < 2e-3, "{c:?} -> {back:?}");
            }
        }
        // Anchors: sRGB white is L = 1 in OKLab, black is 0.
        assert!((Color::from_srgb([1.0, 1.0, 1.0, 1.0]).l - 1.0).abs() < 1e-3);
        assert!(Color::from_srgb([0.0, 0.0, 0.0, 1.0]).l.abs() < 1e-6);
    }

    #[test]
    fn arithmetic_is_a_vector_space() {
        let r = Rect::new(1.0, 2.0, 3.0, 4.0);
        assert_eq!(r.lerp(Rect::new(3.0, 4.0, 5.0, 6.0), 0.5), Rect::new(2.0, 3.0, 4.0, 5.0));
        assert_eq!(r.sub(r), Rect::zero());
        assert_eq!(Vec2::new(3.0, 4.0).magnitude(), 5.0);
        assert_eq!(2.0_f32.lerp(4.0, 0.25), 2.5);
        let c = Color::from_srgb([1.0, 0.0, 0.0, 1.0]);
        assert_eq!(c.scale(0.0), Color::zero());
    }
}
