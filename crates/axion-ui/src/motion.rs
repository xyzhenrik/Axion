//! Named animations and the motion policy.
//!
//! UI code never builds a spring inline: it asks for an [`Anim`] token and the config
//! (`motion.curves.*` and the older `motion.*` keys the tokens are derived from) says what it is.
//! This is the one file of the crate that constructs `Animation`s (the `no_inline_animation_literals`
//! lint allows it). The [`Ui::resolve`] policy then shapes the animation for the property it
//! moves: flat mode, Reduce Motion and `motion.speed` are applied here and nowhere else.

use axion_config::{CurveKind, CurveSpec};
use axion_motion::{Animation, MotionPolicy, Spring, Transaction};

use super::*;

/// A named animation. Each maps to a config key (see [`Ui::animation`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Anim {
    /// `motion.curves.smooth` (`.smooth`).
    Smooth,
    /// `motion.curves.snappy` (`.snappy`).
    Snappy,
    /// `motion.curves.bouncy` (`.bouncy`).
    Bouncy,
    /// `motion.curves.interactive` (`.interactiveSpring`).
    Interactive,
    /// `motion.curves.sheet_present`: a surface growing out of its origin.
    SheetPresent,
    /// `motion.curves.sheet_dismiss`: ... and back into it.
    SheetDismiss,
    /// `motion.curves.reduced_feedback`: press and knob motion under Reduce Motion.
    ReducedFeedback,
    /// `motion.feel.press_down`: a pressed round button swelling.
    PressDown,
    /// `motion.feel.hold_pill_ms`: a held pill creeping to its size.
    PressPill,
    /// `motion.feel.press_release`: springing back after the release.
    PressRelease,
    /// `motion.feel.jelly`: a stretched glass settling.
    Jelly,
    /// `motion.feel.lens_fill_response`: the lens fill and glow of a held button.
    LensFill,
    /// `motion.switch`: a switch or slider knob travelling.
    KnobSettle,
    /// `glass.sheet_cover_ms`: a sheet turning into a solid card under a popup.
    Cover,
    /// `motion.reduce_response`: the short fade used instead of movement.
    Crossfade,
}

/// What a property is, which decides what the policy does to its animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Prop {
    /// Position, size, scale, offset, rotation: movement. Reduce Motion lands it at once.
    Layout,
    /// Opacity and tint: Reduce Motion turns the movement into a short crossfade.
    Opacity,
    /// A press or a knob answering the pointer: it stays under Reduce Motion, on a short
    /// critically damped spring.
    Feedback,
    /// Decorative glass motion (stretch, lift, jelly): none under Reduce Motion or in flat mode.
    Decorative,
}

/// `spec` as an `Animation`.
fn curve_animation(spec: CurveSpec) -> Animation {
    let spring = Spring::new(spec.duration, spec.bounce);
    match spec.kind {
        CurveKind::Spring => Animation::Spring(spring),
        CurveKind::Interactive => Animation::Interactive(spring),
        CurveKind::Launched => Animation::launched(spring, spec.launch),
        CurveKind::Linear => Animation::linear(spec.duration),
        CurveKind::EaseIn => Animation::ease_in(spec.duration),
        CurveKind::EaseOut => Animation::ease_out(spec.duration),
        CurveKind::EaseInOut => Animation::ease_in_out(spec.duration),
    }
}

/// The same animation with every spring critically damped (nothing overshoots).
fn critical(animation: Animation) -> Animation {
    match animation {
        Animation::Spring(s) => Animation::Spring(s.critical()),
        Animation::Interactive(s) => Animation::Interactive(s.critical()),
        Animation::Launched { spring, launch } => Animation::Launched { spring: spring.critical(), launch },
        Animation::Delay(d, inner) => Animation::Delay(d, Box::new(critical(*inner))),
        Animation::Speed(f, inner) => Animation::Speed(f, Box::new(critical(*inner))),
        Animation::Repeat { count, autoreverses, inner } => {
            Animation::Repeat { count, autoreverses, inner: Box::new(critical(*inner)) }
        }
        curve @ Animation::Curve { .. } => curve,
    }
}

