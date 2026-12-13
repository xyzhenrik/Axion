//! The design tokens the kit draws from: the resolved [`Theme`] of `axion-config` plus the
//! [`MotionTable`] of `axion-anim`, and the semantic names builders use instead of numbers
//! ([`ControlSize`], [`TextRole`], [`ColorRole`]).

use axion_anim::{Motion as AnimMotion, MotionTable, ReduceMotion};
use axion_config::{
    Color, Config, FadeToken, Layout, Motion, Scheme, SizeToken, SpringToken, SystemColors, TextStyle, Theme,
};

use crate::node::Ink;

/// The five control sizes of spec §3.1 (mini to medium are rounded rectangles, large and extra
/// large capsules).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ControlSize {
    Mini,
    Small,
    #[default]
    Medium,
    Large,
    ExtraLarge,
}

/// The text styles of spec §3.11.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextRole {
    LargeTitle,
    Title1,
    Title2,
    Title3,
    Headline,
    #[default]
    Body,
    Callout,
    Subheadline,
    Footnote,
    Caption1,
    Caption2,
    /// The browser chrome (address field, tabs, sidebar rows): `theme.text.chrome`.
    Chrome,
    /// Settings' pane list labels, pane header title, row titles, values, section captions and
    /// footnotes: `theme.text.settings_sidebar`, `pane_title`, `form_title`, `form_value`,
    /// `form_caption`, `form_note`.
    SettingsSidebar,
    PaneTitle,
    FormTitle,
    FormValue,
    FormCaption,
    FormNote,
    /// The start page's clock: `theme.text.clock`.
    Clock,
}

/// Named colours of the current scheme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorRole {
    #[default]
    Label,
    SecondaryLabel,
    TertiaryLabel,
    QuaternaryLabel,
    Separator,
    Fill1,
    Fill2,
    Fill3,
    Fill4,
    /// The off colour of a switch's track and the unfilled part of a slider's.
    SwitchOff,
    SliderTrack,
    WindowBackground,
    ContentBackground,
    GroupedBox,
    SidebarBackground,
    Accent,
    OnAccent,
    Destructive,
}

/// Interaction timings and distances: `controls.interaction` and
/// `motion.scale_transition_from` (see [`Tuning::from_config`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// Seconds a press must be held to count as a long press.
    pub long_press: f32,
    /// Two clicks within this many seconds are a double click.
    pub double_click: f32,
    /// A press that moves further than this (pt) is a drag, not a click.
    pub drag_threshold: f32,
    /// Start (and end) scale of [`crate::Transition::Scale`].
    pub scale_from: f32,
}

impl Default for Tuning {
    fn default() -> Self {
        Self::from_config(&Config::default())
    }
}

impl Tuning {
    /// The config's values; a non-finite or non-positive one keeps its default.
    pub fn from_config(config: &Config) -> Self {
        let i = &config.controls.interaction;
        let d = axion_config::Interaction::default();
        let pick = |v: f32, fallback: f32| if v.is_finite() && v > 0.0 { v } else { fallback };
        Self {
            long_press: pick(i.long_press, d.long_press),
            double_click: pick(i.double_click, d.double_click),
            drag_threshold: pick(i.drag_threshold, d.drag_threshold),
            scale_from: pick(
                config.motion.scale_transition_from,
                axion_config::Motion::default().scale_transition_from,
            ),
        }
    }
}

/// A theme snapshot plus the motion table resolved from it.
#[derive(Clone, Debug)]
pub struct KitTheme {
    pub theme: Theme,
    pub motion: MotionTable,
    /// `appearance.text_scale`.
    pub text_scale: f32,
    /// `appearance.destructive`.
    pub destructive: Color,
    /// Interaction timings (`controls.interaction`); [`crate::Ui`] takes them with the theme.
    pub tuning: Tuning,
    /// Window chrome geometry (`[layout]`: toolbar, capsules, sidebar, window buttons).
    pub layout: Layout,
    /// The colours of the other scheme: content on glass that flipped against the appearance.
    pub flipped: SystemColors,
}

