//! Glass optics: design tokens (spec §1.2, §1.3, §1.6) and the per-frame parameters resolved
//! from them, the appearance, the Liquid Glass amount and accessibility.
//!
//! The tokens are plain parameters: the config crate owns the user-facing keys and hands its
//! values in here. Defaults are the spec's numbers ([EST] values, tunable).

use crate::color::{oklab_srgb, rgb_u8};

/// Light or Dark mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    Light,
    Dark,
}

/// Accessibility settings that change the material (spec §1.6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Accessibility {
    /// Frosted, nearly opaque glass: forces the amount to 1 and blurs ×`reduce_transparency_blur`.
    pub reduce_transparency: bool,
    /// Adds a contrasting border and implies Reduce Transparency.
    pub increase_contrast: bool,
    /// Golden Gate's "Show Borders": the same border without the opacity change.
    pub show_borders: bool,
}

/// A drop shadow, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowTokens {
    pub offset_y: f32,
    pub sigma: f32,
    /// Darkening at the contact line (0–1).
    pub opacity: f32,
}

/// Glass design tokens. Lengths are in points; colours are sRGB 8-bit.
#[derive(Clone, Debug, PartialEq)]
pub struct GlassTokens {
    /// Neutral floor the light face mixes toward (cool-neutral, never warm).
    pub floor_light: [u8; 3],
    pub floor_dark: [u8; 3],
    /// Floor weight at Liquid Glass amount 0 / 0.5 / 1.
    pub floor_weight_light: [f32; 3],
    pub floor_weight_dark: [f32; 3],
    /// Light glass: lightness lift toward white after the floor mix (chroma kept).
    pub lift_light: f32,
    /// Large glass is more opaque (spec §1.1): extra share of the remaining way to the floor.
    pub large_opacity: f32,
    /// In the refraction band, how much of the backdrop's lightness (never its hue) shows: on
    /// dark glass, and on light glass (0: one piece up to the rim, no band).
    pub band_reveal: f32,
    pub band_reveal_light: f32,
    /// Share of the backdrop's chroma glass keeps at the slider's middle (OKLCh, hue exact).
    pub colour_transmission: f32,
    /// Dark glass keeps this share of its chroma at the lowest lightness.
    pub dark_low_chroma: f32,
    /// Contrast ratio the glass face keeps against its label colour.
    pub text_contrast: f32,
    /// Regular blur σ.
    pub blur_sigma: f32,
    /// Blur scale at amount 0 / 0.5 / 1.
    pub blur_scale: [f32; 3],
    /// Clear glass blur σ.
    pub clear_blur_sigma: f32,
    /// Clear glass: black dimming over bright backdrops (Apple: 35 %).
    pub clear_dim: f32,
    /// Refraction edge band of small controls and of large panes.
    pub band_small: f32,
    pub band_large: f32,
    /// Displacement at the outer edge as a fraction of the band width.
    pub refraction: f32,
    /// Refraction scale at amount 0 / 0.5 / 1 (more tint, less visible lensing).
    pub refraction_scale: [f32; 3],
    /// How much of the sharp backdrop shows in the edge band (0 = all frosted).
    pub edge_clarity: f32,
    /// Index of refraction and exponent of the squircle bevel profile.
    pub ior: f32,
    pub profile_exponent: f32,
    /// Chromatic dispersion at the very edge, px at scale 1 (0 = off).
    pub dispersion: f32,
    /// Bright rim: lift in OKLab lightness facing the light, and its width.
    pub rim_light: f32,
    pub rim_dark: f32,
    pub rim_width: f32,
    /// Broad specular on the lit edge band (OKLab lightness), dark and light glass.
    pub specular: f32,
    pub specular_light: f32,
    /// Direction of the fixed key light: degrees from straight up, negative toward the left
    /// (−50 = upper left, spec §1.3).
    pub key_light_deg: f32,
    /// Golden Gate dark outer hairline: black opacity in light/dark mode, and width.
    pub dark_edge_light: f32,
    pub dark_edge_dark: f32,
    pub dark_edge_width: f32,
    /// Shadow of small controls and of large panes.
    pub shadow_small: ShadowTokens,
    pub shadow_large: ShadowTokens,
    /// Shadow gain over busy (high-variance) backdrops.
    pub shadow_busy_gain: f32,
    /// Shorter side (pt) from which glass counts as large (band, shadow, flip).
    pub large_size: f32,
    /// Press glow: lightness lift at the press point, and its reach as a multiple of the
    /// pressed shape's shorter half side.
    pub press_glow: f32,
    pub press_reach: f32,
    /// Increase Contrast / Show Borders border width.
    pub border_width: f32,
    /// Reduce Transparency blur multiplier.
    pub reduce_transparency_blur: f32,
    /// Light/dark flip of small glass (OKLab L of the backdrop under the container): turn dark
    /// below the first, light above the second.
    pub flip_dark_below: f32,
    pub flip_light_above: f32,
    /// Smoothing of continuous corners (Apple ≈ 0.6).
    pub corner_smoothing: f32,
    /// The thumb lens ([`crate::Variant::Lens`]): how much smaller the content under it looks
    /// (the lens shows this share of its shorter half side more of the backdrop on every side;
    /// 0 = no minification).
    pub lens_minify: f32,
    /// Width of the lens's refracting rim (pt).
    pub lens_band: f32,
    /// Displacement at the lens's outer edge as a fraction of `lens_band`: positive shows content
    /// from outside the lens there, negative from inside it (a convex rim).
    pub lens_refraction: f32,
    /// Chromatic split at the lens's rim, px at scale 1 (0 = off).
    pub lens_dispersion: f32,
    /// Specular rim of the lens: lift in OKLab lightness facing the light.
    pub lens_rim: f32,
    /// Brightening of the lens body (OKLab lightness share toward white; 0 = untouched): in
    /// the light appearance, then in the dark one (a smoky lift over dark content).
    pub lens_lift: f32,
    pub lens_lift_dark: f32,
    /// Darkening of the lens's rim band (OKLab lightness share at the edge, fading inward).
    pub lens_shade: f32,
    /// Opacity and width (pt) of the dark hairline just outside the lens.
    pub lens_edge: f32,
    pub lens_edge_width: f32,
}

