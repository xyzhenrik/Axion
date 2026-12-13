//! `[theme]` (system colours and text styles) and [`Theme`], the resolved snapshot the
//! interface is drawn from.
//!
//! Neutral rule: no grey leans warm (red never exceeds blue), and glass mixes the desaturated
//! backdrop towards a cool-neutral grey.

use serde::{Deserialize, Serialize};

use crate::tokens::tokens;
use crate::{Accessibility, Color, Config, Controls, Glass, GlassStyle, Motion};

const WHITE: Color = Color::rgb(0xFFFFFF);

const fn black(alpha: f32) -> Color {
    Color::rgb(0x000000).with_alpha(alpha)
}

const fn white(alpha: f32) -> Color {
    WHITE.with_alpha(alpha)
}

/// The system hues of one colour scheme.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hues {
    pub blue: Color,
    pub red: Color,
    pub orange: Color,
    pub yellow: Color,
    pub green: Color,
    pub mint: Color,
    pub teal: Color,
    pub cyan: Color,
    pub indigo: Color,
    pub purple: Color,
    pub pink: Color,
    pub graphite: Color,
}

impl Hues {
    /// In a fixed order (blue first), to find the same hue in the other scheme.
    fn all(&self) -> [Color; 12] {
        [
            self.blue,
            self.red,
            self.orange,
            self.yellow,
            self.green,
            self.mint,
            self.teal,
            self.cyan,
            self.indigo,
            self.purple,
            self.pink,
            self.graphite,
        ]
    }

    fn light() -> Self {
        Self {
            blue: Color::rgb(0x0088FF),
            red: Color::rgb(0xFF383C),
            orange: Color::rgb(0xFF8D28),
            yellow: Color::rgb(0xFFCC00),
            green: Color::rgb(0x34C759),
            mint: Color::rgb(0x00C8B3),
            teal: Color::rgb(0x00C3D0),
            cyan: Color::rgb(0x00C0E8),
            indigo: Color::rgb(0x6155F5),
            purple: Color::rgb(0xCB30E0),
            pink: Color::rgb(0xFF2D55),
            graphite: Color::rgb(0x8C8C8C),
        }
    }

    fn dark() -> Self {
        Self {
            blue: Color::rgb(0x0091FF),
            red: Color::rgb(0xFF4245),
            orange: Color::rgb(0xFF9230),
            yellow: Color::rgb(0xFFD600),
            green: Color::rgb(0x30D158),
            mint: Color::rgb(0x00DAC3),
            teal: Color::rgb(0x00D2E0),
            cyan: Color::rgb(0x3CD3FE),
            indigo: Color::rgb(0x6D7CFF),
            purple: Color::rgb(0xDB34F2),
            pink: Color::rgb(0xFF375F),
            graphite: Color::rgb(0x8C8C8C),
        }
    }
}

/// The colours of one scheme.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemColors {
    pub label: Color,
    pub secondary_label: Color,
    pub tertiary_label: Color,
    pub quaternary_label: Color,
    pub quinary_label: Color,
    pub separator: Color,
    pub fill1: Color,
    pub fill2: Color,
    pub fill3: Color,
    pub fill4: Color,
    pub window_background: Color,
    /// The toolbar rows (one surface beside a docked sidebar, down to the page; the Separate
    /// tab bar shades its row on it, `controls.tab_bar.bar_fill_*`).
    pub toolbar_background: Color,
    /// Controls, fields and content panes.
    pub content_background: Color,
    /// The boxes of grouped forms.
    pub grouped_box: Color,
    pub sidebar_background: Color,
    pub sidebar_hover: Color,
    /// Grey selection of sidebars that don't select with the accent.
    pub sidebar_selection: Color,
    pub switch_off: Color,
    pub switch_knob: Color,
    pub slider_track: Color,
    pub segment_track: Color,
    pub segment_selection: Color,
    /// Text and glyphs on an accent fill.
    pub on_accent: Color,
    /// The window buttons of a window that is not in front.
    pub window_button_inactive: Color,
    /// The 1 px border of Increase Contrast and "Show Borders".
    pub contrast_border: Color,
    /// The accent blue under Increase Contrast.
    pub contrast_blue: Color,
    pub hues: Hues,
}

