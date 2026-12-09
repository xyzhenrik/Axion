//! `Transaction`: the context a state change happens in (SwiftUI's `Transaction`,
//! `withAnimation`, `withTransaction`), and the Reduce Motion hook.

use crate::animation::Animation;

/// When a completion fires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionCriteria {
    /// When the motion has visually arrived (a spring after its `duration`): SwiftUI's
    /// `.logicallyComplete`.
    Logical,
    /// When the animation is removed (fully settled or interrupted): `.removed`.
    Removed,
}

/// A completion request; `id` is the caller's token, handed back by `Animated::take_completed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completion {
    pub criteria: CompletionCriteria,
    pub id: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transaction {
    /// What to animate with; `None` snaps (changes outside `withAnimation`).
    pub animation: Option<Animation>,
    /// `Transaction.disablesAnimations`: wins over `animation`.
    pub disables_animations: bool,
    /// A continuous gesture drives this change (completion handlers are the caller's concern).
    pub continuous: bool,
    /// Seconds over which a spring's response/damping blend into the new spring when it replaces
    /// one mid-flight (smoothstep). 0 (SwiftUI's default) switches at once.
    pub blend_duration: f32,
    pub completion: Option<Completion>,
}

impl Default for Transaction {
    fn default() -> Self {
        Self {
            animation: None,
            disables_animations: false,
            continuous: false,
            blend_duration: 0.0,
            completion: None,
        }
    }
}

impl Transaction {
    /// `withAnimation(animation)`.
    pub fn animated(animation: Animation) -> Self {
        Self { animation: Some(animation), ..Self::default() }
    }

    /// A transaction that never animates.
    pub fn disabled() -> Self {
        Self { disables_animations: true, ..Self::default() }
    }

    pub fn blend(mut self, seconds: f32) -> Self {
        self.blend_duration = seconds.max(0.0);
        self
    }

    pub fn on_complete(mut self, criteria: CompletionCriteria, id: u64) -> Self {
        self.completion = Some(Completion { criteria, id });
        self
    }
}

/// The one place an animation can be turned off or rescaled before it runs. WP4 extends it in
/// `axion-ui` (crossfade replacement, flat mode); this is the core hook.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionPolicy {
    /// Reduce Motion: every animation resolves to nothing, so values land instantly.
    pub reduce_motion: bool,
    /// Global time scale (`motion.speed`).
    pub speed: f32,
}

impl Default for MotionPolicy {
    fn default() -> Self {
        Self { reduce_motion: false, speed: 1.0 }
    }
}

impl MotionPolicy {
    /// The animation to actually run, or `None` to snap.
    pub fn resolve(&self, animation: &Animation, tx: &Transaction) -> Option<Animation> {
        if tx.disables_animations || self.reduce_motion {
            return None;
        }
        if (self.speed - 1.0).abs() > 1e-6 {
            return Some(animation.clone().speed(self.speed));
        }
        Some(animation.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_resolves_per_flag() {
        let a = Animation::smooth();
        let tx = Transaction::animated(a.clone());
        assert_eq!(MotionPolicy::default().resolve(&a, &tx), Some(a.clone()));
        assert_eq!(MotionPolicy { reduce_motion: true, speed: 1.0 }.resolve(&a, &tx), None);
        assert_eq!(
            MotionPolicy::default().resolve(&a, &Transaction { disables_animations: true, ..tx.clone() }),
            None
        );
        assert_eq!(MotionPolicy { reduce_motion: false, speed: 2.0 }.resolve(&a, &tx), Some(a.speed(2.0)));
    }
}