impl KitTheme {
    /// Resolves the theme for `scheme` from the config (accent, glass amount and accessibility
    /// from their config keys).
    pub fn from_config(config: &Config, scheme: Scheme) -> Self {
        let theme = Theme::resolve(
            config,
            scheme,
            config.appearance.accent,
            config.glass.amount,
            &config.preferences.accessibility,
        );
        let mut kit = Self::new(theme);
        if config.appearance.text_scale.is_finite() && config.appearance.text_scale > 0.0 {
            kit.text_scale = config.appearance.text_scale;
        }
        kit.destructive = config.appearance.destructive;
        kit.tuning = Tuning::from_config(config);
        kit.layout = config.layout.clone();
        kit.flipped = match scheme {
            Scheme::Light => config.theme.dark,
            Scheme::Dark => config.theme.light,
        };
        kit
    }

    /// Wraps an already resolved theme.
    pub fn new(theme: Theme) -> Self {
        let motion = motion_table(&theme.motion, theme.reduce_motion);
        let destructive = theme.colors.hues.red;
        let flipped = theme.colors;
        let layout = Layout::default();
        Self { theme, motion, text_scale: 1.0, destructive, tuning: Tuning::default(), layout, flipped }
    }

    /// Whether glass is drawn as glass (false: Flat mode, no glass layers at all).
    pub fn liquid(&self) -> bool {
        self.theme.glass.liquid
    }

    pub fn glass_style(&self) -> axion_glass::Style {
        if self.liquid() { axion_glass::Style::Liquid } else { axion_glass::Style::Flat }
    }

    pub fn size(&self, size: ControlSize) -> SizeToken {
        let s = &self.theme.controls.sizes;
        match size {
            ControlSize::Mini => s.mini,
            ControlSize::Small => s.small,
            ControlSize::Medium => s.medium,
            ControlSize::Large => s.large,
            ControlSize::ExtraLarge => s.extra_large,
        }
    }

    /// The text style with `appearance.text_scale` applied (never below `theme.text.min_size`).
    pub fn text_style(&self, role: TextRole) -> TextStyle {
        let t = &self.theme.text;
        let mut style = match role {
            TextRole::LargeTitle => t.large_title,
            TextRole::Title1 => t.title1,
            TextRole::Title2 => t.title2,
            TextRole::Title3 => t.title3,
            TextRole::Headline => t.headline,
            TextRole::Body => t.body,
            TextRole::Callout => t.callout,
            TextRole::Subheadline => t.subheadline,
            TextRole::Footnote => t.footnote,
            TextRole::Caption1 => t.caption1,
            TextRole::Caption2 => t.caption2,
            TextRole::Chrome => t.chrome,
            TextRole::SettingsSidebar => t.settings_sidebar,
            TextRole::PaneTitle => t.pane_title,
            TextRole::FormTitle => t.form_title,
            TextRole::FormValue => t.form_value,
            TextRole::FormCaption => t.form_caption,
            TextRole::FormNote => t.form_note,
            TextRole::Clock => t.clock,
        };
        if self.text_scale != 1.0 {
            let ratio = style.leading / style.size.max(f32::EPSILON);
            style.size = (style.size * self.text_scale).max(t.min_size);
            style.leading = style.size * ratio;
        }
        style
    }

    /// Straight sRGB in 0–1.
    pub fn color(&self, role: ColorRole) -> [f32; 4] {
        self.color_on(role, None)
    }