impl SystemColors {
    fn light() -> Self {
        Self {
            label: black(0.85),
            secondary_label: black(0.50),
            tertiary_label: black(0.26),
            quaternary_label: black(0.10),
            quinary_label: black(0.05),
            separator: black(0.10),
            fill1: black(0.10),
            fill2: black(0.08),
            fill3: black(0.05),
            fill4: black(0.03),
            // A light grey, not near-white, like Safari 27 (toolbar measured about #EEEEF0, tab
            // row about #E2E2E4): the glass capsules on it stand out.
            window_background: Color::rgb(0xECECEE),
            toolbar_background: Color::rgb(0xECECEE),
            content_background: WHITE,
            grouped_box: Color::rgb(0xF2F2F4),
            sidebar_background: Color::rgb(0xE8E8EA),
            sidebar_hover: black(0.04),
            sidebar_selection: black(0.08),
            // Mid greys: a white knob must read on a white card (contrast >= 1.3).
            switch_off: black(0.16),
            switch_knob: WHITE,
            slider_track: black(0.20),
            segment_track: black(0.09),
            segment_selection: WHITE,
            on_accent: WHITE,
            window_button_inactive: Color::rgb(0xA7A7A7),
            contrast_border: black(0.80),
            contrast_blue: Color::rgb(0x1E6EF4),
            hues: Hues::light(),
        }
    }

    fn dark() -> Self {
        Self {
            label: white(0.85),
            secondary_label: white(0.55),
            tertiary_label: white(0.25),
            quaternary_label: white(0.10),
            quinary_label: white(0.05),
            separator: white(0.12),
            fill1: white(0.14),
            fill2: white(0.10),
            fill3: white(0.06),
            fill4: white(0.04),
            window_background: Color::rgb(0x1E1E20),
            toolbar_background: Color::rgb(0x2C2C2E),
            content_background: Color::rgb(0x1C1C1E),
            grouped_box: white(0.05),
            sidebar_background: Color::rgb(0x19191B),
            sidebar_hover: white(0.06),
            sidebar_selection: white(0.12),
            switch_off: white(0.10),
            switch_knob: WHITE,
            slider_track: white(0.10),
            segment_track: white(0.10),
            segment_selection: white(0.22),
            on_accent: WHITE,
            window_button_inactive: white(0.22),
            contrast_border: white(0.80),
            contrast_blue: Color::rgb(0x5CB8FF),
            hues: Hues::dark(),
        }
    }
}

/// One text style: size, line height and the two weights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextStyle {
    pub size: f32,
    pub leading: f32,
    pub weight: u16,
    pub emphasized_weight: u16,
}

impl TextStyle {
    const fn new(size: f32, leading: f32, weight: u16, emphasized_weight: u16) -> Self {
        Self { size, leading, weight, emphasized_weight }
    }
}

