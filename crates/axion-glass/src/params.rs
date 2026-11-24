use bytemuck::{Pod, Zeroable};
use glam::Vec2;

/// Groups one glass pass can connect (index 0 of the table is "no group"); extra groups in a
/// pass stay unconnected.
pub const MAX_GROUPS: usize = 15;

/// Look of the glass material. Every field maps to a user setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassParams {
    /// Maximum refraction displacement at the rim, in pixels. Negative flips the lens.
    pub refraction: f32,
    /// Width of the curved bezel in pixels; inside it the glass is flat and undistorted.
    pub bezel_width: f32,
    /// Chromatic dispersion: 0 = none, 0.3 = clearly visible colour fringes at the rim.
    pub dispersion: f32,
    /// 0 = perfectly clear glass, 1 = fully frosted (blurred backdrop).
    pub frost: f32,
    /// Blur radius of the frosted backdrop, in pixels.
    pub blur_radius: f32,
    /// Tint colour (linear RGB) and its strength in `a`.
    pub tint: [f32; 4],
    /// Strength of the specular rim highlight.
    pub rim: f32,
    /// Strength of the drop shadow.
    pub shadow: f32,
    /// How far the drop shadow is shifted downwards, in pixels.
    pub shadow_dy: f32,
    /// A 1 px hairline just inside the edge: colour and strength (`a`, 0 = none). Light glass
    /// has a dark one, dark glass a faint dark one: the edge of a frosted sheet.
    pub hairline: [f32; 4],
    /// Direction the light comes from, in screen space (y down).
    pub light_dir: Vec2,
}

impl Default for GlassParams {
    fn default() -> Self {
        Self {
            refraction: 30.0,
            bezel_width: 22.0,
            dispersion: 0.25,
            frost: 0.3,
            blur_radius: 18.0,
            tint: [1.0, 1.0, 1.0, 0.06],
            rim: 0.55,
            shadow: 0.4,
            shadow_dy: 8.0,
            hairline: [0.0; 4],
            light_dir: Vec2::new(-0.55, -0.85),
        }
    }
}

impl GlassParams {
    /// Dark-mode default: glass darkens the backdrop slightly instead of brightening it.
    pub fn dark() -> Self {
        Self { tint: [0.02, 0.02, 0.03, 0.18], rim: 0.4, ..Self::default() }
    }
}

/// GPU layout of the parameters; must match `Params` in `glass.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct ParamsUniform {
    pub tint: [f32; 4],
    pub resolution: [f32; 2],
    pub light_dir: [f32; 2],
    pub refraction: f32,
    pub bezel: f32,
    pub dispersion: f32,
    pub rim: f32,
    pub shadow: f32,
    pub frost: f32,
    pub shape_count: u32,
    /// 1 when some shape has its own tint strength, a glow or is a bridge (the shader blends
    /// the tint only then).
    pub own_tints: u32,
    pub shadow_dy: f32,
    pub _pad: [f32; 3],
    pub hairline: [f32; 4],
    /// Fillet of each dense group (index 0 = solo = 0), packed four to a vector.
    pub group_k: [[f32; 4]; 4],
}

impl ParamsUniform {
    pub fn new(
        params: &GlassParams,
        resolution: [f32; 2],
        shape_count: u32,
        own_tints: bool,
        group_k: [f32; MAX_GROUPS + 1],
    ) -> Self {
        let mut packed = [[0.0; 4]; 4];
        for (i, k) in group_k.iter().enumerate() {
            packed[i / 4][i % 4] = k.max(0.0);
        }
        Self {
            tint: params.tint,
            resolution,
            light_dir: params.light_dir.normalize_or(Vec2::NEG_Y).to_array(),
            refraction: params.refraction,
            bezel: params.bezel_width.max(1.0),
            dispersion: params.dispersion,
            rim: params.rim,
            shadow: params.shadow,
            frost: params.frost.clamp(0.0, 1.0),
            shape_count,
            own_tints: own_tints as u32,
            shadow_dy: params.shadow_dy.clamp(0.0, crate::bounds::SHADOW_DY_MAX),
            _pad: [0.0; 3],
            hairline: params.hairline,
            group_k: packed,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn params_layout_is_160_bytes() {
        assert_eq!(std::mem::size_of::<super::ParamsUniform>(), 160);
    }
}
