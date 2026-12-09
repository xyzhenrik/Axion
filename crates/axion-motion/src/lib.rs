//! SwiftUI-equivalent animation core (leaf crate: no wgpu, no UI).
//!
//! - [`Spring`]: `Spring(duration:bounce:)`, solved in closed form.
//! - [`Animation`]: smooth/snappy/bouncy/spring/interpolating/easing/linear plus delay, speed, repeat.
//! - [`Animated<T>`]: interruptible value with velocity-preserving retargeting and response blend.
//! - [`Transaction`] / [`MotionPolicy`]: `withAnimation` context and the Reduce Motion hook.
//! - [`VectorArithmetic`]: `f32`, `Vec2`, [`Color`] (OKLab), [`Rect`].
//!
//! Behavioural spec: OpenSwiftUI (MIT, `Sources/OpenSwiftUICore/Animation`), re-derived analytically.

mod animated;
mod animation;
mod curve;
pub mod lint;
mod spring;
mod transaction;
mod vector;

pub use animated::Animated;
pub use animation::Animation;
pub use curve::UnitCurve;
pub use spring::{MAX_STIFFNESS, Spring};
pub use transaction::{Completion, CompletionCriteria, MotionPolicy, Transaction};
pub use vector::{Color, Rect, VectorArithmetic};
