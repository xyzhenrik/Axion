//! Axion's Liquid Glass renderer, modelled on macOS 27 "Golden Gate" (docs/macos plan §4).
//!
//! It knows nothing about widgets: callers describe each glass level as a [`GlassScene`] of
//! [`GlassShape`]s grouped in [`GlassContainer`]s, resolve [`GlassParams`] once per frame from
//! tokens, appearance, the Liquid Glass amount and accessibility, and draw each level over the
//! frame composed so far with [`Glass::draw_level`]. Glass samples everything below its level.
//!
//! The material follows Axion's neutral rule (spec §1.2): the backdrop is desaturated and mixed
//! toward a cool-neutral grey floor, with no colour spill, so glass over warm content never turns
//! brown. Shapes merge only inside one container (smooth union with the container's spacing).
//!
//! [`Style::Flat`] is the performance mode: [`Glass`] then never builds a pipeline or texture.

mod color;
mod flip;
mod morph;
mod params;
mod renderer;
mod shape;
mod timer;

pub use color::{
    chroma_u8, glass_material, linear_to_srgb, oklab, oklab_srgb, oklab_to_linear, rgb_u8, srgb_to_linear,
};
pub use flip::{FlipState, LumaStats};
pub use morph::{Morph, MorphFrame};
pub use params::{Accessibility, Appearance, FaceParams, GlassParams, GlassTokens, ShadowTokens};
pub use renderer::{
    BlurPlan, Dirty, LevelId, LevelReport, MAX_MEMBERS, Renderer, Target, renderers_built, sources,
};
pub use shape::{
    Arrow, ArrowEdge, ContainerId, Face, GlassClip, GlassContainer, GlassScene, GlassShape, Press, Rect,
    ShapeKind, Tint, Variant, continuous_corner,
};
pub use timer::{GpuTimer, TIMER_FEATURES};

/// Liquid (glass) or Flat (performance mode: no glass layers at all).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Liquid,
    Flat,
}

/// The compositor's handle on glass: builds the [`Renderer`] lazily on the first Liquid draw and
/// never in Flat mode.
#[derive(Default)]
pub struct Glass {
    renderer: Option<Renderer>,
}

impl Glass {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the pipelines exist (false until the first Liquid draw, and always in Flat mode).
    pub fn is_built(&self) -> bool {
        self.renderer.is_some()
    }

    /// The renderer, if built.
    pub fn renderer(&mut self) -> Option<&mut Renderer> {
        self.renderer.as_mut()
    }

    /// Drops the pipelines and caches (e.g. when switching to Flat mode).
    pub fn release(&mut self) {
        self.renderer = None;
    }

    /// Draws one glass level; in Flat mode does nothing and returns `None`. See
    /// [`Renderer::draw_level`].
    #[allow(clippy::too_many_arguments)]
    pub fn draw_level(
        &mut self,
        style: Style,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: Target<'_>,
        level: LevelId,
        scene: &GlassScene,
        params: &GlassParams,
        dirty: Dirty<'_>,
        timer: Option<&mut GpuTimer>,
    ) -> Option<LevelReport> {
        if style == Style::Flat || scene.is_empty() {
            return None;
        }
        let format = target.texture.format();
        if self.renderer.as_ref().is_none_or(|r| r.format() != format) {
            self.renderer = Some(Renderer::new(device, format));
        }
        self.renderer.as_mut()?.draw_level(device, queue, encoder, target, level, scene, params, dirty, timer)
    }

    /// See [`Renderer::after_submit`]; a no-op when nothing was built.
    pub fn after_submit(&mut self, device: &wgpu::Device) {
        if let Some(r) = self.renderer.as_mut() {
            r.after_submit(device);
        }
    }
}