impl Default for GlassTokens {
    fn default() -> Self {
        Self {
            floor_light: [252, 252, 253],
            floor_dark: [30, 30, 32],
            floor_weight_light: [0.30, 0.58, 0.90],
            floor_weight_dark: [0.30, 0.55, 0.88],
            lift_light: 0.4,
            large_opacity: 0.4,
            band_reveal: 0.2,
            band_reveal_light: 0.0,
            colour_transmission: 0.65,
            dark_low_chroma: 0.55,
            text_contrast: 4.5,
            blur_sigma: 10.0,
            blur_scale: [0.7, 1.0, 1.3],
            clear_blur_sigma: 3.0,
            clear_dim: 0.35,
            band_small: 4.0,
            band_large: 7.0,
            refraction: 0.5,
            refraction_scale: [1.0, 1.0, 0.6],
            edge_clarity: 0.0,
            ior: 1.5,
            profile_exponent: 4.0,
            dispersion: 0.0,
            rim_light: 0.35,
            rim_dark: 0.22,
            rim_width: 1.0,
            specular: 0.06,
            specular_light: 0.0,
            key_light_deg: -50.0,
            dark_edge_light: 0.12,
            dark_edge_dark: 0.35,
            dark_edge_width: 0.5,
            shadow_small: ShadowTokens { offset_y: 1.5, sigma: 4.0, opacity: 0.12 },
            shadow_large: ShadowTokens { offset_y: 2.0, sigma: 8.0, opacity: 0.18 },
            shadow_busy_gain: 0.4,
            large_size: 120.0,
            press_glow: 0.18,
            press_reach: 1.6,
            border_width: 1.0,
            reduce_transparency_blur: 1.5,
            flip_dark_below: 0.45,
            flip_light_above: 0.6,
            corner_smoothing: 0.6,
            lens_minify: 0.27,
            lens_band: 9.0,
            lens_refraction: -0.6,
            lens_dispersion: 0.6,
            lens_rim: 0.25,
            lens_lift: 0.0,
            lens_lift_dark: 0.12,
            lens_shade: 0.3,
            lens_edge: 0.5,
            lens_edge_width: 1.0,
        }
    }
}

/// The parameters of one face (light or dark glass), resolved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceParams {
    /// Neutral floor in OKLab.
    pub floor: [f32; 3],
    pub weight: f32,
    /// Share of the backdrop's chroma kept (colour transmission at this slider position).
    pub chroma: f32,
    /// Rim lift (OKLab L).
    pub rim: f32,
    /// Outer hairline darkening (0–1).
    pub dark_edge: f32,
}