tokens! {
    /// The type scale (the family is `appearance.font_family`).
    TextStyles {
        large_title: TextStyle = TextStyle::new(26.0, 32.0, 400, 700),
        title1: TextStyle = TextStyle::new(22.0, 26.0, 400, 700),
        title2: TextStyle = TextStyle::new(17.0, 22.0, 400, 700),
        title3: TextStyle = TextStyle::new(15.0, 20.0, 400, 600),
        headline: TextStyle = TextStyle::new(13.0, 16.0, 700, 800),
        body: TextStyle = TextStyle::new(13.0, 16.0, 400, 600),
        callout: TextStyle = TextStyle::new(12.0, 15.0, 400, 600),
        subheadline: TextStyle = TextStyle::new(11.0, 14.0, 400, 600),
        footnote: TextStyle = TextStyle::new(10.0, 13.0, 400, 600),
        caption1: TextStyle = TextStyle::new(10.0, 13.0, 400, 500),
        caption2: TextStyle = TextStyle::new(10.0, 13.0, 500, 600),
        /// The browser chrome's text: the address field, the tabs and the sidebar's rows. About
        /// 15 % over `body` (the user found the macOS sizes too small; the toolbar, tab bar and
        /// sidebar metrics are raised by the same share).
        chrome: TextStyle = TextStyle::new(15.0, 19.0, 400, 600),
        /// Settings (about 8-12 % off the iOS sizes on the content side, a little over the
        /// sidebar's body on the pane list): the pane list's labels, the pane header's title,
        /// the rows' titles, values (and the pop-ups' text), section captions and footnotes.
        settings_sidebar: TextStyle = TextStyle::new(14.5, 18.0, 400, 600),
        pane_title: TextStyle = TextStyle::new(16.0, 21.0, 400, 700),
        form_title: TextStyle = TextStyle::new(15.5, 20.0, 400, 700),
        form_value: TextStyle = TextStyle::new(14.0, 18.0, 400, 600),
        form_caption: TextStyle = TextStyle::new(13.5, 18.0, 400, 600),
        form_note: TextStyle = TextStyle::new(12.0, 15.0, 400, 600),
        /// The start page's clock: large and light.
        clock: TextStyle = TextStyle::new(88.0, 96.0, 200, 300),
        min_size: f32 = 10.0,
        /// Letter spacing by size, as `[size, tracking]`, ascending.
        tracking: Vec<[f32; 2]> = vec![
            [10.0, 0.12],
            [11.0, 0.06],
            [12.0, 0.0],
            [13.0, -0.08],
            [14.0, -0.15],
            [15.0, -0.23],
            [17.0, -0.43],
            [20.0, -0.45],
            [22.0, -0.26],
            [26.0, 0.22],
        ],
        /// Added to the body tracking: Inter is wider than the reference face.
        body_extra_tracking: f32 = -0.2,
        /// The display cut is used from this size.
        display_from: f32 = 20.0,
        fallback_family: String = "Noto Sans".into(),
        monospace_family: String = "JetBrains Mono".into(),
    }
}

/// `[theme]`: colours per scheme and the type scale.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeTokens {
    pub light: SystemColors,
    pub dark: SystemColors,
    pub text: TextStyles,
}

impl Default for ThemeTokens {
    fn default() -> Self {
        Self { light: SystemColors::light(), dark: SystemColors::dark(), text: TextStyles::default() }
    }
}

/// The colour scheme in effect (`appearance.theme` with `auto` already decided).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scheme {
    #[default]
    Light,
    Dark,
}

/// The glass values in effect: the slider and the accessibility settings applied.
#[derive(Clone, Debug, PartialEq)]
pub struct GlassLook {
    /// False in flat mode: no glass layers at all.
    pub liquid: bool,
    /// The slider position used (1 under Reduce Transparency).
    pub amount: f32,
    pub floor: Color,
    pub floor_weight: f32,
    pub menu_floor_weight: f32,
    pub colour_transmission: f32,
    pub blur_sigma: f32,
    pub clear_blur_sigma: f32,
    /// Factor on `optics.refraction_strength`.
    pub refraction_scale: f32,
    pub edge_opacity: f32,
    /// The tokens that don't depend on slider or scheme.
    pub optics: Glass,
}

/// A snapshot of the design tokens for one scheme, accent, glass amount and accessibility
/// setting. Geometry of the window chrome stays in `config.layout`.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub scheme: Scheme,
    pub accent: Color,
    pub colors: SystemColors,
    pub text: TextStyles,
    pub glass: GlassLook,
    pub motion: Motion,
    pub controls: Controls,
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub increase_contrast: bool,
    /// The border to draw around controls and panels (Increase Contrast, Show Borders).
    pub border: Option<Color>,
}

/// Linear through the slider's three notches (0, 0.5, 1).
fn at_notches([low, middle, high]: [f32; 3], amount: f32) -> f32 {
    if amount <= 0.5 {
        low + (middle - low) * amount * 2.0
    } else {
        middle + (high - middle) * (amount - 0.5) * 2.0
    }
}

