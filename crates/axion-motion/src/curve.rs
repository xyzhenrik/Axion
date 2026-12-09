//! `UnitCurve`: easing curves from 0 to 1 (SwiftUI `UnitCurve`, `Animation.easeIn` and friends).

/// A monotone-in-time progress curve with `f(0) = 0` and `f(1) = 1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnitCurve {
    Linear,
    /// CSS-style cubic Bezier through (0,0) and (1,1) with control points (x1,y1), (x2,y2).
    Bezier {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    },
    CircularEaseIn,
    CircularEaseOut,
    CircularEaseInOut,
}

impl UnitCurve {
    /// `Animation.easeIn`.
    pub const EASE_IN: Self = Self::Bezier { x1: 0.42, y1: 0.0, x2: 1.0, y2: 1.0 };
    /// `Animation.easeOut`.
    pub const EASE_OUT: Self = Self::Bezier { x1: 0.0, y1: 0.0, x2: 0.58, y2: 1.0 };
    /// `Animation.easeInOut`.
    pub const EASE_IN_OUT: Self = Self::Bezier { x1: 0.42, y1: 0.0, x2: 0.58, y2: 1.0 };

    /// Progress at normalised time `t` (clamped to 0..=1).
    pub fn eval(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::CircularEaseIn => 1.0 - (1.0 - t * t).max(0.0).sqrt(),
            Self::CircularEaseOut => (1.0 - (1.0 - t) * (1.0 - t)).max(0.0).sqrt(),
            Self::CircularEaseInOut => {
                if t < 0.5 {
                    0.5 * (1.0 - (1.0 - 4.0 * t * t).max(0.0).sqrt())
                } else {
                    let u = 2.0 * t - 2.0;
                    0.5 * ((1.0 - u * u).max(0.0).sqrt() + 1.0)
                }
            }
            Self::Bezier { x1, y1, x2, y2 } => {
                let bez = |a: f32, b: f32, s: f32| {
                    let m = 1.0 - s;
                    3.0 * m * m * s * a + 3.0 * m * s * s * b + s * s * s
                };
                // Solve x(s) = t: Newton with a bisection fallback.
                let mut s = t;
                for _ in 0..8 {
                    let err = bez(x1, x2, s) - t;
                    if err.abs() < 1e-6 {
                        return bez(y1, y2, s);
                    }
                    let m = 1.0 - s;
                    let d = 3.0 * m * m * x1 + 6.0 * m * s * (x2 - x1) + 3.0 * s * s * (1.0 - x2);
                    if d.abs() < 1e-6 {
                        break;
                    }
                    s = (s - err / d).clamp(0.0, 1.0);
                }
                let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
                s = t;
                for _ in 0..40 {
                    if bez(x1, x2, s) < t {
                        lo = s;
                    } else {
                        hi = s;
                    }
                    s = 0.5 * (lo + hi);
                }
                bez(y1, y2, s)
            }
        }
    }

    /// Slope `df/dt` at `t` (central difference; one-sided at the ends).
    pub fn derivative(self, t: f32) -> f32 {
        const H: f32 = 1e-3;
        let (a, b) = ((t - H).max(0.0), (t + H).min(1.0));
        if b <= a { 0.0 } else { (self.eval(b) - self.eval(a)) / (b - a) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [UnitCurve; 6] = [
        UnitCurve::Linear,
        UnitCurve::EASE_IN,
        UnitCurve::EASE_OUT,
        UnitCurve::EASE_IN_OUT,
        UnitCurve::CircularEaseIn,
        UnitCurve::CircularEaseOut,
    ];

    #[test]
    fn every_curve_runs_from_zero_to_one_monotonically() {
        for c in ALL.into_iter().chain([UnitCurve::CircularEaseInOut]) {
            assert!(c.eval(0.0).abs() < 1e-5 && (c.eval(1.0) - 1.0).abs() < 1e-5, "{c:?}");
            let mut last = 0.0;
            for i in 1..=100 {
                let v = c.eval(i as f32 / 100.0);
                assert!(v >= last - 1e-5, "{c:?} not monotone at {i}");
                last = v;
            }
        }
    }

    #[test]
    fn known_midpoints() {
        assert_eq!(UnitCurve::Linear.eval(0.25), 0.25);
        // CSS ease-in-out is symmetric about (0.5, 0.5).
        assert!((UnitCurve::EASE_IN_OUT.eval(0.5) - 0.5).abs() < 1e-4);
        // Circular: 1 - sqrt(1 - t²) at 0.6 is 0.2.
        assert!((UnitCurve::CircularEaseIn.eval(0.6) - 0.2).abs() < 1e-5);
        assert!((UnitCurve::CircularEaseOut.eval(0.4) - 0.8).abs() < 1e-5);
        assert!((UnitCurve::CircularEaseInOut.eval(0.5) - 0.5).abs() < 1e-5);
        // Ease-in starts slower than linear, ease-out faster.
        assert!(UnitCurve::EASE_IN.eval(0.2) < 0.2 && UnitCurve::EASE_OUT.eval(0.2) > 0.2);
        // CSS ease-in-out at 0.25 (published value ~0.1291).
        assert!((UnitCurve::EASE_IN_OUT.eval(0.25) - 0.129).abs() < 2e-3);
    }

    #[test]
    fn derivative_matches_slope() {
        assert!((UnitCurve::Linear.derivative(0.3) - 1.0).abs() < 1e-5);
        assert!(UnitCurve::EASE_IN_OUT.derivative(0.5) > 1.0);
        assert!(UnitCurve::EASE_IN.derivative(0.0) < 0.2);
    }
}
