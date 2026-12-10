//! Axion's motion core. A leaf crate: no wgpu, no UI, no config, no heap allocation.
//!
//! - [`Spring`]: Apple's duration/bounce spring, solved in closed form (exact at any frame time).
//! - [`Animated`]: a value (`f32`, `Vec2`, [`Rect`], [`Color`]) that moves towards a target and
//!   keeps its velocity when the target changes.
//! - [`MotionToken`] / [`MotionTable`]: the named motions of the design, overridable from config,
//!   with the [`ReduceMotion`] policy applied on resolve.
//! - [`VelocityTracker`] and [`RubberBand`]: what drags and scrolling need.

mod animated;
mod gesture;
mod motion;
mod spring;
mod value;

pub use animated::{Animated, DEFAULT_PRECISION};
pub use gesture::{DEFAULT_VELOCITY_WINDOW, RubberBand, VelocityTracker};
pub use motion::{Motion, MotionTable, MotionToken, ReduceMotion};
pub use spring::{Propagator, Spring};
pub use value::{Animatable, Color, Rect};