/// Everything the renderer needs for one frame, in pixels. Build it with [`GlassParams::resolve`].
#[derive(Clone, Debug, PartialEq)]
pub struct GlassParams {
    /// Physical pixels per point.
    pub scale: f32,
    pub appearance: Appearance,
    pub light: FaceParams,
    pub dark: FaceParams,
    pub large_opacity: f32,
    /// Light glass's lightness lift.
    pub lift_light: f32,
    /// Edge band lightness reveal of dark and of light glass.
    pub band_reveal: f32,
    pub band_reveal_light: f32,
    pub dark_low_chroma: f32,
    /// Contrast ratio the face keeps against its labels.
    pub text_contrast: f32,
    /// Blur σ in px for regular and clear glass.
    pub blur_sigma: f32,
    pub clear_blur_sigma: f32,
    pub clear_dim: f32,
    pub band_small: f32,
    pub band_large: f32,
    /// Edge displacement as a fraction of the band.
    pub refraction: f32,
    pub edge_clarity: f32,
    pub ior: f32,
    pub profile_exponent: f32,
    pub dispersion: f32,
    pub rim_width: f32,
    /// Broad specular of dark and of light glass.
    pub specular: f32,
    pub specular_light: f32,
    /// Unit vector toward the key light (screen space, y down).
    pub light_dir: [f32; 2],
    pub dark_edge_width: f32,
    pub shadow_small: ShadowTokens,
    pub shadow_large: ShadowTokens,
    pub shadow_busy_gain: f32,
    pub large_size: f32,
    pub press_glow: f32,
    pub press_reach: f32,
    /// Contrast border width in px; 0 = none.
    pub border: f32,
    pub flip_dark_below: f32,
    pub flip_light_above: f32,
    pub corner_smoothing: f32,
    /// Draw the flat interior from the half-resolution precomputed material (default). Off only
    /// for tests and diagnostics: the result must look the same.
    pub fast_interior: bool,
    /// Keep the blurred backdrop (and so the interior) at 1/4 instead of 1/2 resolution when the
    /// blur is wide (three or more pyramid levels, σ over about 11 px): the blur is smooth
    /// enough that the lower resolution differs by about one level, and the last pass and the
    /// interior cost a quarter. Off only for tests and diagnostics.
    pub coarse_blur: bool,
    /// The thumb lens: minification (share), rim band (px), edge displacement (share of the
    /// band), dispersion (px), rim lift and body lift (OKLab lightness, for the appearance).
    pub lens_minify: f32,
    pub lens_band: f32,
    pub lens_refraction: f32,
    pub lens_dispersion: f32,
    pub lens_rim: f32,
    pub lens_lift: f32,
    pub lens_shade: f32,
    pub lens_edge: f32,
    pub lens_edge_width: f32,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Piecewise-linear through the values at amount 0, 0.5 and 1.
fn amount_curve(v: [f32; 3], t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.5 { lerp(v[0], v[1], t * 2.0) } else { lerp(v[1], v[2], t * 2.0 - 1.0) }
}

impl GlassParams {
    /// Resolves the tokens for an appearance, the Liquid Glass amount `amount` (0 = clearest,
    /// 0.5 = default, 1 = most tinted), accessibility and the display scale (px per pt).
    pub fn resolve(
        tokens: &GlassTokens,
        appearance: Appearance,
        amount: f32,
        access: Accessibility,
        scale: f32,
    ) -> Self {
        let reduce = access.reduce_transparency || access.increase_contrast;
        let t = if reduce { 1.0 } else { amount.clamp(0.0, 1.0) };
        let blur_gain =
            amount_curve(tokens.blur_scale, t) * if reduce { tokens.reduce_transparency_blur } else { 1.0 };
        let refraction = tokens.refraction * amount_curve(tokens.refraction_scale, t);
        let border =
            if access.increase_contrast || access.show_borders { tokens.border_width * scale } else { 0.0 };
        let rad = tokens.key_light_deg.to_radians();
        // The slider scales the colour kept: clear glass lets more through, tinted less.
        let tr = tokens.colour_transmission.clamp(0.0, 1.0);
        let chroma = amount_curve([1.0 - 0.4 * (1.0 - tr), tr, 0.75 * tr], t);
        let face = |floor: [u8; 3], weights: [f32; 3], rim: f32, edge: f32| FaceParams {
            floor: oklab_srgb(rgb_u8(floor)),
            weight: amount_curve(weights, t),
            chroma,
            rim,
            dark_edge: edge,
        };
        let px = |s: ShadowTokens| ShadowTokens {
            offset_y: s.offset_y * scale,
            sigma: s.sigma * scale,
            opacity: s.opacity,
        };
        Self {
            scale,
            appearance,
            light: face(
                tokens.floor_light,
                tokens.floor_weight_light,
                tokens.rim_light,
                tokens.dark_edge_light,
            ),
            dark: face(tokens.floor_dark, tokens.floor_weight_dark, tokens.rim_dark, tokens.dark_edge_dark),
            large_opacity: tokens.large_opacity,
            lift_light: tokens.lift_light,
            band_reveal: if reduce { 0.0 } else { tokens.band_reveal },
            band_reveal_light: if reduce { 0.0 } else { tokens.band_reveal_light },
            dark_low_chroma: tokens.dark_low_chroma,
            text_contrast: tokens.text_contrast,
            blur_sigma: tokens.blur_sigma * scale * blur_gain,
            clear_blur_sigma: tokens.clear_blur_sigma * scale * if reduce { blur_gain } else { 1.0 },
            clear_dim: tokens.clear_dim,
            band_small: tokens.band_small * scale,
            band_large: tokens.band_large * scale,
            refraction,
            edge_clarity: if reduce { 0.0 } else { tokens.edge_clarity },
            // Below these the bevel has no refraction or no shape.
            ior: tokens.ior.max(1.01),
            profile_exponent: tokens.profile_exponent.max(1.5),
            dispersion: tokens.dispersion * scale,
            rim_width: tokens.rim_width * scale,
            specular: tokens.specular,
            specular_light: tokens.specular_light,
            light_dir: [rad.sin(), -rad.cos()],
            dark_edge_width: tokens.dark_edge_width * scale,
            shadow_small: px(tokens.shadow_small),
            shadow_large: px(tokens.shadow_large),
            shadow_busy_gain: tokens.shadow_busy_gain,
            large_size: tokens.large_size * scale,
            press_glow: tokens.press_glow,
            press_reach: tokens.press_reach,
            border,
            flip_dark_below: tokens.flip_dark_below,
            flip_light_above: tokens.flip_light_above,
            corner_smoothing: tokens.corner_smoothing,
            fast_interior: true,
            coarse_blur: true,
            lens_minify: tokens.lens_minify.max(0.0),
            lens_band: tokens.lens_band.max(0.0) * scale,
            lens_refraction: tokens.lens_refraction,
            lens_dispersion: tokens.lens_dispersion.max(0.0) * scale,
            lens_rim: tokens.lens_rim,
            lens_lift: match appearance {
                Appearance::Light => tokens.lens_lift,
                Appearance::Dark => tokens.lens_lift_dark,
            }
            .clamp(0.0, 1.0),
            lens_shade: tokens.lens_shade.clamp(0.0, 1.0),
            lens_edge: tokens.lens_edge.clamp(0.0, 1.0),
            lens_edge_width: tokens.lens_edge_width.max(0.0) * scale,
        }
    }

