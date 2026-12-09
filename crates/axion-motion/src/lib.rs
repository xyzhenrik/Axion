//! SwiftUI-equivalent animation core (leaf crate: no wgpu, no UI).
//!
//! - [`Spring`]: `Spring(duration:bounce:)`, solved in closed form.
//! - [`Animation`]: smooth/snappy/bouncy/spring/interpolating/easing/linear plus delay, speed, repeat.
//! - [`Animated<T>`]: interruptible value with velocity-preserving retargeting and response blend.
//! - [`Transaction`] / [`MotionPolicy`]: `withAnimation` context and the Reduce Motion hook.
//! - [`DragGesture`], [`ScrollPhysics`], [`VelocityTracker`], rubber band and [`project`]: gestures.
//! - [`KeyframeTrack`] / [`Keyframes`], [`PhaseAnimator`], [`Timeline`]: scripted motion.
//! - [`VectorArithmetic`]: `f32`, `Vec2`, [`Color`] (OKLab), [`Rect`].
//!
//! Behavioural spec: OpenSwiftUI (MIT, `Sources/OpenSwiftUICore/Animation`), re-derived analytically.

mod animated;
mod animation;
mod curve;
mod fluid;
mod gesture;
mod keyframes;
pub mod lint;
mod phase;
mod scroll;
mod spring;
mod timeline;
mod transaction;
mod vector;

pub use animated::Animated;
pub use animation::Animation;
pub use curve::UnitCurve;
pub use fluid::{
    DECELERATION_FAST, DECELERATION_NORMAL, RUBBER_BAND_C, VelocityTracker, decay, decay_distance,
    drag_stretch, project, rubber_band, rubber_band_inverse, rubber_band_slope, rubber_band_vec,
    rubber_band_with,
};
pub use gesture::{DEFAULT_MINIMUM_DISTANCE, DragAxis, DragGesture, DragPhase, DragReport, DragValue};
pub use keyframes::{Keyframe, KeyframePlayer, KeyframeTrack, Keyframes};
pub use phase::PhaseAnimator;
pub use scroll::{ScrollConfig, ScrollPhysics, ScrollTarget, ViewAlignedLimit};
pub use spring::{MAX_STIFFNESS, Spring};
pub use timeline::{Schedule, Tick, Timeline};
pub use transaction::{Completion, CompletionCriteria, MotionPolicy, Transaction};
pub use vector::{Color, Rect, VectorArithmetic};