impl Theme {
    /// `accent` is `appearance.accent`: a system hue of either scheme becomes this scheme's
    /// variant, any other colour is kept. `glass_amount` is `glass.amount`.
    pub fn resolve(
        config: &Config,
        scheme: Scheme,
        accent: Color,
        glass_amount: f32,
        accessibility: &Accessibility,
    ) -> Self {
        let tokens = &config.theme;
        let optics = &config.glass;
        let dark = scheme == Scheme::Dark;
        let colors = if dark { tokens.dark } else { tokens.light };

        let increase_contrast = accessibility.increase_contrast;
        let reduce_transparency = accessibility.reduce_transparency || increase_contrast;

        let hue = [tokens.light.hues, tokens.dark.hues]
            .iter()
            .find_map(|hues| hues.all().iter().position(|&c| c == accent));
        let accent = match hue {
            // Index 0 is blue.
            Some(0) if increase_contrast => colors.contrast_blue,
            Some(index) => colors.hues.all()[index],
            None => accent,
        };

        let amount = if reduce_transparency {
            1.0
        } else if glass_amount.is_finite() {
            glass_amount.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let blur = at_notches(optics.blur_scale, amount)
            * if reduce_transparency { optics.reduce_transparency_blur_scale } else { 1.0 };
        let floor_weight =
            at_notches(if dark { optics.floor_weight_dark } else { optics.floor_weight_light }, amount);

        let glass = GlassLook {
            liquid: optics.style == GlassStyle::Liquid,
            amount,
            floor: if dark { optics.floor_dark } else { optics.floor_light },
            floor_weight,
            menu_floor_weight: (floor_weight + (1.0 - floor_weight) * optics.large_opacity).min(1.0),
            colour_transmission: optics.colour_transmission,
            blur_sigma: optics.blur_sigma * blur,
            clear_blur_sigma: optics.clear_blur_sigma * blur,
            refraction_scale: at_notches(optics.refraction_scale, amount),
            edge_opacity: if dark { optics.edge_opacity_dark } else { optics.edge_opacity_light },
            optics: optics.clone(),
        };

        Self {
            scheme,
            accent,
            colors,
            text: tokens.text.clone(),
            glass,
            motion: config.motion.clone(),
            controls: config.controls.clone(),
            reduce_motion: accessibility.reduce_motion,
            reduce_transparency,
            increase_contrast,
            border: (increase_contrast || accessibility.show_borders).then_some(colors.contrast_border),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(config: &Config, scheme: Scheme, amount: f32, accessibility: &Accessibility) -> Theme {
        Theme::resolve(config, scheme, config.appearance.accent, amount, accessibility)
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn the_slider_runs_through_its_three_notches() {
        let config = Config::default();
        let none = Accessibility::default();
        for (amount, light, dark, blur, refraction) in
            [(0.0, 0.30, 0.30, 0.7, 1.0), (0.5, 0.58, 0.55, 1.0, 1.0), (1.0, 0.90, 0.88, 1.3, 0.6)]
        {
            let l = resolve(&config, Scheme::Light, amount, &none).glass;
            let d = resolve(&config, Scheme::Dark, amount, &none).glass;
            assert!(near(l.floor_weight, light) && near(d.floor_weight, dark), "{amount}");
            assert!(near(l.blur_sigma, 10.0 * blur) && near(l.refraction_scale, refraction), "{amount}");
        }
        assert!(near(resolve(&config, Scheme::Light, 7.0, &none).glass.amount, 1.0));
        assert!(near(resolve(&config, Scheme::Light, f32::NAN, &none).glass.amount, 0.5));
    }

    #[test]
    fn accessibility_makes_glass_opaque_and_adds_borders() {
        let config = Config::default();
        let reduced = Accessibility { reduce_transparency: true, ..Default::default() };
        let t = resolve(&config, Scheme::Light, 0.0, &reduced);
        assert!(near(t.glass.amount, 1.0) && near(t.glass.blur_sigma, 10.0 * 1.3 * 1.5));
        assert!(t.border.is_none());
        let contrast = Accessibility { increase_contrast: true, ..Default::default() };
        let t = resolve(&config, Scheme::Dark, 0.0, &contrast);
        assert!(t.reduce_transparency && t.border.is_some());
        assert_eq!(t.accent, Color::rgb(0x5CB8FF));
        let borders = Accessibility { show_borders: true, ..Default::default() };
        let t = resolve(&config, Scheme::Light, 0.5, &borders);
        assert!(!t.reduce_transparency && t.border.is_some());
    }

    #[test]
    fn the_accent_follows_the_scheme_and_custom_colours_stay() {
        let config = Config::default();
        let none = Accessibility::default();
        assert_eq!(resolve(&config, Scheme::Light, 0.5, &none).accent, Color::rgb(0x0088FF));
        assert_eq!(resolve(&config, Scheme::Dark, 0.5, &none).accent, Color::rgb(0x0091FF));
        let custom = Color::rgb(0x123456);
        assert_eq!(Theme::resolve(&config, Scheme::Dark, custom, 0.5, &none).accent, custom);
    }

    #[test]
    fn flat_mode_has_no_glass() {
        let mut config = Config::default();
        config.glass.style = GlassStyle::Flat;
        assert!(!resolve(&config, Scheme::Light, 0.5, &Accessibility::default()).glass.liquid);
    }

    #[test]
    fn greys_never_lean_warm() {
        let config = Config::default();
        let mut greys = vec![config.glass.floor_light, config.glass.floor_dark];
        for colors in [config.theme.light, config.theme.dark] {
            greys.extend([
                colors.window_background,
                colors.toolbar_background,
                colors.content_background,
                colors.sidebar_background,
            ]);
        }
        greys.push(config.theme.light.grouped_box);
        for grey in greys {
            assert!(grey.r <= grey.b && grey.b - grey.r <= 6, "{grey:?}");
        }
    }

    /// Light chrome is a light grey like Safari's, not near-white, so the (lighter) glass on it
    /// stands out: toolbar about #ECECEE, the glass floor lighter.
    #[test]
    fn light_chrome_is_darker_than_its_glass() {
        let config = Config::default();
        let c = config.theme.light;
        let floor = config.glass.floor_light;
        assert!((0xE6..=0xF0).contains(&c.toolbar_background.g), "{:?}", c.toolbar_background);
        assert!(c.sidebar_background.g <= c.toolbar_background.g);
        assert!(floor.g >= c.toolbar_background.g + 8, "glass floor {floor:?}");
        assert!(c.grouped_box.g < c.content_background.g);
    }

    /// Every token design-spec §2.3 and §3 name has a key in the default configuration.
    #[test]
    fn every_spec_token_exists() {
        let table = toml::Table::try_from(Config::default()).unwrap();
        let has = |path: &str| {
            let mut keys = path.split('.');
            let first = keys.next().and_then(|k| table.get(k));
            keys.fold(first, |value, k| value.and_then(|v| v.get(k))).is_some()
        };
        let paths = [
            // §2.3 motion
            "motion.hover.fade_in motion.hover.fade_out motion.press.duration motion.press_release.bounce",
            "motion.toggle motion.knob_lift motion.selection motion.morph_open motion.morph_close",
            "motion.menu_plain.fade_in motion.menu_plain.fade_out motion.sheet motion.sheet_dim",
            "motion.overview motion.layout motion.tooltip.delay motion.tooltip.repeat_delay",
            "motion.tooltip.fade motion.bounce_click motion.bounce_click_scale",
            "motion.reduce_duration_scale motion.reduce_cross_fade",
            // §3.1 sizes
            "controls.sizes.mini controls.sizes.small controls.sizes.medium controls.sizes.large",
            "controls.sizes.extra_large.popup_radius controls.text_field.height controls.text_field.radius",
            "controls.text_field.caret_width controls.text_field.selection_opacity_light",
            "controls.text_field.search.clear_size controls.text_field.address.progress_height",
            // §3.2 toolbar
            "layout.capsule_height layout.toolbar_cell_width layout.capsule_gap layout.bar_height",
            "layout.capsule_top controls.toolbar.glyph_size controls.toolbar.glyph_opacity",
            "controls.toolbar.divider_width controls.toolbar.divider_inset",
            "controls.hover_shine.opacity_light controls.hover_shine.opacity_dark",
            "controls.hover_shine.max_width controls.hover_shine.reach controls.hover_shine.fade_in",
            "controls.hover_fill.opacity_light controls.hover_fill.opacity_dark controls.hover_fill.fade_in",
            // §3.3 switch, §3.4 slider, §3.5 segmented
            "controls.switch.mini controls.switch.regular controls.switch.large controls.switch.compact",
            "controls.switch.press_scale_x controls.switch.press_scale_y controls.switch.press_lean",
            "controls.switch.drag_tracking",
            "controls.switch.disabled_opacity controls.switch.contact_shadow controls.switch.ambient_shadow",
            "controls.switch.knob_rim_width controls.switch.knob_rim_opacity",
            "theme.light.switch_off theme.dark.switch_knob controls.slider.track_height",
            "controls.slider.tick_share theme.light.slider_track controls.segmented.radius",
            "controls.segmented.inset controls.segmented.drag_scale controls.segmented.font_size",
            "theme.light.segment_track theme.dark.segment_selection",
            // §3.6 menus, §3.7 popovers, §3.8 sheets and alerts, §3.9 tooltips
            "controls.menu.font_size controls.menu.row_height controls.menu.highlight_height",
            "controls.menu.highlight_inset controls.menu.highlight_radius controls.menu.separator_width",
            "controls.menu.separator_margin glass.large_opacity controls.popover.radius",
            "controls.popover.padding controls.popover.min_width controls.sheet.radius controls.sheet.inset",
            "controls.popover.arrow_width controls.popover.arrow_height controls.popover.arrow_tip_radius",
            "controls.popover.arrow_base_radius controls.popover.arrow_gap",
            "controls.alert.width controls.alert.radius controls.alert.text_inset",
            "controls.alert.button_inset controls.alert.button_height controls.alert.button_gap",
            "controls.alert.icon_size controls.tooltip.font_size controls.tooltip.padding_x",
            "controls.tooltip.padding_y controls.tooltip.radius controls.tooltip.max_chars",
            // §3.10 colours
            "theme.light.hues.blue theme.light.hues.red theme.light.hues.orange theme.light.hues.yellow",
            "theme.light.hues.green theme.light.hues.mint theme.light.hues.teal theme.light.hues.cyan",
            "theme.light.hues.indigo theme.light.hues.purple theme.light.hues.pink",
            "theme.dark.hues.graphite theme.light.contrast_blue theme.light.separator theme.light.fill1",
            "theme.light.fill2 theme.light.fill3 theme.light.fill4 theme.light.window_background",
            "theme.light.content_background theme.light.grouped_box theme.light.sidebar_background",
            // §3.11 typography
            "theme.text.large_title theme.text.title1 theme.text.title2 theme.text.title3",
            "theme.text.headline theme.text.body theme.text.callout theme.text.subheadline",
            "theme.text.footnote theme.text.caption1 theme.text.caption2 theme.text.min_size",
            "theme.text.tracking theme.text.body_extra_tracking theme.text.display_from",
            "theme.text.fallback_family theme.text.monospace_family appearance.font_family",
            // §3.12 sidebar
            "controls.sidebar.small controls.sidebar.medium controls.sidebar.large",
            "controls.sidebar.selection_height controls.sidebar.selection_radius",
            "controls.sidebar.selection_inset controls.sidebar.header_size controls.sidebar.header_gap",
            "theme.light.sidebar_selection theme.light.sidebar_hover layout.sidebar_width",
            // §3.13 window buttons
            "layout.traffic_light_size layout.traffic_light_gap layout.traffic_light_center_x",
            "layout.traffic_light_center_y layout.traffic_light_content_start window.light_close",
            "window.light_minimize window.light_zoom theme.light.window_button_inactive",
            "controls.window_buttons.rim_darken controls.window_buttons.glyph_extent",
            "controls.window_buttons.glyph_stroke controls.window_buttons.zoom_gap",
            "controls.window_buttons.depth",
            "layout.window_corner_radius window.resize_border_px",
            // §3.14 hover and press
            "controls.buttons.prominent_hover_lighten",
            "controls.menu.blink controls.focus_ring.width glass.style glass.amount",
        ];
        for path in paths.iter().flat_map(|line| line.split_whitespace()) {
            assert!(has(path), "missing token {path}");
        }
    }
}