    /// The colour on a surface showing the light (`Some(true)`) or dark face; `None` follows
    /// the appearance. Accent, on-accent and destructive stay.
    pub fn color_on(&self, role: ColorRole, face: Option<bool>) -> [f32; 4] {
        let appearance_light = self.theme.scheme == Scheme::Light;
        let c = if face.is_some_and(|light| light != appearance_light) {
            &self.flipped
        } else {
            &self.theme.colors
        };
        rgba(match role {
            ColorRole::Label => c.label,
            ColorRole::SecondaryLabel => c.secondary_label,
            ColorRole::TertiaryLabel => c.tertiary_label,
            ColorRole::QuaternaryLabel => c.quaternary_label,
            ColorRole::Separator => c.separator,
            ColorRole::Fill1 => c.fill1,
            ColorRole::Fill2 => c.fill2,
            ColorRole::Fill3 => c.fill3,
            ColorRole::Fill4 => c.fill4,
            ColorRole::SwitchOff => c.switch_off,
            ColorRole::SliderTrack => c.slider_track,
            ColorRole::WindowBackground => c.window_background,
            ColorRole::ContentBackground => c.content_background,
            ColorRole::GroupedBox => c.grouped_box,
            ColorRole::SidebarBackground => c.sidebar_background,
            ColorRole::Accent => self.theme.accent,
            ColorRole::OnAccent => self.theme.colors.on_accent,
            ColorRole::Destructive => self.destructive,
        })
    }
}

impl KitTheme {
    /// Resolves a paint colour for a surface face (see [`KitTheme::color_on`]).
    pub fn ink(&self, ink: Ink, face: Option<bool>) -> [f32; 4] {
        match ink {
            Ink::Rgba(color) => color,
            Ink::Role(role, opacity) => {
                let [r, g, b, a] = self.color_on(role, face);
                [r, g, b, a * opacity]
            }
        }
    }
}

/// A config colour as straight sRGB in 0–1.
pub fn rgba(c: Color) -> [f32; 4] {
    c.to_f32()
}

fn spring(token: SpringToken) -> AnimMotion {
    AnimMotion::spring(token.duration, token.bounce)
}

fn fade(seconds: f32) -> AnimMotion {
    AnimMotion::linear(seconds)
}

/// The motion table for `[motion]` with the Reduce Motion policy.
pub fn motion_table(motion: &Motion, reduce_motion: bool) -> MotionTable {
    let FadeToken { fade_in: hover_in, fade_out: hover_out } = motion.hover;
    let FadeToken { fade_in: menu_in, fade_out: menu_out } = motion.menu_plain;
    let mut table = MotionTable::from_lookup(|key| {
        Some(match key {
            "hover_in" => fade(hover_in),
            "hover_out" => fade(hover_out),
            "press_in" => spring(motion.press),
            "press_release" => spring(motion.press_release),
            "toggle" => spring(motion.toggle),
            "knob_lift" => spring(motion.knob_lift),
            "selection" => spring(motion.selection),
            "morph_open" => spring(motion.morph_open),
            "morph_close" => spring(motion.morph_close),
            "popover_in" => spring(motion.popover_in),
            "popover_out" => fade(motion.popover_out),
            "split" => spring(motion.split),
            "swap" => spring(motion.swap),
            "menu_in" => fade(menu_in),
            "menu_out" => fade(menu_out),
            "sheet" => spring(motion.sheet),
            "overview" => spring(motion.overview),
            "layout" => spring(motion.layout),
            "sidebar" => spring(motion.sidebar),
            "sidebar_chrome" => spring(motion.sidebar_chrome),
            "reorder" => spring(motion.reorder),
            "tooltip_fade" => fade(motion.tooltip.fade),
            "bounce_click" => spring(motion.bounce_click),
            "skip_turn" => spring(motion.skip_turn),
            "tab_bar" => spring(motion.tab_bar),
            "tab_bar_content" => spring(motion.tab_bar_content),
            "tab_bar_layout" => spring(motion.tab_bar_layout),
            "tab_select_in" => spring(motion.tab_select_in),
            "tab_select_out" => fade(motion.tab_select_out),
            _ => return None,
        })
    });
    table.reduce = ReduceMotion {
        enabled: reduce_motion,
        duration_scale: motion.reduce_duration_scale,
        crossfade: motion.reduce_cross_fade,
    };
    table.bounce_scale = motion.bounce_click_scale;
    table.tooltip_delay = motion.tooltip.delay;
    table
}

