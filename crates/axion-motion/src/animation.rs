//! `Animation`: how a value gets to its target (SwiftUI's `Animation`).

use crate::curve::UnitCurve;
use crate::spring::Spring;

#[derive(Clone, Debug, PartialEq)]
pub enum Animation {
    /// `.smooth` / `.snappy` / `.bouncy` / `.spring(..)` / `.interpolatingSpring(..)`.
    Spring(Spring),
    /// `.interactiveSpring`: same maths, marks a gesture follow (never blended).
    Interactive(Spring),
    /// `.linear`, `.easeIn`, `.timingCurve`...
    Curve { curve: UnitCurve, duration: f32 },
    /// `.delay(_)`: holds the value still for this many seconds first.
    Delay(f32, Box<Animation>),
    /// `.speed(_)`: plays faster (>1) or slower (<1).
    Speed(f32, Box<Animation>),
    /// `.repeatCount` / `.repeatForever`. `count` is the number of legs (a leg is one trip to the
    /// goal; with `autoreverses` the next leg goes back).
    Repeat { count: Option<u32>, autoreverses: bool, inner: Box<Animation> },
    /// A spring that leaves at `launch × ω0 × distance` instead of easing in from rest (surfaces
    /// opening and closing, `Spring::EMERGE`/`RECEDE` at launch 1).
    Launched { spring: Spring, launch: f32 },
}

impl Default for Animation {
    /// SwiftUI's default: `.spring(response: 0.55, dampingFraction: 0.825)`.
    fn default() -> Self {
        Self::Spring(Spring::response_damping(0.55, 0.825))
    }
}

impl Animation {
    pub fn smooth() -> Self {
        Self::Spring(Spring::SMOOTH)
    }
    pub fn snappy() -> Self {
        Self::Spring(Spring::SNAPPY)
    }
    pub fn bouncy() -> Self {
        Self::Spring(Spring::BOUNCY)
    }
    pub fn spring(duration: f32, bounce: f32) -> Self {
        Self::Spring(Spring::new(duration, bounce))
    }
    pub fn spring_response(response: f32, damping_fraction: f32) -> Self {
        Self::Spring(Spring::response_damping(response, damping_fraction))
    }
    pub fn interpolating_spring(mass: f32, stiffness: f32, damping: f32) -> Self {
        Self::Spring(Spring::mass_stiffness_damping(mass, stiffness, damping))
    }
    pub fn interactive_spring() -> Self {
        Self::Interactive(Spring::INTERACTIVE)
    }
    pub fn linear(duration: f32) -> Self {
        Self::Curve { curve: UnitCurve::Linear, duration }
    }
    pub fn ease_in(duration: f32) -> Self {
        Self::Curve { curve: UnitCurve::EASE_IN, duration }
    }
    pub fn ease_out(duration: f32) -> Self {
        Self::Curve { curve: UnitCurve::EASE_OUT, duration }
    }
    pub fn ease_in_out(duration: f32) -> Self {
        Self::Curve { curve: UnitCurve::EASE_IN_OUT, duration }
    }
    pub fn timing_curve(x1: f32, y1: f32, x2: f32, y2: f32, duration: f32) -> Self {
        Self::Curve { curve: UnitCurve::Bezier { x1, y1, x2, y2 }, duration }
    }
    pub fn launched(spring: Spring, launch: f32) -> Self {
        Self::Launched { spring, launch }
    }

    pub fn delay(self, seconds: f32) -> Self {
        Self::Delay(seconds, Box::new(self))
    }
    pub fn speed(self, factor: f32) -> Self {
        Self::Speed(factor, Box::new(self))
    }
    pub fn repeat_count(self, count: u32, autoreverses: bool) -> Self {
        Self::Repeat { count: Some(count), autoreverses, inner: Box::new(self) }
    }
    pub fn repeat_forever(self, autoreverses: bool) -> Self {
        Self::Repeat { count: None, autoreverses, inner: Box::new(self) }
    }

    /// Flattens the wrappers: delay and speed compose outside in (`.delay(1).speed(2)` waits 0.5 s
    /// of real time; `.speed(2).delay(1)` waits a full second). A repeat repeats the base only;
    /// a delay is paid once.
    pub(crate) fn plan(&self) -> Plan {
        let (mut delay, mut speed, mut repeat) = (0.0, 1.0_f32, None);
        let mut cur = self;
        loop {
            match cur {
                Self::Delay(d, inner) => {
                    delay += d.max(0.0) / speed;
                    cur = inner;
                }
                Self::Speed(s, inner) => {
                    speed *= s.max(1e-3);
                    cur = inner;
                }
                Self::Repeat { count, autoreverses, inner } => {
                    if repeat.is_none() {
                        repeat = Some(Repeat { count: *count, autoreverses: *autoreverses });
                    }
                    cur = inner;
                }
                Self::Spring(spring) | Self::Interactive(spring) => {
                    return Plan {
                        delay,
                        speed,
                        repeat,
                        base: Base::Spring { spring: *spring, launch: None },
                    };
                }
                Self::Launched { spring, launch } => {
                    return Plan {
                        delay,
                        speed,
                        repeat,
                        base: Base::Spring { spring: *spring, launch: Some(*launch) },
                    };
                }
                Self::Curve { curve, duration } => {
                    return Plan {
                        delay,
                        speed,
                        repeat,
                        base: Base::Curve { curve: *curve, duration: *duration },
                    };
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Repeat {
    pub count: Option<u32>,
    pub autoreverses: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Base {
    Spring { spring: Spring, launch: Option<f32> },
    Curve { curve: UnitCurve, duration: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plan {
    /// Real seconds to hold before the base starts.
    pub delay: f32,
    pub speed: f32,
    pub repeat: Option<Repeat>,
    pub base: Base,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_swiftuis() {
        let Animation::Spring(s) = Animation::default() else { panic!() };
        assert!((s.response() - 0.55).abs() < 1e-6);
        assert!((s.damping_ratio() - 0.825).abs() < 1e-6);
    }

    #[test]
    fn presets_use_the_documented_springs() {
        assert_eq!(Animation::smooth(), Animation::Spring(Spring::new(0.5, 0.0)));
        assert_eq!(Animation::snappy(), Animation::Spring(Spring::new(0.5, 0.15)));
        assert_eq!(Animation::bouncy(), Animation::Spring(Spring::new(0.5, 0.3)));
        assert_eq!(Animation::interactive_spring(), Animation::Interactive(Spring::INTERACTIVE));
    }

    #[test]
    fn delay_and_speed_compose_outside_in() {
        let a = Animation::linear(1.0).delay(1.0).speed(2.0).plan();
        assert_eq!((a.delay, a.speed), (0.5, 2.0));
        let b = Animation::linear(1.0).speed(2.0).delay(1.0).plan();
        assert_eq!((b.delay, b.speed), (1.0, 2.0));
    }

    #[test]
    fn repeat_wraps_the_base() {
        let p = Animation::linear(1.0).repeat_count(3, true).plan();
        assert_eq!(p.repeat, Some(Repeat { count: Some(3), autoreverses: true }));
        assert!(matches!(p.base, Base::Curve { .. }));
        assert_eq!(Animation::linear(1.0).repeat_forever(false).plan().repeat.unwrap().count, None);
    }
}