impl Ui {
    /// The animation behind a token, as configured (before the policy).
    pub fn animation(&self, token: Anim) -> Animation {
        let motion = &self.theme.config().motion;
        let curves = &motion.curves;
        match token {
            Anim::Smooth => curve_animation(curves.smooth),
            Anim::Snappy => curve_animation(curves.snappy),
            Anim::Bouncy => curve_animation(curves.bouncy),
            Anim::Interactive => curve_animation(curves.interactive),
            Anim::SheetPresent => curve_animation(curves.sheet_present),
            Anim::SheetDismiss => curve_animation(curves.sheet_dismiss),
            Anim::ReducedFeedback => curve_animation(curves.reduced_feedback),
            Anim::PressDown => {
                Animation::spring(motion.feel.press_down.duration, motion.feel.press_down.bounce)
            }
            Anim::PressRelease => {
                Animation::spring(motion.feel.press_release.duration, motion.feel.press_release.bounce)
            }
            Anim::Jelly => Animation::spring(motion.feel.jelly.duration, motion.feel.jelly.bounce),
            Anim::PressPill => {
                Animation::spring_response(axion_config::Feel::response_for(motion.feel.hold_pill_ms), 1.0)
            }
            Anim::LensFill => Animation::spring_response(motion.feel.lens_fill_response, 1.0),
            Anim::KnobSettle => Animation::spring_response(motion.switch.response, motion.switch.damping),
            Anim::Cover => {
                Animation::spring_response(self.theme.config().glass.sheet_cover_ms.max(0.0) / 1000.0, 1.0)
            }
            Anim::Crossfade => Animation::spring_response(motion.reduce_response, 1.0),
        }
    }

    /// The motion policy as the config sets it: `motion.speed` (a response multiplier: 0.5 is
    /// twice as fast) as the time scale of `axion_motion`'s policy. Reduce Motion and flat mode
    /// are handled by [`Ui::resolve`] because they depend on the property.
    pub fn motion_policy(&self) -> MotionPolicy {
        let speed = self.theme.config().motion.speed;
        MotionPolicy { reduce_motion: false, speed: 1.0 / speed.max(0.01) }
    }

    /// `animation` as it actually runs for a change of `prop`, or `None` to land at once:
    ///
    /// - a transaction that disables animations lands everything;
    /// - Reduce Motion: movement lands at once, opacity and tint crossfade (`motion.reduce_response`),
    ///   feedback (press, knob) takes `motion.curves.reduced_feedback`, decorative glass motion stops;
    /// - flat mode (no glass): decorative motion stops and every spring is critically damped;
    /// - `motion.speed` scales time (not under Reduce Motion, which has its own timings).
    pub fn resolve(&self, animation: &Animation, prop: Prop, tx: &Transaction) -> Option<Animation> {
        if tx.disables_animations {
            return None;
        }
        let config = self.theme.config();
        if config.glass.reduce_motion {
            return match prop {
                Prop::Layout | Prop::Decorative => None,
                Prop::Opacity => Some(self.animation(Anim::Crossfade)),
                Prop::Feedback => Some(self.animation(Anim::ReducedFeedback)),
            };
        }
        let mut animation = animation.clone();
        if self.theme.flat() {
            if prop == Prop::Decorative {
                return None;
            }
            animation = critical(animation);
        }
        self.motion_policy().resolve(&animation, tx)
    }