#[cfg(test)]
mod tests {
    use axion_anim::MotionToken;

    use super::*;

    /// WCAG relative luminance of an sRGB colour composited over `under`.
    fn luminance(c: [f32; 4], under: [f32; 3]) -> f32 {
        let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        let ch = |i: usize| lin(c[i] * c[3] + under[i] * (1.0 - c[3]));
        0.2126 * ch(0) + 0.7152 * ch(1) + 0.0722 * ch(2)
    }

    /// A white knob must stand out from the light track it sits on (on a white card, the
    /// worst case): contrast of at least 1.3, or a visible rim.
    #[test]
    fn light_knobs_stand_out_from_their_tracks() {
        let kit = KitTheme::from_config(&Config::default(), Scheme::Light);
        let white = [1.0, 1.0, 1.0];
        let knob = luminance(kit.color(ColorRole::OnAccent), white);
        for role in [ColorRole::SliderTrack, ColorRole::SwitchOff] {
            let track = luminance(kit.color(role), white);
            let ratio = (knob + 0.05) / (track + 0.05);
            assert!(ratio >= 1.3, "{role:?}: {ratio}");
        }
        let switch = &kit.theme.controls.switch;
        assert!(switch.knob_rim_width >= 0.5 && switch.knob_rim_opacity >= 0.1);
        assert!(switch.contact_shadow.opacity + switch.ambient_shadow.opacity >= 0.3);
    }

    #[test]
    fn every_motion_token_comes_from_config() {
        let mut config = Config::default();
        config.motion.sheet = SpringToken::new(0.9, 0.1);
        config.motion.hover.fade_out = 0.3;
        let kit = KitTheme::from_config(&config, Scheme::Light);
        assert_eq!(kit.motion.resolve(MotionToken::Sheet), AnimMotion::spring(0.9, 0.1));
        assert_eq!(kit.motion.resolve(MotionToken::HoverOut), AnimMotion::linear(0.3));
        assert_eq!(kit.motion.tooltip_delay, config.motion.tooltip.delay);
        // Every token key is mapped (the lookup returns None only for unknown keys).
        for token in MotionToken::ALL {
            let table = motion_table(&config.motion, false);
            assert!(
                matches!(table.resolve(token), AnimMotion::Spring(_) | AnimMotion::Linear { .. }),
                "{token:?}"
            );
        }
    }

    #[test]
    fn reduce_motion_comes_from_accessibility() {
        let mut config = Config::default();
        config.preferences.accessibility.reduce_motion = true;
        let kit = KitTheme::from_config(&config, Scheme::Dark);
        assert!(!kit.motion.moves());
        assert_eq!(kit.motion.reduce.crossfade, config.motion.reduce_cross_fade);
    }

    #[test]
    fn tuning_comes_from_config() {
        let mut config = Config::default();
        assert_eq!(
            Tuning::default(),
            Tuning { long_press: 0.5, double_click: 0.4, drag_threshold: 4.0, scale_from: 0.92 }
        );
        config.controls.interaction.long_press = 0.8;
        config.controls.interaction.drag_threshold = -1.0;
        config.motion.scale_transition_from = 0.8;
        let kit = KitTheme::from_config(&config, Scheme::Light);
        assert_eq!(kit.tuning.long_press, 0.8);
        assert_eq!(kit.tuning.drag_threshold, 4.0);
        assert_eq!(kit.tuning.scale_from, 0.8);
    }

    #[test]
    fn text_scale_scales_sizes() {
        let mut config = Config::default();
        config.appearance.text_scale = 2.0;
        let kit = KitTheme::from_config(&config, Scheme::Light);
        let body = config.theme.text.body;
        assert_eq!(kit.text_style(TextRole::Body).size, body.size * 2.0);
        assert!((kit.text_style(TextRole::Body).leading - body.leading * 2.0).abs() < 1e-4);
    }
}
