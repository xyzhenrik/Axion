//! Resolves the configuration into concrete paint for one colour scheme.

use axion_compositor::IconWeight;
use axion_config::{ChromeIconWeight, Color, Config};

/// How much a surface separates from what's behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SurfaceLevel {
    Thin,
    Regular,
    Thick,
    /// Not a surface of its own: a faint tint of the label colour (a highlighted row).
    Highlight,
}

/// Semantic colours, resolved per scheme so a theme switch needs no rebuild.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    Label,
    Secondary,
    Accent,
    Shield,
    Surface,
    Ground,
    Hairline,
    /// A fixed colour (e.g. a tab group's dot).
    Fixed(Color),
    /// The label colour on an accent-filled surface (white or near-black, whichever reads; see
    /// [`Theme::tinted`]).
    OnAccent,
    /// Like [`Paint::OnAccent`], on a surface filled with this colour (a destructive button).
    OnColor(Color),
}

/// Text styles from the design's type scale (size / line height / weight).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextStyle {
    LargeTitle,
    Title1,
    Title2,
    /// 15/22 regular - address field, sidebar rows.
    Body,
    /// 15/22 medium - the address field's host name.
    BodyEmphasis,
    /// 14/20 medium - tab pills.
    Callout,
    /// 13/18 - secondary lines.
    Footnote,
    /// 13/18 monospace - IP addresses and fingerprints.
    Mono,
    /// 11/14 semibold, upper case - section headers.
    Caption,
    /// 96/96 light - the start page's clock; the two smaller sizes serve narrow windows.
    Clock,
    ClockMedium,
    ClockSmall,
}

impl TextStyle {
    /// Size, line height and weight in logical pixels.
    pub fn metrics(self) -> (f32, f32, u16) {
        match self {
            TextStyle::LargeTitle => (34.0, 40.0, 700),
            TextStyle::Title1 => (26.0, 32.0, 650),
            TextStyle::Title2 => (20.0, 26.0, 600),
            TextStyle::Body => (15.0, 22.0, 400),
            TextStyle::BodyEmphasis => (15.0, 22.0, 500),
            TextStyle::Callout => (14.0, 20.0, 500),
            TextStyle::Footnote => (13.0, 18.0, 400),
            TextStyle::Mono => (13.0, 18.0, 400),
            TextStyle::Caption => (11.0, 14.0, 600),
            TextStyle::Clock => (96.0, 96.0, 250),
            TextStyle::ClockMedium => (76.0, 76.0, 250),
            TextStyle::ClockSmall => (56.0, 56.0, 250),
        }
    }
}

/// Contrast a tinted button's label keeps (WCAG AA for large or bold text and UI components,
/// which a button label is).
pub const TINTED_LABEL_CONTRAST: f32 = 3.0;
/// The dark label colour on tinted surfaces.
const TINTED_INK: [f32; 3] = [0.07, 0.07, 0.08];
/// A white label is kept while the tint needs at most this much darkening for it.
const TINTED_WHITE_MAX_SHIFT: f32 = 0.25;
const TINT_SHIFT_STEPS: u32 = 50;

/// WCAG relative luminance of an sRGB colour.
fn luminance(c: [f32; 3]) -> f32 {
    let lin = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

/// WCAG contrast ratio of two sRGB colours.
pub fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// How opaque a card of each level is (a hint of the page shows through the thin ones) and its
/// shadow (logical px: offset, blur; strength in light / dark chrome).
const SURFACE_OPACITY: [f32; 3] = [0.94, 0.97, 1.0];
pub const SURFACE_SHADOW: [(f32, f32, [f32; 2]); 3] =
    [(1.0, 5.0, [0.08, 0.20]), (2.0, 10.0, [0.10, 0.26]), (3.0, 16.0, [0.12, 0.32])];
/// Width of a card's border (logical px).
pub const BORDER: f32 = 1.0;
/// [`SurfaceLevel::Highlight`]: the label colour at this strength, over whatever it lies on.
const HIGHLIGHT_ALPHA: f32 = 0.08;

/// What `Background::Surface(level)` is painted as (see [`Theme::surface_paint`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfacePaint {
    pub fill: [f32; 4],
    /// The 1px outline; fully transparent for none.
    pub border: [f32; 4],
    /// Shadow colour (black with its strength as alpha), offset and blur in logical px.
    /// Nested cards have none.
    pub shadow: [f32; 4],
    pub shadow_dy: f32,
    pub shadow_blur: f32,
}

