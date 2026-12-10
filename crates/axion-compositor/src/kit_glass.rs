//! Glass parameters for the kit compositor from the kit theme: `[glass]` config tokens mapped
//! onto `axion-glass`'s tokens, with the appearance, the Liquid Glass amount and accessibility.
//!
//! Only keys with the same meaning and the same default as the renderer's tuned token are
//! mapped. Where the `[glass]` default and the renderer's tuned value still differ (backdrop
//! saturation, blur σ, rim, dark edge width, large shadow, press glow, flip thresholds), the
//! renderer's value is used until the two are reconciled.

use axion_config::{Color, Scheme};
use axion_glass::{Accessibility, Appearance, GlassParams, GlassTokens, ShadowTokens};
use axion_kit::KitTheme;

fn rgb(c: Color) -> [u8; 3] {
    [c.r, c.g, c.b]
}

/// `axion-glass` tokens from the `[glass]` config section.
pub fn glass_tokens(glass: &axion_config::Glass) -> GlassTokens {
    let base = GlassTokens::default();
    GlassTokens {
        floor_light: rgb(glass.floor_light),
        floor_dark: rgb(glass.floor_dark),
        floor_weight_light: glass.floor_weight_light,
        floor_weight_dark: glass.floor_weight_dark,
        blur_scale: glass.blur_scale,
        clear_blur_sigma: glass.clear_blur_sigma,
        clear_dim: glass.clear_dim,
        band_small: glass.band_small,
        band_large: glass.band_large,
        refraction: glass.refraction_strength,
        refraction_scale: glass.refraction_scale,
        dispersion: glass.dispersion,
        rim_width: glass.rim_width,
        key_light_deg: glass.light_angle,
        dark_edge_light: glass.edge_opacity_light,
        dark_edge_dark: glass.edge_opacity_dark,
        reduce_transparency_blur: glass.reduce_transparency_blur_scale,
        shadow_small: ShadowTokens {
            offset_y: glass.shadow_small.offset_y,
            // A CSS-style blur radius is two σ.
            sigma: 0.5 * glass.shadow_small.blur,
            opacity: glass.shadow_small.opacity,
        },
        ..base
    }
}

/// The glass parameters of a frame drawn at `scale` px per pt.
pub fn glass_params(theme: &KitTheme, scale: f32) -> GlassParams {
    let t = &theme.theme;
    let tokens = glass_tokens(&t.glass.optics);
    let appearance = if t.scheme == Scheme::Dark { Appearance::Dark } else { Appearance::Light };
    let access = Accessibility {
        reduce_transparency: t.reduce_transparency,
        increase_contrast: t.increase_contrast,
        show_borders: t.border.is_some() && !t.increase_contrast,
    };
    GlassParams::resolve(&tokens, appearance, t.glass.amount, access, scale)
}

#[cfg(test)]
mod tests {
    use axion_config::Config;

    use super::*;

    #[test]
    fn defaults_match_the_renderer_where_mapped() {
        let tokens = glass_tokens(&Config::default().glass);
        let base = GlassTokens::default();
        assert_eq!(tokens, base, "a mapped [glass] default differs from the renderer's token");
    }

    #[test]
    fn appearance_and_accessibility_reach_the_params() {
        let mut config = Config::default();
        config.preferences.accessibility.increase_contrast = true;
        let dark = KitTheme::from_config(&config, Scheme::Dark);
        let p = glass_params(&dark, 2.0);
        assert_eq!(p.appearance, Appearance::Dark);
        assert_eq!(p.scale, 2.0);
        assert!(p.border > 0.0);
    }
}