    /// How far outside its own outline a lens with the half size `half` (px) samples the
    /// backdrop (px): minification, rim displacement and dispersion.
    pub fn lens_reach(&self, half: [f32; 2]) -> f32 {
        self.lens_minify * half[0].min(half[1])
            + self.lens_band * self.lens_refraction.abs()
            + self.lens_dispersion
    }

    /// The face the appearance asks for: 1 = light, 0 = dark.
    pub fn appearance_face(&self) -> f32 {
        match self.appearance {
            Appearance::Light => 1.0,
            Appearance::Dark => 0.0,
        }
    }

    /// The largest blur σ (px) any shape of this variant mix needs.
    pub fn max_blur(&self) -> f32 {
        self.blur_sigma.max(self.clear_blur_sigma)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amount_follows_the_spec_table() {
        let tokens = GlassTokens::default();
        let p = |t| GlassParams::resolve(&tokens, Appearance::Light, t, Accessibility::default(), 1.0);
        assert!((p(0.0).light.weight - 0.30).abs() < 1e-6);
        assert!((p(0.5).light.weight - 0.58).abs() < 1e-6);
        assert!((p(1.0).light.weight - 0.90).abs() < 1e-6);
        assert!((p(0.5).dark.weight - 0.55).abs() < 1e-6);
        assert!((p(0.0).blur_sigma - 7.0).abs() < 1e-4);
        assert!((p(1.0).blur_sigma - 13.0).abs() < 1e-4);
        assert!((p(1.0).refraction - 0.3).abs() < 1e-6);
    }

    #[test]
    fn reduce_transparency_forces_opaque_and_more_blur() {
        let tokens = GlassTokens::default();
        let access = Accessibility { reduce_transparency: true, ..Default::default() };
        let p = GlassParams::resolve(&tokens, Appearance::Dark, 0.0, access, 2.0);
        assert!((p.dark.weight - 0.88).abs() < 1e-6);
        assert!((p.blur_sigma - 10.0 * 2.0 * 1.3 * 1.5).abs() < 1e-3);
        assert_eq!(p.border, 0.0);
        let contrast = Accessibility { increase_contrast: true, ..Default::default() };
        assert_eq!(GlassParams::resolve(&tokens, Appearance::Dark, 0.5, contrast, 2.0).border, 2.0);
    }

    #[test]
    fn floors_are_cool_neutral() {
        let p = GlassParams::resolve(
            &GlassTokens::default(),
            Appearance::Light,
            0.5,
            Accessibility::default(),
            1.0,
        );
        for f in [p.light.floor, p.dark.floor] {
            // Never warm: b (yellow-blue axis) is zero or blue.
            assert!(f[2] <= 0.0 && f[1].hypot(f[2]) < 0.01, "{f:?}");
        }
    }
}