impl SurfacePaint {
    fn plain(fill: [f32; 4], border: [f32; 4]) -> Self {
        Self { fill, border, shadow: [0.0; 4], shadow_dy: 0.0, shadow_blur: 0.0 }
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub dark: bool,
    config: Config,
}

impl Theme {
    pub fn new(config: &Config, dark: bool) -> Self {
        Self { dark, config: config.clone() }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn color(&self, paint: Paint) -> [f32; 4] {
        let palette = if self.dark { &self.config.colors.dark } else { &self.config.colors.light };
        match paint {
            Paint::Label => palette.label,
            Paint::Secondary => palette.secondary,
            Paint::Accent => self.config.appearance.accent,
            Paint::Shield => self.config.colors.shield.unwrap_or(self.config.appearance.accent),
            Paint::Surface => palette.surface,
            Paint::Ground => palette.ground,
            Paint::Hairline => palette.hairline,
            Paint::Fixed(c) => c,
            Paint::OnAccent => return self.tinted(self.config.appearance.accent.to_f32()).1,
            Paint::OnColor(c) => return self.tinted(c.to_f32()).1,
        }
        .to_f32()
    }

    /// The fill of a surface tinted with `tint` (an accent, a destructive red) and the colour of
    /// its label. The label is white or near-black, and the fill is darkened (white label) or
    /// lightened (dark label) just enough that the label keeps [`TINTED_LABEL_CONTRAST`]. White
    /// is preferred unless it would need more than [`TINTED_WHITE_MAX_SHIFT`] of shift and the
    /// dark label needs less (an orange or green accent gets a dark label).
    pub fn tinted(&self, tint: [f32; 4]) -> ([f32; 4], [f32; 4]) {
        let rgb = [tint[0], tint[1], tint[2]];
        let fit = |label: [f32; 3], toward: [f32; 3]| -> (f32, [f32; 3]) {
            for step in 0..=TINT_SHIFT_STEPS {
                let m = step as f32 / TINT_SHIFT_STEPS as f32;
                let c = [0, 1, 2].map(|i| rgb[i] * (1.0 - m) + toward[i] * m);
                if contrast(label, c) >= TINTED_LABEL_CONTRAST {
                    return (m, c);
                }
            }
            (1.0, toward)
        };
        let (white_shift, white_tint) = fit([1.0; 3], [0.0; 3]);
        let (ink_shift, ink_tint) = fit(TINTED_INK, [1.0; 3]);
        if white_shift <= TINTED_WHITE_MAX_SHIFT || white_shift <= ink_shift {
            ([white_tint[0], white_tint[1], white_tint[2], tint[3]], [1.0; 4])
        } else {
            (
                [ink_tint[0], ink_tint[1], ink_tint[2], tint[3]],
                [TINTED_INK[0], TINTED_INK[1], TINTED_INK[2], 1.0],
            )
        }
    }

    pub fn font_family(&self) -> &str {
        &self.config.appearance.font_family
    }

    pub fn text_scale(&self) -> f32 {
        self.config.appearance.text_scale
    }

    /// The weight an icon is drawn in: icons that ask for `Regular` follow this scheme's
    /// `appearance.icon_weight_light` / `_dark`; an explicit bold or fill icon keeps its weight.
    pub fn icon_weight(&self, requested: IconWeight) -> IconWeight {
        if requested != IconWeight::Regular {
            return requested;
        }
        let a = &self.config.appearance;
        match if self.dark { a.icon_weight_dark } else { a.icon_weight_light } {
            ChromeIconWeight::Regular => IconWeight::Regular,
            ChromeIconWeight::Bold => IconWeight::Bold,
        }
    }

    /// What `Background::Surface(level)` is painted as: a solid themed card (the scheme's
    /// surface colour) with a hairline border and a soft shadow. `nested` (a surface inside a
    /// surface: a card on the sidebar, a field in the bar) is an inset in the ground colour
    /// without a shadow, so it stands out from the card it lies on in both schemes.
    pub fn surface_paint(&self, level: SurfaceLevel, nested: bool) -> SurfacePaint {
        let i = match level {
            SurfaceLevel::Thin | SurfaceLevel::Highlight => 0,
            SurfaceLevel::Regular => 1,
            SurfaceLevel::Thick => 2,
        };
        let hairline = self.color(Paint::Hairline);
        if level == SurfaceLevel::Highlight {
            // A highlight, not a surface: a tint of the label colour that keeps contrast.
            let label = self.color(Paint::Label);
            return SurfacePaint::plain([label[0], label[1], label[2], HIGHLIGHT_ALPHA], [0.0; 4]);
        }
        if nested {
            let ground = self.color(Paint::Ground);
            return SurfacePaint::plain(
                [ground[0], ground[1], ground[2], 1.0],
                [hairline[0], hairline[1], hairline[2], hairline[3] * 0.6],
            );
        }
        let surface = self.color(Paint::Surface);
        let (dy, blur, strength) = SURFACE_SHADOW[i];
        SurfacePaint {
            fill: [surface[0], surface[1], surface[2], SURFACE_OPACITY[i]],
            border: hairline,
            shadow: [0.0, 0.0, 0.0, strength[usize::from(self.dark)]],
            shadow_dy: dy,
            shadow_blur: blur,
        }
    }

    /// A widget's own drop shadow (`Widget::shadow`): never softer or stronger than the heaviest
    /// card shadow.
    pub fn capped_shadow(&self, offset_y: f32, blur: f32, opacity: f32) -> (f32, f32, f32) {
        let (max_dy, max_blur, strength) = SURFACE_SHADOW[2];
        (offset_y.min(max_dy), blur.min(max_blur), opacity.min(strength[usize::from(self.dark)]))
    }

    /// A pill raised from a tinted strip (the open tab): the surface colour with a hairline, no shadow.
    pub fn raised_surface(&self) -> SurfacePaint {
        let surface = self.color(Paint::Surface);
        SurfacePaint::plain([surface[0], surface[1], surface[2], 1.0], self.color(Paint::Hairline))
    }

    /// A tinted card (a primary button): the colour, no outline, no shadow.
    pub fn tinted_surface(&self, tint: [f32; 4]) -> SurfacePaint {
        let tint = self.tinted(tint).0;
        SurfacePaint::plain([tint[0], tint[1], tint[2], 1.0], [0.0; 4])
    }
}

#[cfg(test)]
mod surface_tests {
    use super::*;

