//! What can be animated: `f32`, `Vec2`, [`Rect`] and [`Color`].

use std::fmt::Debug;

use glam::Vec2;

/// A value with vector-space arithmetic; springs and velocities live in it.
pub trait Animatable: Copy + PartialEq + Debug {
    const ZERO: Self;
    fn add(self, other: Self) -> Self;
    fn sub(self, other: Self) -> Self;
    fn scale(self, k: f32) -> Self;
    /// Largest absolute component (what settle detection compares).
    fn max_abs(self) -> f32;
}

impl Animatable for f32 {
    const ZERO: Self = 0.0;
    fn add(self, o: Self) -> Self {
        self + o
    }
    fn sub(self, o: Self) -> Self {
        self - o
    }
    fn scale(self, k: f32) -> Self {
        self * k
    }
    fn max_abs(self) -> f32 {
        self.abs()
    }
}

impl Animatable for Vec2 {
    const ZERO: Self = Vec2::ZERO;
    fn add(self, o: Self) -> Self {
        self + o
    }
    fn sub(self, o: Self) -> Self {
        self - o
    }
    fn scale(self, k: f32) -> Self {
        self * k
    }
    fn max_abs(self) -> f32 {
        self.abs().max_element()
    }
}

/// A rectangle as four animatable numbers (origin and size).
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

impl Animatable for Rect {
    const ZERO: Self = Self::new(0.0, 0.0, 0.0, 0.0);
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.w + o.w, self.h + o.h)
    }
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.w - o.w, self.h - o.h)
    }
    fn scale(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k, self.w * k, self.h * k)
    }
    fn max_abs(self) -> f32 {
        self.x.abs().max(self.y.abs()).max(self.w.abs()).max(self.h.abs())
    }
}

/// A colour in OKLab with premultiplied alpha: a blend passes through perceptually even steps,
/// and fading in from transparent does not pass through grey.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    l: f32,
    a: f32,
    b: f32,
    alpha: f32,
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

impl Color {
    /// From straight (not premultiplied) sRGB channels and alpha in `0..=1`.
    pub fn from_srgb(rgba: [f32; 4]) -> Self {
        let [r, g, b] = [rgba[0], rgba[1], rgba[2]].map(srgb_to_linear);
        let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        let alpha = rgba[3];
        Self {
            l: (0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s) * alpha,
            a: (1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s) * alpha,
            b: (0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s) * alpha,
            alpha,
        }
    }

    /// Straight sRGB, clamped to the gamut (a bouncing spring may overshoot it).
    pub fn to_srgb(self) -> [f32; 4] {
        if self.alpha <= 1e-6 {
            return [0.0; 4];
        }
        let (lab_l, a, b) = (self.l / self.alpha, self.a / self.alpha, self.b / self.alpha);
        let l = (lab_l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
        let m = (lab_l - 0.105_561_35 * a - 0.063_854_17 * b).powi(3);
        let s = (lab_l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
        let r = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_93 * s;
        let g = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s;
        let b = -0.004_196_086 * l - 0.703_418_6 * m + 1.707_614_7 * s;
        let [r, g, b] = [r, g, b].map(|c| linear_to_srgb(c.clamp(0.0, 1.0)));
        [r, g, b, self.alpha.min(1.0)]
    }
}

impl Animatable for Color {
    const ZERO: Self = Self { l: 0.0, a: 0.0, b: 0.0, alpha: 0.0 };
    fn add(self, o: Self) -> Self {
        Self { l: self.l + o.l, a: self.a + o.a, b: self.b + o.b, alpha: self.alpha + o.alpha }
    }
    fn sub(self, o: Self) -> Self {
        Self { l: self.l - o.l, a: self.a - o.a, b: self.b - o.b, alpha: self.alpha - o.alpha }
    }
    fn scale(self, k: f32) -> Self {
        Self { l: self.l * k, a: self.a * k, b: self.b * k, alpha: self.alpha * k }
    }
    fn max_abs(self) -> f32 {
        self.l.abs().max(self.a.abs()).max(self.b.abs()).max(self.alpha.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-3)
    }

    #[test]
    fn colour_round_trips() {
        for c in [[1.0, 0.0, 0.0, 1.0], [0.2, 0.5, 0.9, 0.5], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 0.1]] {
            let back = Color::from_srgb(c).to_srgb();
            assert!(close(back, c), "{c:?} -> {back:?}");
        }
    }

    #[test]
    fn fading_in_from_transparent_keeps_the_hue() {
        let white = Color::from_srgb([1.0, 1.0, 1.0, 1.0]);
        let half = Color::ZERO.add(white.sub(Color::ZERO).scale(0.5));
        assert!(close(half.to_srgb(), [1.0, 1.0, 1.0, 0.5]), "{:?}", half.to_srgb());
    }
}
