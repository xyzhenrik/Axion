//! Colour helpers: sRGB transfer, OKLab/OKLCh, and the CPU twin of the shader's neutral glass
//! material (kept equal to `shaders/glass.wgsl` by a test of shared constants and by the GPU
//! neutral test).

/// sRGB-encoded (0–1) to linear.
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Linear to sRGB-encoded (0–1).
pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.max(0.0);
    if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// Linear sRGB to OKLab (L, a, b).
pub fn oklab(rgb: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = rgb;
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).max(0.0).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).max(0.0).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).max(0.0).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// OKLab to linear sRGB (unclamped).
pub fn oklab_to_linear(lab: [f32; 3]) -> [f32; 3] {
    let [ll, a, b] = lab;
    let l = ll + 0.396_337_78 * a + 0.215_803_76 * b;
    let m = ll - 0.105_561_346 * a - 0.063_854_17 * b;
    let s = ll - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// OKLCh chroma of an sRGB-encoded 8-bit colour.
pub fn chroma_u8(rgb: [u8; 3]) -> f32 {
    let lin = rgb.map(|c| srgb_to_linear(f32::from(c) / 255.0));
    let [_, a, b] = oklab(lin);
    a.hypot(b)
}

/// sRGB-encoded 8-bit colour to straight sRGB floats.
pub fn rgb_u8(rgb: [u8; 3]) -> [f32; 3] {
    rgb.map(|c| f32::from(c) / 255.0)
}

/// Linear sRGB to OKLab, for an sRGB-encoded float colour.
pub fn oklab_srgb(rgb: [f32; 3]) -> [f32; 3] {
    oklab(rgb.map(srgb_to_linear))
}

/// The material (spec §1.2) for one backdrop colour (linear sRGB), without optics: the
/// lightness mixes toward the neutral `floor` (OKLab) by `weight`; the chroma is the backdrop's
/// own times `kept` (colour transmission, the hue stays exact) plus the floor's share. This is
/// the shader's interior colour for a flat backdrop with no rim, glow, tint, contrast guard or
/// gamut fit.
pub fn glass_material(backdrop: [f32; 3], kept: f32, floor: [f32; 3], weight: f32) -> [f32; 3] {
    let [l, a, b] = oklab(backdrop);
    [l + (floor[0] - l) * weight, a * kept + floor[1] * weight, b * kept + floor[2] * weight]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_round_trip() {
        for c in [[1.0, 0.0, 0.0], [0.2, 0.5, 0.9], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]] {
            let back = oklab_to_linear(oklab(c));
            for i in 0..3 {
                assert!((back[i] - c[i]).abs() < 1e-3, "{c:?} -> {back:?}");
            }
        }
        let white = oklab([1.0; 3]);
        assert!((white[0] - 1.0).abs() < 1e-3 && white[1].abs() < 1e-3 && white[2].abs() < 1e-3);
    }

    #[test]
    fn orange_is_chromatic_grey_is_not() {
        assert!(chroma_u8([0xFF, 0x8D, 0x28]) > 0.15);
        assert!(chroma_u8([128, 128, 128]) < 0.001);
    }
}
