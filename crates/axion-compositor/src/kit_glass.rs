//! Glass parameters for the kit compositor from the kit theme: `[glass]` config tokens mapped
//! onto `axion-glass`'s tokens, with the appearance, the Liquid Glass amount and accessibility.
//!
//! Every `[glass]` optics key reaches the renderer; the defaults of the two are the same.
//! (`style`, `amount` and `container_spacing` are used by the theme and the kit.)

use axion_config::{Color, Scheme};
use axion_glass::{Accessibility, Appearance, GlassParams, GlassTokens, ShadowTokens};
use axion_kit::KitTheme;

fn rgb(c: Color) -> [u8; 3] {
    [c.r, c.g, c.b]
}

fn shadow(s: axion_config::Shadow) -> ShadowTokens {
    // A CSS-style blur radius is two σ.
    ShadowTokens { offset_y: s.offset_y, sigma: 0.5 * s.blur, opacity: s.opacity }
}

/// `axion-glass` tokens from the `[glass]` config section and the hover shine
/// (`controls.hover_shine`: the light inside glass around the pointer).
pub fn glass_tokens(glass: &axion_config::Glass, shine: &axion_config::HoverShine) -> GlassTokens {
    GlassTokens {
        floor_light: rgb(glass.floor_light),
        floor_dark: rgb(glass.floor_dark),
        floor_weight_light: glass.floor_weight_light,
        floor_weight_dark: glass.floor_weight_dark,
        large_opacity: glass.large_opacity,
        lift_light: glass.lift_light,
        band_reveal: glass.band_reveal,
        band_reveal_light: glass.band_reveal_light,
        backdrop_saturation_light: glass.backdrop_saturation_light,
        backdrop_saturation_dark: glass.backdrop_saturation_dark,
        dark_low_chroma: glass.dark_low_chroma,
        blur_sigma: glass.blur_sigma,
        blur_scale: glass.blur_scale,
        clear_blur_sigma: glass.clear_blur_sigma,
        clear_dim: glass.clear_dim,
        band_small: glass.band_small,
        band_large: glass.band_large,
        refraction: glass.refraction_strength,
        refraction_scale: glass.refraction_scale,
        edge_clarity: glass.edge_clarity,
        ior: glass.ior,
        profile_exponent: glass.profile_exponent,
        dispersion: glass.dispersion,
        rim_light: glass.rim_light,
        rim_dark: glass.rim_dark,
        rim_width: glass.rim_width,
        specular: glass.specular,
        specular_light: glass.specular_light,
        key_light_deg: glass.light_angle,
        dark_edge_light: glass.edge_opacity_light,
        dark_edge_dark: glass.edge_opacity_dark,
        dark_edge_width: glass.edge_width,
        shadow_small: shadow(glass.shadow_small),
        shadow_large: shadow(glass.shadow_large),
        shadow_busy_gain: glass.shadow_busy_gain,
        large_size: glass.large_size,
        // The renderer's press glow is the hover shine: the kit sets it on hovered glass. The
        // light scheme's lift; `glass_params` puts in the dark one in Dark mode.
        press_glow: shine.opacity_light,
        press_reach: shine.reach,
        border_width: glass.contrast_border_width,
        reduce_transparency_blur: glass.reduce_transparency_blur_scale,
        flip_dark_below: glass.flip_dark_below,
        flip_light_above: glass.flip_light_above,
        corner_smoothing: glass.corner_smoothing,
        lens_minify: glass.lens_minify,
        lens_band: glass.lens_band,
        lens_refraction: glass.lens_refraction,
        lens_dispersion: glass.lens_dispersion,
        lens_rim: glass.lens_rim,
        lens_lift: glass.lens_lift,
        lens_lift_dark: glass.lens_lift_dark,
        lens_shade: glass.lens_shade,
        lens_edge: glass.lens_edge,
        lens_edge_width: glass.lens_edge_width,
    }
}

/// The glass parameters of a frame drawn at `scale` px per pt.
pub fn glass_params(theme: &KitTheme, scale: f32) -> GlassParams {
    let t = &theme.theme;
    let tokens = glass_tokens(&t.glass.optics, &t.controls.hover_shine);
    let appearance = if t.scheme == Scheme::Dark { Appearance::Dark } else { Appearance::Light };
    let access = Accessibility {
        reduce_transparency: t.reduce_transparency,
        increase_contrast: t.increase_contrast,
        show_borders: t.border.is_some() && !t.increase_contrast,
    };
    let mut params = GlassParams::resolve(&tokens, appearance, t.glass.amount, access, scale);
    if appearance == Appearance::Dark {
        params.press_glow = t.controls.hover_shine.opacity_dark;
    }
    params
}

#[cfg(test)]
mod tests {
    use axion_config::Config;

    use super::*;

    #[test]
    fn config_defaults_are_the_renderers() {
        let config = Config::default();
        assert_eq!(glass_tokens(&config.glass, &config.controls.hover_shine), GlassTokens::default());
    }

    /// Changing any optics key changes the renderer's tokens.
    #[test]
    fn every_optics_key_drives_the_renderer() {
        let defaults = toml::Value::try_from(Config::default().glass).expect("serializes");
        let shine = Config::default().controls.hover_shine;
        let base = glass_tokens(&Config::default().glass, &shine);
        let elsewhere = ["style", "amount", "container_spacing"];
        fn change(value: &mut toml::Value) {
            match value {
                toml::Value::Float(f) => *f += 0.25,
                toml::Value::Integer(i) => *i += 1,
                toml::Value::String(s) => *s = "#102030".into(),
                toml::Value::Array(a) => a.iter_mut().for_each(change),
                toml::Value::Table(t) => t.iter_mut().for_each(|(_, v)| change(v)),
                other => panic!("unexpected value {other:?}"),
            }
        }
        let table = defaults.as_table().expect("a table");
        for key in table.keys().filter(|k| !elsewhere.contains(&k.as_str())) {
            let mut changed = table.clone();
            change(changed.get_mut(key).expect("key"));
            let glass: axion_config::Glass = toml::Value::Table(changed).try_into().expect(key);
            assert_ne!(glass_tokens(&glass, &shine), base, "glass.{key} does not reach the renderer");
        }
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
        let shine = &config.controls.hover_shine;
        assert_eq!(p.press_glow, shine.opacity_dark);
        let light = glass_params(&KitTheme::from_config(&config, Scheme::Light), 1.0);
        assert_eq!(light.press_glow, shine.opacity_light);
        assert!(shine.opacity_dark < shine.opacity_light, "dark glass shines less");
    }
}