    fn theme(dark: bool) -> Theme {
        Theme::new(&Config::default(), dark)
    }

    #[test]
    fn levels_map_to_ever_more_solid_cards_with_more_shadow() {
        for dark in [false, true] {
            let t = theme(dark);
            let [thin, regular, thick] = [SurfaceLevel::Thin, SurfaceLevel::Regular, SurfaceLevel::Thick]
                .map(|l| t.surface_paint(l, false));
            assert!(thin.fill[3] < regular.fill[3] && regular.fill[3] < thick.fill[3]);
            assert_eq!(thick.fill[3], 1.0);
            assert!(thin.shadow[3] < regular.shadow[3] && regular.shadow[3] < thick.shadow[3]);
            assert!(thin.shadow_blur < thick.shadow_blur);
            assert_eq!(thick.fill[..3], t.color(Paint::Surface)[..3]);
            assert_eq!(thick.border, t.color(Paint::Hairline));
        }
    }

    #[test]
    fn nested_cards_are_shadowless_insets_in_the_ground_colour() {
        for dark in [false, true] {
            let t = theme(dark);
            let inset = t.surface_paint(SurfaceLevel::Thin, true);
            assert_eq!(inset.fill[..3], t.color(Paint::Ground)[..3]);
            assert_eq!(inset.fill[3], 1.0);
            assert_eq!(inset.shadow[3], 0.0);
            assert_ne!(inset.fill[..3], t.surface_paint(SurfaceLevel::Thin, false).fill[..3]);
        }
    }

    #[test]
    fn highlights_and_tinted_cards_keep_contrast() {
        let t = theme(false);
        let highlight = t.surface_paint(SurfaceLevel::Highlight, true);
        assert_eq!(highlight.fill[..3], t.color(Paint::Label)[..3]);
        assert!(highlight.fill[3] < 0.15, "a faint tint of the label colour, text stays readable");
        assert_eq!(highlight.border[3], 0.0);
        let tinted = t.tinted_surface([0.2, 0.4, 1.0, 1.0]);
        assert!(tinted.fill[3] > 0.9 && tinted.shadow[3] == 0.0 && tinted.border[3] == 0.0);
    }
}

#[cfg(test)]
mod icon_weight_tests {
    use super::*;

    #[test]
    fn each_scheme_uses_its_own_icon_weight() {
        let mut config = Config::default();
        assert_eq!(Theme::new(&config, false).icon_weight(IconWeight::Regular), IconWeight::Regular);
        assert_eq!(Theme::new(&config, true).icon_weight(IconWeight::Regular), IconWeight::Bold);
        config.appearance.icon_weight_light = ChromeIconWeight::Bold;
        config.appearance.icon_weight_dark = ChromeIconWeight::Regular;
        assert_eq!(Theme::new(&config, false).icon_weight(IconWeight::Regular), IconWeight::Bold);
        assert_eq!(Theme::new(&config, true).icon_weight(IconWeight::Regular), IconWeight::Regular);
    }

    #[test]
    fn explicit_weights_are_kept() {
        let theme = Theme::new(&Config::default(), true);
        assert_eq!(theme.icon_weight(IconWeight::Fill), IconWeight::Fill);
        assert_eq!(theme.icon_weight(IconWeight::Bold), IconWeight::Bold);
    }
}

#[cfg(test)]
mod tinted_tests {
    use super::*;

    /// A tinted button's label keeps its contrast for every accent swatch and the destructive
    /// red, in both schemes.
    #[test]
    fn tinted_labels_keep_contrast() {
        let mut tints: Vec<Color> = axion_config::ACCENT_SWATCHES.to_vec();
        tints.push(Color::rgb(0xD0362B));
        for dark in [false, true] {
            let theme = Theme::new(&Config::default(), dark);
            for tint in &tints {
                let (fill, label) = theme.tinted(tint.to_f32());
                let c = contrast([label[0], label[1], label[2]], [fill[0], fill[1], fill[2]]);
                assert!(c >= TINTED_LABEL_CONTRAST - 0.05, "{tint:?}: {c:.2}");
                assert_eq!(theme.color(Paint::OnColor(*tint)), label);
            }
        }
    }
}