    /// A transaction that animates a change of `prop` with `token` under the policy (disabled if
    /// the policy lands it at once).
    pub fn tx(&self, token: Anim, prop: Prop) -> Transaction {
        let tx = Transaction::animated(self.animation(token));
        match self.resolve(&self.animation(token), prop, &tx) {
            Some(a) => Transaction::animated(a),
            None => Transaction::disabled(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ui_with(edit: impl FnOnce(&mut axion_config::Config)) -> Ui {
        let mut config = axion_config::Config::default();
        edit(&mut config);
        Ui::new(Theme::new(&config, false), 1.0)
    }

    #[test]
    fn default_tokens_are_swiftuis_presets() {
        let ui = ui_with(|_| {});
        assert_eq!(ui.animation(Anim::Smooth), Animation::smooth());
        assert_eq!(ui.animation(Anim::Snappy), Animation::snappy());
        assert_eq!(ui.animation(Anim::Bouncy), Animation::bouncy());
        let Animation::Interactive(s) = ui.animation(Anim::Interactive) else { panic!("interactive") };
        let apple = Spring::INTERACTIVE;
        assert!((s.response() - apple.response()).abs() < 1e-4);
        assert!((s.damping_ratio() - apple.damping_ratio()).abs() < 1e-3);
        assert_eq!(
            ui.animation(Anim::SheetPresent),
            Animation::launched(Spring::EMERGE, 1.0),
            "EMERGE: 0.45 s, no bounce, full launch"
        );
        assert_eq!(ui.animation(Anim::SheetDismiss), Animation::launched(Spring::RECEDE, 1.0));
    }

    #[test]
    fn a_config_curve_changes_the_token() {
        let ui = ui_with(|c| c.motion.curves.smooth = CurveSpec { duration: 0.8, ..CurveSpec::default() });
        assert_eq!(ui.animation(Anim::Smooth), Animation::spring(0.8, 0.0));
        let ui = ui_with(|c| {
            c.motion.curves.smooth =
                CurveSpec { kind: CurveKind::EaseInOut, duration: 0.3, ..CurveSpec::default() }
        });
        assert_eq!(ui.animation(Anim::Smooth), Animation::ease_in_out(0.3));
    }

    #[test]
    fn policy_normal_mode_keeps_the_animation_and_scales_time_by_speed() {
        let ui = ui_with(|_| {});
        let a = ui.animation(Anim::Snappy);
        let tx = Transaction::animated(a.clone());
        assert_eq!(ui.resolve(&a, Prop::Layout, &tx), Some(a.clone()));
        let fast = ui_with(|c| c.motion.speed = 0.5);
        assert_eq!(fast.resolve(&a, Prop::Layout, &tx), Some(a.clone().speed(2.0)), "0.5 = twice as fast");
        assert_eq!(ui.resolve(&a, Prop::Layout, &Transaction::disabled()), None);
    }

    #[test]
    fn policy_reduce_motion_lands_movement_and_crossfades_opacity() {
        let ui = ui_with(|c| c.glass.reduce_motion = true);
        let a = ui.animation(Anim::Bouncy);
        let tx = Transaction::animated(a.clone());
        assert_eq!(ui.resolve(&a, Prop::Layout, &tx), None, "position and scale land at once");
        assert_eq!(ui.resolve(&a, Prop::Decorative, &tx), None);
        assert_eq!(ui.resolve(&a, Prop::Opacity, &tx), Some(ui.animation(Anim::Crossfade)));
        let Some(Animation::Spring(fade)) = ui.resolve(&a, Prop::Opacity, &tx) else { panic!("crossfade") };
        assert!(fade.bounce.abs() < 1e-6, "the crossfade never overshoots");
        assert_eq!(ui.resolve(&a, Prop::Feedback, &tx), Some(ui.animation(Anim::ReducedFeedback)));
    }

    #[test]
    fn policy_flat_mode_has_no_glass_springs() {
        let ui = ui_with(|c| c.glass.style = axion_config::GlassStyle::Flat);
        let a = ui.animation(Anim::Bouncy);
        let tx = Transaction::animated(a.clone());
        assert_eq!(ui.resolve(&a, Prop::Decorative, &tx), None, "no jelly, lift or stretch");
        let Some(Animation::Spring(s)) = ui.resolve(&a, Prop::Layout, &tx) else { panic!("spring") };
        assert!(s.bounce.abs() < 1e-6 && s.duration == 0.5, "same timing, critically damped: {s:?}");
        let launched = ui.animation(Anim::SheetPresent);
        assert!(matches!(
            ui.resolve(&launched, Prop::Layout, &Transaction::animated(launched.clone())),
            Some(Animation::Launched { .. })
        ));
    }
}
