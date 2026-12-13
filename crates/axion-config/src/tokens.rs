//! Design tokens of the rebuilt interface: the `[glass]`, `[motion]`, `[controls]` and
//! `[notifications]` sections. Values come from the macOS design spec; sizes are logical px
//! (1 pt = 1 px at scale 1), times are seconds, opacities and shares are 0-1.

use serde::{Deserialize, Serialize};

use crate::Color;

/// Declares a token struct together with its defaults, so every value is written once.
macro_rules! tokens {
    (
        $(#[$meta:meta])*
        $name:ident { $($(#[$fmeta:meta])* $field:ident: $ty:ty = $default:expr,)+ }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct $name {
            $($(#[$fmeta])* pub $field: $ty,)+
        }

        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $default,)+ }
            }
        }
    };
}
pub(crate) use tokens;

// ---------------------------------------------------------------------------------------------
// [glass]

/// How the chrome is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GlassStyle {
    /// Liquid Glass.
    #[default]
    Liquid,
    /// The performance mode: opaque surfaces and no glass passes at all.
    Flat,
}

/// A soft black shadow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shadow {
    pub offset_y: f32,
    pub blur: f32,
    pub opacity: f32,
}

impl Shadow {
    const fn new(offset_y: f32, blur: f32, opacity: f32) -> Self {
        Self { offset_y, blur, opacity }
    }
}

tokens! {
    /// `[glass]`: the Liquid Glass slider (`style`, `amount`) and the internal optics tokens.
    /// Values given as three numbers are the slider at 0 (clear), 0.5 and 1 (tinted).
    Glass {
        style: GlassStyle = GlassStyle::Liquid,
        /// The one user-facing glass control, from clear (0) to tinted (1).
        amount: f32 = 0.5,
        /// Share of the backdrop's chroma (OKLCh, hue exact) the glass keeps at the slider's
        /// middle: a red wallpaper shows red, blue shows blue. The slider scales it from clear
        /// (more) to tinted (less); lightness is darkened or lightened separately, never the hue.
        colour_transmission: f32 = 0.65,
        /// Share of its chroma dark glass keeps at the lowest lightness (a dark, vivid colour
        /// reads as muddy): chroma is compressed there, never the hue changed.
        dark_low_chroma: f32 = 0.55,
        /// Contrast ratio the glass face keeps against its label colour (dark labels on light
        /// glass, white on dark glass): below it the glass's lightness moves, never its chroma.
        text_contrast: f32 = 4.5,
        /// Neutral grey the backdrop is mixed towards. Light glass's is nearly white, so it stays
        /// clearly lighter than the light-grey chrome it lies on (`theme.light.toolbar_background`).
        floor_light: Color = Color::rgb(0xFCFCFD),
        floor_dark: Color = Color::rgb(0x1E1E20),
        floor_weight_light: [f32; 3] = [0.30, 0.58, 0.90],
        /// Small light glass (toolbar capsules) is then lifted this share (times its floor
        /// weight, so the slider's clear end stays clear) of the way to white, its lightness only
        /// (the colour behind keeps its share): it stays clearly lighter than the grey chrome.
        /// Large glass is not lifted.
        lift_light: f32 = 0.4,
        floor_weight_dark: [f32; 3] = [0.30, 0.55, 0.88],
        /// Large glass (menus, sidebars) is more opaque: share of the remaining way to the floor.
        large_opacity: f32 = 0.4,
        /// Shorter side from which glass counts as large (band, shadow, opacity).
        large_size: f32 = 120.0,
        /// Blur of regular glass (Gaussian sigma).
        blur_sigma: f32 = 10.0,
        /// Blur of clear glass (over media).
        clear_blur_sigma: f32 = 3.0,
        blur_scale: [f32; 3] = [0.7, 1.0, 1.3],
        refraction_scale: [f32; 3] = [1.0, 1.0, 0.6],
        /// Extra blur factor under Reduce Transparency.
        reduce_transparency_blur_scale: f32 = 1.5,
        /// Black dimming layer under clear glass on bright backdrops.
        clear_dim: f32 = 0.35,
        /// Width of the refracting edge band of large panes and of small controls.
        band_large: f32 = 7.0,
        band_small: f32 = 4.0,
        /// How much of the backdrop's lightness (never its hue) shows in the edge band of dark
        /// glass, and of light glass (0: light glass is one piece up to its rim, no band).
        band_reveal: f32 = 0.2,
        band_reveal_light: f32 = 0.0,
        /// Share of the sharp backdrop in the edge band (0 = all frosted).
        edge_clarity: f32 = 0.0,
        /// Displacement at the outer edge as a share of the band width.
        refraction_strength: f32 = 0.5,
        /// Index of refraction of the glass.
        ior: f32 = 1.5,
        /// Exponent of the squircle lens height profile.
        profile_exponent: f32 = 4.0,
        /// Smoothing of continuous corners (0 = circular, Apple about 0.6).
        corner_smoothing: f32 = 0.6,
        /// Chromatic dispersion at the very edge (px); 0 is off.
        dispersion: f32 = 0.0,
        rim_width: f32 = 1.0,
        /// Lightness the lit rim adds, on light and on dark glass.
        rim_light: f32 = 0.35,
        rim_dark: f32 = 0.22,
        /// Broad highlight on the lit side of the edge band, on dark and on light glass (light
        /// glass: barely, or the band reads as a lighter ring).
        specular: f32 = 0.06,
        specular_light: f32 = 0.0,
        /// Direction of the fixed key light (degrees).
        light_angle: f32 = -50.0,
        /// The dark outer hairline outside the rim.
        edge_width: f32 = 0.5,
        edge_opacity_light: f32 = 0.12,
        edge_opacity_dark: f32 = 0.35,
        shadow_large: Shadow = Shadow::new(2.0, 16.0, 0.18),
        shadow_small: Shadow = Shadow::new(1.5, 8.0, 0.12),
        /// Extra shadow strength over busy backdrops.
        shadow_busy_gain: f32 = 0.4,
        /// Shapes of one container merge within this distance.
        container_spacing: f32 = 10.0,
        /// Width of the border of Increase Contrast and Show Borders.
        contrast_border_width: f32 = 1.0,
        /// Backdrop lightness (OKLab) below which small glass turns dark, and above which it
        /// turns light again.
        flip_dark_below: f32 = 0.45,
        flip_light_above: f32 = 0.6,
        /// The lens a pressed or dragged thumb turns into (switch and slider knobs, a segmented
        /// control's selection): clear, never blurred. How much smaller the content under it
        /// looks: it shows this share of its shorter half side more on every side (0 = none;
        /// iPadOS' switch: the track inside looks 1.29 times smaller across, 1.16 along).
        lens_minify: f32 = 0.27,
        /// Width of the lens's refracting rim.
        lens_band: f32 = 9.0,
        /// Displacement at the lens's outer edge as a share of `lens_band`: positive shows
        /// content from outside the lens there, negative from inside (iPadOS: the track wraps
        /// round the lens's end up to its rim).
        lens_refraction: f32 = -0.6,
        /// Colour split at the lens's rim (px); 0 is off.
        lens_dispersion: f32 = 0.6,
        /// Lightness of the lens's specular rim (along its top and bottom).
        lens_rim: f32 = 0.25,
        /// Brightening of the lens body toward white (OKLab lightness share) in the light
        /// appearance (0: the lens shows the content's own colour) and in the dark one (a
        /// smoky lift over dark content).
        lens_lift: f32 = 0.0,
        lens_lift_dark: f32 = 0.12,
        /// Darkening of the lens's rim band at its ends (OKLab lightness share at the edge,
        /// fading inward over `lens_band`), and the opacity and width of its dark hairline just
        /// outside.
        lens_shade: f32 = 0.3,
        lens_edge: f32 = 0.5,
        lens_edge_width: f32 = 1.0,
    }
}

// ---------------------------------------------------------------------------------------------
// [motion]

/// A spring as duration (s) and bounce (0 = critically damped).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpringToken {
    pub duration: f32,
    pub bounce: f32,
}

impl SpringToken {
    pub const fn new(duration: f32, bounce: f32) -> Self {
        Self { duration, bounce }
    }
}

impl Default for SpringToken {
    /// The "smooth" preset.
    fn default() -> Self {
        Self::new(0.5, 0.0)
    }
}

/// A linear fade (where the spec uses no spring).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FadeToken {
    pub fade_in: f32,
    pub fade_out: f32,
}

tokens! {
    /// When tooltips appear.
    TooltipTiming {
        /// Wait before a tooltip, for every tooltip (buttons, tabs, the sidebar, page elements):
        /// the pointer must rest this long (seconds). Page tooltips never skip it.
        delay: f32 = 0.6,
        /// Wait while moving on to a neighbouring toolbar button (not for page tooltips).
        repeat_delay: f32 = 0.0,
        /// After a tooltip hid, the next one counts as "moving between items" (`repeat_delay`)
        /// for this many seconds.
        warm_window: f32 = 0.5,
        fade: f32 = 0.12,
        /// A page tooltip restarts its wait when the pointer moves further than this (pt).
        page_move_slop: f32 = 4.0,
    }
}

tokens! {
    /// `[motion]`: every animation of the interface.
    Motion {
        hover: FadeToken = FadeToken { fade_in: 0.12, fade_out: 0.20 },
        press: SpringToken = SpringToken::new(0.20, 0.0),
        press_release: SpringToken = SpringToken::new(0.35, 0.25),
        toggle: SpringToken = SpringToken::new(0.30, 0.25),
        knob_lift: SpringToken = SpringToken::new(0.25, 0.2),
        selection: SpringToken = SpringToken::new(0.35, 0.12),
        morph_open: SpringToken = SpringToken::new(0.48, 0.10),
        morph_close: SpringToken = SpringToken::new(0.38, 0.0),
        menu_plain: FadeToken = FadeToken { fade_in: 0.10, fade_out: 0.20 },
        /// Popovers and menus appear "out of nothing" like on macOS: a quick ease-out fade
        /// (critically damped) with a tiny scale from `popover_scale_from` about the arrow tip
        /// or anchor point.
        popover_in: SpringToken = SpringToken::new(0.18, 0.0),
        /// Seconds of the (linear) fade when a popover or menu closes.
        popover_out: f32 = 0.10,
        /// Scale a popover or menu starts from (and shrinks back to while it fades out).
        popover_scale_from: f32 = 0.97,
        /// A glass button splitting into two: the new one emerges from its neighbour, the
        /// capsule grows (and the reverse).
        split: SpringToken = SpringToken::new(0.30, 0.0),
        /// A button whose glyph changes in place: it swells and cross-swaps the glyph.
        swap: SpringToken = SpringToken::new(0.32, 0.0),
        /// Peak scale of the swell during a glyph swap.
        swap_swell: f32 = 1.1,
        /// Scale the outgoing glyph shrinks to and the incoming one grows from.
        swap_glyph_from: f32 = 0.5,
        sheet: SpringToken = SpringToken::new(0.40, 0.0),
        /// Black over the window behind a sheet.
        sheet_dim: f32 = 0.20,
        /// The tab overview's zoom (the page shrinking into its card and back): one spring
        /// for the whole morph (it reaches the grid in about 0.4 s), a hint of overshoot.
        overview: SpringToken = SpringToken::new(0.30, 0.03),
        /// Seconds of the plain cross-fade that replaces the zoom under Reduce Motion.
        overview_reduced: f32 = 0.12,
        layout: SpringToken = SpringToken::new(0.5, 0.0),
        /// The sidebar sliding in and out (docked or floating): the one spring that carries the
        /// panel's edge, the toolbar's left end (its items shift with the edge) and the page.
        sidebar: SpringToken = SpringToken::new(0.5, 0.0),
        /// The toolbar's sidebar-closed items (the sidebar toggle's capsule) fading in and out
        /// while the sidebar slides; they also grow in width with the slide. Faster than
        /// `motion.sidebar`, so they are seen before the sidebar has gone and never pop.
        sidebar_chrome: SpringToken = SpringToken::new(0.22, 0.0),
        /// Share of its width at which the toggle's capsule is fully opaque while it grows with
        /// the sidebar's slide (below it, it is a sliver and still fading in).
        sidebar_chrome_grow: f32 = 0.5,
        /// The sidebar header's buttons (New Tab Group, the toggle) fade in over this many pt
        /// of travel once they are clear of the window buttons they slide past.
        sidebar_chrome_clear: f32 = 40.0,
        /// Items making room for a dragged one and settling after the drop (tabs): fast, no
        /// overshoot.
        reorder: SpringToken = SpringToken::new(0.28, 0.0),
        tooltip: TooltipTiming = TooltipTiming::default(),
        /// The click feedback of buttons: a quick swell when pressed that springs back.
        bounce_click: SpringToken = SpringToken::new(0.26, 0.3),
        /// Peak scale of the click swell (none under Reduce Motion).
        bounce_click_scale: f32 = 1.08,
        /// The skip buttons' circular arrow turning in the skip direction when tapped.
        skip_turn: SpringToken = SpringToken::new(0.30, 0.0),
        /// The separate tab bar's strip coming and going: its height (the page follows).
        tab_bar: SpringToken = SpringToken::new(0.28, 0.0),
        /// The switch between the separate and the compact tab bar: the strip's height (the
        /// page follows), its contents, the compact tabs growing into the toolbar and the
        /// address field changing its width, all on this one spring.
        tab_bar_layout: SpringToken = SpringToken::new(0.34, 0.0),
        /// The strip's contents fading and sliding in while it opens.
        tab_bar_content: SpringToken = SpringToken::new(0.22, 0.0),
        /// The glass of a newly selected tab fading and scaling in (no travel).
        tab_select_in: SpringToken = SpringToken::new(0.14, 0.0),
        /// Seconds of the (linear) fade of the glass leaving the tab that was selected.
        tab_select_out: f32 = 0.08,
        /// Scale the selected tab's glass grows from.
        tab_select_scale_from: f32 = 0.96,
        /// How far (pt) the strip's contents slide while it opens.
        tab_bar_slide: f32 = 6.0,
        /// A swipe that was let go short of its threshold: the page springing back.
        swipe_cancel: SpringToken = SpringToken::new(0.34, 0.12),
        /// A swipe that goes through: the page sliding out of the window.
        swipe_commit: SpringToken = SpringToken::new(0.26, 0.0),
        /// The swipe's arrow growing and fading in, and turning when the swipe will go through.
        swipe_indicator: SpringToken = SpringToken::new(0.22, 0.0),
        /// Duration factor of springs under Reduce Motion.
        reduce_duration_scale: f32 = 0.6,
        /// Morphs become cross-fades of this length under Reduce Motion.
        reduce_cross_fade: f32 = 0.15,
        /// Scale a scale transition starts from (and ends at when leaving).
        scale_transition_from: f32 = 0.92,
        /// A window opened for a tab ("Open Tab in New Window", windows in one process): the
        /// tab's page picture grows from where it was on the screen (where the display
        /// server tells; else from `scale_transition_from` of its place) into the new window's
        /// page area, landing in about 0.22 s.
        window_grow: SpringToken = SpringToken::new(0.26, 0.0),
        /// ... while the new window's bars fade in around it.
        window_grow_chrome: SpringToken = SpringToken::new(0.2, 0.0),
    }
}

// ---------------------------------------------------------------------------------------------
// [controls]

/// Height and corner radius of one control size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SizeToken {
    pub height: f32,
    pub radius: f32,
    /// Radius of the inner element of a popup button.
    pub popup_radius: f32,
}

impl SizeToken {
    const fn new(height: f32, radius: f32, popup_radius: f32) -> Self {
        Self { height, radius, popup_radius }
    }
}

tokens! {
    /// The five control sizes (large and extra large are capsules).
    Sizes {
        mini: SizeToken = SizeToken::new(16.0, 4.5, 2.5),
        small: SizeToken = SizeToken::new(20.0, 5.0, 3.5),
        medium: SizeToken = SizeToken::new(24.0, 6.0, 4.5),
        large: SizeToken = SizeToken::new(28.0, 14.0, 5.5),
        extra_large: SizeToken = SizeToken::new(36.0, 18.0, 6.5),
    }
}

tokens! {
    /// Push and glass buttons.
    Buttons {
        /// A hovered (or pressed) accent button gets this much lighter.
        prominent_hover_lighten: f32 = 0.06,
        disabled_opacity: f32 = 0.5,
        /// Buttons (glass buttons, toolbar capsules, the buttons inside fields) swell briefly
        /// when pressed (`motion.bounce_click`); never a text field itself.
        click_bounce: bool = true,
        /// How much brighter the glass shine gets while a button is held: the shine pulses on
        /// a click (0 = the hover shine only). Fields light up only around their buttons.
        click_shine: f32 = 0.8,
    }
}

tokens! {
    /// The hover effect of GLASS controls: a soft light under the pointer that follows it while
    /// it moves over the glass (the glass lights up around the pointer). Flat controls (and
    /// everything in Flat mode) use `controls.hover_fill` instead. Pressing changes nothing.
    ///
    /// Only small, button-like glass shines (toolbar buttons, capsules, group cells, icon
    /// buttons): glass wider than `max_width` and fields marked `.no_shine()` (the address and
    /// search fields, the tab bar's pill) keep their plain rim on hover.
    HoverShine {
        /// Lightness lift of glass at the pointer, on light and on dark glass (dark glass shines
        /// less: a bright spot on it reads as a hole).
        opacity_light: f32 = 0.18,
        opacity_dark: f32 = 0.12,
        /// Glass wider than this (pt) never shines.
        max_width: f32 = 180.0,
        /// Reach of the glass shine as a multiple of the lit shape's shorter half side.
        reach: f32 = 1.6,
        /// Fading in when the pointer enters, out when it leaves (s).
        fade_in: f32 = 0.12,
        fade_out: f32 = 0.25,
        /// The light trails the pointer by about this long (s; 0 = sticks to it).
        follow: f32 = 0.08,
    }
}

tokens! {
    /// The ordinary hover of flat controls (sidebar and list rows, flat tabs, push buttons,
    /// settings rows, cards) and of everything in Flat mode: a soft fill in the label colour,
    /// in the control's own shape. Pressing changes nothing.
    HoverFill {
        /// Opacity of the fill (label colour) in the light scheme.
        opacity_light: f32 = 0.07,
        /// Opacity of the fill (label colour) in the dark scheme.
        opacity_dark: f32 = 0.10,
        /// Fading in when the pointer enters, out when it leaves (s).
        fade_in: f32 = 0.08,
        fade_out: f32 = 0.15,
    }
}

tokens! {
    /// Plain text buttons and links (blue label, no bezel): the flat hover fill (see
    /// `controls.hover_fill`) around the label, and the press feedback: the label dims
    /// (iOS/macOS link press) and the fill gets stronger, then both pulse back on release.
    TextButton {
        /// Label opacity while pressed.
        press_opacity: f32 = 0.55,
        /// The hover fill's strength while pressed, as a multiple of the hover fill.
        press_fill: f32 = 1.8,
        /// Corner radius of the fill (pt).
        radius: f32 = 5.0,
        /// How far the fill reaches around the label (pt); the layout does not change.
        pad_x: f32 = 5.0,
        pad_y: f32 = 2.0,
        /// Press in / release pulse (s).
        press_in: f32 = 0.05,
        release: f32 = 0.18,
    }
}

tokens! {
    /// Toolbar buttons (the capsule geometry is in `[layout]`). The toolbar, the tab bars and the
    /// sidebar are about 15 % larger than macOS's measured sizes (user decision 2026-12-11).
    Toolbar {
        glyph_size: f32 = 19.0,
        glyph_opacity: f32 = 0.85,
        divider_width: f32 = 1.0,
        divider_inset: f32 = 10.5,
    }
}

tokens! {
    /// The toolbar's edit mode ("Customize Toolbar…"): its buttons can be dragged (the one place
    /// where chrome is draggable, by the user's decision), a tray of the items not in use hangs
    /// under it. Sizes in pt, times in seconds, shares 0-1.
    ToolbarEdit {
        /// The round remove badge at an item's top left, and how far it sticks out past it.
        badge_size: f32 = 18.0,
        badge_offset: f32 = 5.0,
        /// The minus glyph's share of the badge.
        badge_glyph_share: f32 = 0.6,
        /// A flexible space's width while editing (it shows as a placeholder, not stretched).
        flexible_space_width: f32 = 64.0,
        /// The room at a capsule's ends (pt) where a drop lands beside it, not in it.
        pill_edge: f32 = 10.0,
        /// The middle share of a standalone button where a drop joins it into a new capsule.
        join_share: f32 = 0.4,
        /// How far (pt) the pointer must go past a boundary before the landing place changes.
        drop_hysteresis: f32 = 6.0,
        /// How far (pt) below the bar a drop still lands in the toolbar.
        drop_reach: f32 = 18.0,
        /// The join target capsule's accent outline width.
        outline_width: f32 = 2.0,
        /// The breathing outline around every entry (each button and each capsule as a whole):
        /// its width, its colour per scheme (the pulse scales the alpha), the opacity range and
        /// the time of one breath (s), and the frames a second it asks for. With Reduce Motion
        /// it stays still at the middle opacity. Kept soft (the label colour at a lower strength,
        /// at most 0.4): a bright blink distracts.
        pulse_width: f32 = 1.5,
        outline_color_light: [f32; 4] = [0.11, 0.11, 0.118, 0.8],
        outline_color_dark: [f32; 4] = [0.92, 0.92, 0.96, 0.8],
        outline_opacity_min: f32 = 0.1,
        outline_opacity_max: f32 = 0.4,
        outline_period: f32 = 1.8,
        outline_rate: f32 = 30.0,
        /// The tray: its widest, its tallest (it scrolls past that), its distance under the bar
        /// and from the window's edges.
        tray_max_width: f32 = 820.0,
        tray_max_height: f32 = 520.0,
        tray_gap: f32 = 6.0,
        tray_margin: f32 = 12.0,
        /// One item of the tray: its width and the gap between items and groups.
        tile_width: f32 = 84.0,
        tile_gap: f32 = 6.0,
        /// The opacity of a dragged item over the tray (letting go removes it).
        removing_opacity: f32 = 0.45,
    }
}

tokens! {
    /// Text and secure fields inside panels; `search` and `address` hold what the search and
    /// address fields add.
    TextField {
        height: f32 = 24.0,
        radius: f32 = 5.0,
        /// Text inset from the left and right edges.
        padding_x: f32 = 7.0,
        /// Width of a field the layout gives no width.
        default_width: f32 = 200.0,
        border_width: f32 = 1.0,
        /// The insertion point (accent, as since macOS 14).
        caret_width: f32 = 2.0,
        /// Seconds of one blink of the insertion point (on, then off); 0 keeps it steady.
        caret_blink_period: f32 = 1.0,
        /// Seconds the insertion point stays solid after typing or moving it.
        caret_blink_delay: f32 = 0.5,
        /// The selection: the accent at this opacity.
        selection_opacity_light: f32 = 0.3,
        selection_opacity_dark: f32 = 0.45,
        /// Underline of the text an input method is composing.
        preedit_underline: f32 = 1.0,
        /// Undo steps a field keeps while it is edited.
        undo_limit: u32 = 100,
        /// Typing after a pause this long (s) starts a new undo step.
        undo_group_pause: f32 = 1.0,
        /// What a secure field shows for each character.
        secure_bullet: char = '\u{2022}',
        search: SearchField = SearchField::default(),
        address: AddressField = AddressField::default(),
    }
}

tokens! {
    /// Search fields: a capsule with a magnifier and a clear button.
    SearchField {
        /// Inset of the magnifier and the clear button from the ends.
        padding_x: f32 = 6.0,
        /// Gap between the magnifier and the text.
        icon_gap: f32 = 4.0,
        icon_size: f32 = 13.0,
        /// Diameter of the clear button (a filled circle with a cross).
        clear_size: f32 = 14.0,
        /// Share of the clear button the cross takes.
        clear_glyph_share: f32 = 0.6,
    }
}

tokens! {
    /// The address (Smart Search) field: a capsule of `layout.capsule_height`, its buttons
    /// `layout.toolbar_cell_width` wide. Its hover is `controls.hover_shine`.
    AddressField {
        /// Text inset where no button is.
        padding_x: f32 = 16.0,
        /// The loading progress line along the bottom.
        progress_height: f32 = 2.0,
        progress_inset: f32 = 16.0,
        /// The suggestions panel: gap under the field and corner radius.
        suggestions_gap: f32 = 7.0,
        suggestions_radius: f32 = 14.0,
        /// Private browsing: the field is black glass (this colour as the tint, this prominent,
        /// 0-1; 1 = fully black) with light text, whatever the appearance.
        private_tint: [f32; 4] = [0.0, 0.0, 0.0, 1.0],
        private_prominence: f32 = 1.0,
    }
}

tokens! {
    /// The keyboard focus ring (accent).
    FocusRing {
        width: f32 = 3.0,
        gap: f32 = 1.0,
        opacity: f32 = 0.5,
    }
}

/// Track and knob of one switch size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SwitchSize {
    pub width: f32,
    pub height: f32,
    pub knob_width: f32,
    pub knob_height: f32,
}

impl SwitchSize {
    const fn new(width: f32, height: f32, knob_width: f32, knob_height: f32) -> Self {
        Self { width, height, knob_width, knob_height }
    }

    /// Gap between the knob and the track's edge.
    pub fn margin(&self) -> f32 {
        (self.height - self.knob_height) / 2.0
    }
}

tokens! {
    /// Switches, measured on iPadOS 26 Settings (dark screenshot, 15 px cap height: track
    /// 78.5 x 34.2 px, knob 46.3 x 29.9 px) relative to the row title's cap height: track
    /// 5.23 x 2.28 cap heights (2.3 : 1), the knob a flatter white capsule 3.09 x 1.99 (59 % of
    /// the track's width, 87 % of its height, about 2 pt inside it). The regular switch goes
    /// with 17 pt titles (Inter's cap height 0.727 em = 12.4 pt); the others keep its shape at
    /// their text size. USER DECISION: the start page popover's compact switch (track 50 x 22 pt,
    /// knob 29 x 19 pt, 1.5 pt inset) is THE size of every switch and slider knob everywhere
    /// (Settings, popovers, sheets, media); mini, regular, large and compact are kept as
    /// tokens (API) but all carry it.
    Switch {
        mini: SwitchSize = SwitchSize::new(50.0, 22.0, 29.0, 19.0),
        regular: SwitchSize = SwitchSize::new(50.0, 22.0, 29.0, 19.0),
        large: SwitchSize = SwitchSize::new(50.0, 22.0, 29.0, 19.0),
        /// The switch of compact forms and popovers (sheets, print, Passwords, the start page's
        /// gear panel, the extensions popover): the regular one at their 13 pt text.
        compact: SwitchSize = SwitchSize::new(50.0, 22.0, 29.0, 19.0),
        /// Growth of the knob while pressed or dragged (it turns into the clear lens); iPadOS:
        /// 75.3 x 49.5 px from 46.3 x 29.9; USER DECISION: about 35 % less swell than that
        /// (the growth beyond 1 reduced by 35 %).
        press_scale_x: f32 = 1.41,
        press_scale_y: f32 = 1.43,
        /// The grown lens leans toward the end the knob rests at, by this share of the knob's
        /// width (iPadOS: its outer end overhangs the track's end).
        press_lean: f32 = 0.21,
        /// Share of the knob's travel a released drag must reach to flip the switch (from either
        /// side); short of it the knob springs back.
        drag_tracking: f32 = 0.5,
        disabled_opacity: f32 = 0.5,
        /// The knob's shadows: barely there (iPadOS shows none on the track beside it).
        /// (A white knob on a light track needs to stand out by its shadow and rim, as on iOS.)
        contact_shadow: Shadow = Shadow::new(0.5, 1.0, 0.20),
        ambient_shadow: Shadow = Shadow::new(1.5, 5.0, 0.14),
        /// Hairline rim around a knob (and the segmented selection) in the light scheme: black
        /// at `knob_rim_opacity`, `knob_rim_width` pt wide (the dark scheme has none).
        knob_rim_width: f32 = 0.5,
        knob_rim_opacity: f32 = 0.12,
    }
}

tokens! {
    /// Sliders, in iOS 26 proportions: a thin capsule track and the regular switch's knob
    /// (`controls.switch.regular`, its shadows and press growth): the same white pill.
    Slider {
        /// About a quarter of the knob's height, as on iOS 26 (a 19 pt knob; USER DECISION).
        track_height: f32 = 4.5,
        /// Diameter of a tick as a share of the track height.
        tick_share: f32 = 0.5,
        /// An arrow key moves a slider without a step or ticks by this share of its range.
        key_step_share: f32 = 0.05,
    }
}

tokens! {
    /// Check boxes and radio buttons.
    Checkbox {
        size: f32 = 14.0,
        radius: f32 = 4.0,
        /// The outline of an unchecked box.
        border_width: f32 = 0.5,
        /// Gap between the box and its label.
        label_gap: f32 = 6.0,
        /// The check mark as a share of the box.
        glyph_share: f32 = 0.8,
        /// The radio dot as a share of the button.
        dot_share: f32 = 0.4,
        shadow: Shadow = Shadow::new(0.5, 1.0, 0.12),
    }
}

tokens! {
    /// Steppers (the up/down arrow pair).
    Stepper {
        width: f32 = 15.0,
        height: f32 = 22.0,
        radius: f32 = 5.0,
        glyph_size: f32 = 9.0,
        /// A held arrow starts repeating after this many seconds, then every `repeat_interval`.
        repeat_delay: f32 = 0.4,
        repeat_interval: f32 = 0.08,
    }
}

tokens! {
    /// Progress bars and spinners.
    Progress {
        bar_height: f32 = 6.0,
        /// The moving piece of an indeterminate bar, as a share of the bar.
        indeterminate_share: f32 = 0.3,
        /// Seconds the indeterminate piece takes to cross the bar.
        indeterminate_period: f32 = 1.4,
        spinner_size: f32 = 16.0,
        spinner_dots: u32 = 8,
        /// Dot diameter as a share of the spinner.
        spinner_dot_share: f32 = 0.2,
        /// Seconds per turn.
        spinner_period: f32 = 0.9,
        /// Opacity of the dimmest dot.
        spinner_min_opacity: f32 = 0.2,
    }
}

tokens! {
    /// Segmented controls.
    Segmented {
        /// Height of a segmented control in forms (the toolbar look uses `layout.capsule_height`).
        height: f32 = 32.0,
        /// Corner radius of the track; clamped to half the height, so the default is a full capsule
        /// (the selection is a capsule inset by `inset`).
        radius: f32 = 16.0,
        /// Gap between the track and the selection.
        inset: f32 = 2.0,
        font_size: f32 = 13.0,
        /// Growth of the selection while it is pressed or dragged (it turns into the clear lens).
        drag_scale: f32 = 1.15,
    }
}

tokens! {
    /// Menus and context menus.
    Menu {
        font_size: f32 = 13.0,
        row_height: f32 = 24.0,
        highlight_height: f32 = 22.0,
        highlight_inset: f32 = 6.0,
        highlight_radius: f32 = 4.5,
        separator_width: f32 = 1.0,
        separator_margin: f32 = 5.0,
        /// How long the chosen row blinks on activation.
        blink: f32 = 0.07,
        // Horizontal row metrics in em (of `font_size`), so they follow the font.
        /// Space between the highlight's left edge and the checkmark.
        lead_em: f32 = 0.4,
        /// The checkmark column: the checkmark (`check_glyph_em`) and the space after it.
        check_em: f32 = 1.1,
        check_glyph_em: f32 = 0.75,
        /// Space between the last content and the highlight's right edge.
        trail_em: f32 = 0.75,
        /// Least space between a title and its shortcut.
        shortcut_gap_em: f32 = 2.0,
        /// The submenu chevron.
        chevron_em: f32 = 0.75,
        /// Narrowest menu.
        min_width_em: f32 = 8.0,
        /// Type-select (menus and closed pop-up buttons) starts a new search after this pause
        /// (seconds).
        type_select_pause: f32 = 1.0,
    }
}

impl Menu {
    /// The menu's corner radius, concentric with the row highlight.
    pub fn radius(&self) -> f32 {
        self.highlight_radius + self.highlight_inset
    }
}

tokens! {
    /// Popovers.
    Popover {
        radius: f32 = 16.0,
        padding: f32 = 14.0,
        min_width: f32 = 220.0,
        /// The arrow at the edge facing the anchor (Safari's popovers): width along the edge
        /// and height past it.
        arrow_width: f32 = 20.0,
        arrow_height: f32 = 10.0,
        /// Rounding of the arrow's tip and the fillet where it meets the edge.
        arrow_tip_radius: f32 = 2.5,
        arrow_base_radius: f32 = 4.0,
        /// Space between the anchor and the arrow's tip (arrowless popovers keep
        /// `layout.capsule_gap`).
        arrow_gap: f32 = 2.0,
    }
}

tokens! {
    /// Sheets.
    Sheet {
        radius: f32 = 16.0,
        /// Distance from the window's edge.
        inset: f32 = 8.0,
        padding: f32 = 20.0,
        min_width: f32 = 320.0,
    }
}

tokens! {
    /// Alerts.
    Alert {
        width: f32 = 260.0,
        radius: f32 = 20.0,
        text_inset: f32 = 22.0,
        button_inset: f32 = 16.0,
        button_height: f32 = 28.0,
        button_gap: f32 = 6.0,
        icon_size: f32 = 64.0,
        /// Space below the icon and between title and message.
        icon_gap: f32 = 12.0,
        text_gap: f32 = 6.0,
        /// Space between the message and the buttons.
        content_gap: f32 = 18.0,
    }
}

tokens! {
    /// Tooltips (their timing is `motion.tooltip`).
    Tooltip {
        font_size: f32 = 11.0,
        padding_x: f32 = 8.0,
        padding_y: f32 = 4.0,
        radius: f32 = 6.0,
        max_chars: u32 = 75,
        /// Gap between the widget's edge and the tooltip (below it, above when flipped).
        offset_y: f32 = 6.0,
    }
}

/// Text size and row height of one sidebar size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SidebarRow {
    pub text: f32,
    pub height: f32,
}

impl SidebarRow {
    const fn new(text: f32, height: f32) -> Self {
        Self { text, height }
    }
}

tokens! {
    /// Sidebar rows (the width is `layout.sidebar_width`). `small` / `medium` / `large` are
    /// macOS's; the browser sidebar's own metrics (selection, icons, account row) are about
    /// 15 % larger than macOS's (user decision 2026-12-11), its text is `theme.text.chrome`.
    SidebarRows {
        small: SidebarRow = SidebarRow::new(11.0, 24.0),
        medium: SidebarRow = SidebarRow::new(13.0, 30.0),
        large: SidebarRow = SidebarRow::new(15.0, 32.0),
        selection_height: f32 = 38.0,
        selection_radius: f32 = 10.0,
        selection_inset: f32 = 10.0,
        /// Section headers (the body size, semibold).
        header_size: f32 = 13.0,
        header_gap: f32 = 16.0,
        /// The coloured squircle behind an item's icon (System Settings).
        icon_tile_size: f32 = 23.0,
        icon_tile_radius: f32 = 6.0,
        /// Settings' pane list (`Ui::sidebar_item`; about 10 % bigger than the rest of the
        /// sidebars): the row's pitch, its icon tile and the tile's radius.
        settings_row_height: f32 = 42.0,
        settings_tile_size: f32 = 27.0,
        settings_tile_radius: f32 = 7.0,
        /// The glyph as a share of the tile.
        icon_glyph_share: f32 = 0.7,
        /// Gap between an item's icon and its text, and the text's inset in the selection.
        icon_gap: f32 = 8.0,
        item_padding: f32 = 9.0,
        /// Space above the first section.
        padding_top: f32 = 9.0,
        /// The browser sidebar (Safari): how far a set's tabs are indented under its row.
        child_indent: f32 = 10.0,
        /// The browser sidebar: room between the highlights of neighbouring rows (the shown
        /// set's wash and its selected tab's grey never touch); the row pitch stays
        /// `selection_height`.
        row_gap: f32 = 4.0,
        /// The faint accent wash behind the shown tab group's row (opacity of the accent).
        current_wash: f32 = 0.12,
        /// The tabs' site icons.
        favicon_size: f32 = 18.0,
        /// The row of a tab being dragged stays this faint where it was.
        drag_placeholder_opacity: f32 = 0.35,
        /// The account row at the sidebar's bottom, and its avatar.
        account_height: f32 = 60.0,
        avatar_size: f32 = 28.0,
        /// The dot on the avatar while an update is available.
        badge_size: f32 = 10.0,
    }
}

tokens! {
    /// Grouped forms: iOS-style inset grouped lists (Settings' panes, print, Passwords).
    Form {
        /// Between the pane's edges and the boxes.
        margin: f32 = 20.0,
        /// The same in an inset form (Settings), about 10 % less.
        inset_margin: f32 = 18.0,
        /// Between two boxes.
        section_gap: f32 = 22.0,
        /// Extra space above a section caption after a box, and between the caption and its box.
        header_top: f32 = 8.0,
        header_gap: f32 = 8.0,
        box_radius: f32 = 22.0,
        /// The least height of a row (iPadOS: 4.4 title cap heights, about 10 % less in
        /// Settings; the switch is under 3/4 of it).
        row_height: f32 = 49.0,
        row_padding_x: f32 = 18.0,
        /// Above and below the content of tall rows (pictures, subtitles), and the least room
        /// above and below any row's content (a tall custom control).
        row_padding_y: f32 = 12.0,
        min_padding_y: f32 = 5.0,
        /// Between a row's title and its subtitle, and between its controls.
        label_gap: f32 = 2.0,
        control_gap: f32 = 10.0,
        separator_width: f32 = 0.5,
        /// The separators between rows stop this far from the box's sides.
        separator_inset: f32 = 18.0,
        /// The footnote under a box.
        note_gap: f32 = 8.0,
        /// The chevron at the end of rows that open a sub-page or a menu.
        chevron_size: f32 = 12.0,
        /// Compact forms (sheets, print, Passwords: macOS-sized, 13 pt text): their rows,
        /// box corners, padding (sides, tall rows) and the gap between boxes.
        compact_row_height: f32 = 37.0,
        compact_box_radius: f32 = 10.0,
        compact_padding_x: f32 = 10.0,
        compact_padding_y: f32 = 8.0,
        compact_section_gap: f32 = 10.0,
    }
}

tokens! {
    /// Plain lists (rows with hover actions; the downloads list).
    List {
        row_height: f32 = 28.0,
        row_radius: f32 = 6.0,
        /// The row highlight stops this far from the list's sides.
        row_inset: f32 = 5.0,
        row_padding_x: f32 = 8.0,
        /// Between the parts of a row, and between its hover actions.
        content_gap: f32 = 8.0,
        action_gap: f32 = 2.0,
        /// A row being dragged out (as a file or link) dims to this.
        drag_opacity: f32 = 0.5,
    }
}

tokens! {
    /// The downloads popover and the Downloads sheet (spec §4.6).
    DownloadList {
        /// The popover's width and how many downloads it lists (newest first).
        popover_width: f32 = 340.0,
        popover_rows: u32 = 6,
        row_height: f32 = 52.0,
        /// The file kind's glyph at a row's start.
        icon_size: f32 = 32.0,
        /// The accent capsule under a running download's name.
        progress_height: f32 = 3.0,
        /// Between the name, the progress capsule and the status line.
        line_gap: f32 = 2.0,
        /// The hover actions (plain glyph buttons) and their glyphs.
        action_size: f32 = 24.0,
        action_glyph: f32 = 14.0,
        /// The sheet's size (at most the window less `controls.sheet.inset` around it).
        sheet_width: f32 = 560.0,
        sheet_height: f32 = 560.0,
        /// The day headings of the sheet's list.
        section_gap: f32 = 10.0,
    }
}

tokens! {
    /// The page's dialogs, the permission prompt, the print sheet, the lock screen and the list
    /// sheets (E8; spec §3.8).
    Dialogs {
        /// A page dialog shown as a sheet (certificate errors, client certificates): its width,
        /// and the wider one for long details.
        sheet_width: f32 = 420.0,
        wide_width: f32 = 500.0,
        /// The symbol at a sheet's head.
        icon_size: f32 = 32.0,
        /// Between a sheet's groups (head, message, fields, buttons).
        gap: f32 = 14.0,
        /// Between lines of one group (the message's paragraphs, the fields).
        line_gap: f32 = 6.0,
        /// The certificate's "name value" rows: the names' column.
        detail_name_width: f32 = 110.0,
        /// A row of the client certificate list.
        choice_height: f32 = 44.0,
        /// The permission prompt and the recording popover.
        prompt_width: f32 = 300.0,
        prompt_glyph: f32 = 26.0,
        kind_glyph: f32 = 17.0,
        /// The screen picker: its columns and the source cards' padding.
        picker_columns: u32 = 3,
        picker_card_padding: f32 = 6.0,
        picker_thumb_radius: f32 = 6.0,
        /// The print sheet's width and its labels' column.
        print_width: f32 = 460.0,
        print_label_width: f32 = 140.0,
        /// The lock screen's padlock.
        lock_glyph: f32 = 56.0,
        /// A site glyph in a list (the Tor circuit's relays). The History sheet is the Downloads
        /// sheet's size and row (`controls.downloads`).
        list_glyph: f32 = 16.0,
        /// The tab group sheet's colour dots.
        color_dot: f32 = 20.0,
        color_check: f32 = 12.0,
        /// Its icon picker: cells per row, a cell (rounded square), its glyph, its corner, the
        /// gap between cells and the ring around the chosen one.
        icon_columns: u32 = 7,
        icon_cell: f32 = 28.0,
        icon_glyph: f32 = 17.0,
        icon_radius: f32 = 7.0,
        icon_gap: f32 = 2.0,
        icon_ring: f32 = 2.0,
        /// The command palette's content width and a row's height.
        palette_width: f32 = 520.0,
        palette_row_height: f32 = 28.0,
    }
}

tokens! {
    /// The round glass buttons over a picture (the fullscreen player, the playlist page, Picture
    /// in Picture's base size): about 12 % smaller than the Settings close button (34 pt).
    OverlayButton {
        /// Close, Picture in Picture, volume, the small buttons above the timeline.
        size: f32 = 30.0,
        /// The glyph's share of the circle.
        glyph_share: f32 = 0.46,
        /// The middle row of the player: skip back and forward, and play/pause (bigger).
        skip: f32 = 44.0,
        play: f32 = 64.0,
    }
}

tokens! {
    /// Axion's own media controls over video (the fullscreen player, Picture in Picture, the
    /// Playlist's player): glass circles that follow the appearance (dark or light) over the
    /// picture, a thin timeline without glass. Picture in Picture scales the sizes with its window.
    MediaControls {
        /// Between the controls and the picture's edges.
        margin: f32 = 18.0,
        /// Between neighbouring circles (they never flow into each other).
        gap: f32 = 16.0,
        /// The middle row: the gap between skip and play/pause.
        centre_gap: f32 = 36.0,
        /// The skip buttons' glyph (a ring with the seconds inside) as a share of its circle,
        /// and the width the seconds may take as a share of that glyph (the ring's opening).
        badge_glyph_share: f32 = 0.64,
        badge_share: f32 = 0.42,
        /// The volume's slider pill (it pops out beside the speaker button, to its left): its
        /// width, the gap to the button, how long it stays after the pointer left (s), and the
        /// track's thickness.
        volume_pill_width: f32 = 132.0,
        volume_pill_gap: f32 = 8.0,
        volume_grace: f32 = 0.25,
        volume_track: f32 = 4.0,
        /// A media slider's track thickness unless the caller sets one.
        slider_track: f32 = 10.0,
        /// The timeline along the bottom (a glass capsule over the video): row height, side
        /// padding, gap between its parts, the dot that shows while hovered or dragged.
        bar_height: f32 = 30.0,
        bar_padding: f32 = 18.0,
        bar_gap: f32 = 12.0,
        bar_knob: f32 = 12.0,
        /// The heading capsule ("Title - Channel - Site"): side padding, and the least width
        /// worth showing.
        heading_padding: f32 = 16.0,
        heading_min_width: f32 = 120.0,
        /// The timeline's track grows by this factor while hovered or dragged.
        track_hover_scale: f32 = 1.5,
        /// The share of the track's colour where nothing has played yet.
        track_rest_opacity: f32 = 0.3,
        /// The flat stand-in for clear glass (Flat mode, Reduce Transparency): black at this.
        flat_opacity: f32 = 0.55,
        /// Corner radius of the cover shown for sound without a picture.
        cover_radius: f32 = 18.0,
        /// The caption box: padding around the text and corner radius.
        caption_padding: f32 = 8.0,
        caption_radius: f32 = 6.0,
        /// The sidebar's Now Playing card (the artwork's size is `media.now_playing_artwork_size`):
        /// padding, corner radius, the gap between its rows, the artwork's corner radius, the
        /// timeline row's height, the transport buttons' size and the gap between them.
        card_padding: f32 = 12.0,
        card_radius: f32 = 18.0,
        card_row_gap: f32 = 6.0,
        card_art_radius: f32 = 10.0,
        card_timeline: f32 = 18.0,
        card_button: f32 = 40.0,
        card_button_gap: f32 = 22.0,
        /// The card's one-line form in a low window (`media.now_playing_compact_below`): its
        /// height, the artwork's side and the room at its sides.
        card_mini_height: f32 = 52.0,
        card_mini_art: f32 = 34.0,
        card_mini_padding: f32 = 9.0,
        /// The card's timeline: a thin line (no glass) and the dot where it has played to.
        card_track: f32 = 3.0,
        card_knob: f32 = 9.0,
    }
}

tokens! {
    /// The Playlist page (flat, like the Music app's lists): the grouped list of saved videos
    /// beside the player area. Never glass; the fullscreen player keeps its own controls.
    PlaylistPage {
        /// The list column: its width, the least it gets, and its largest share of the page.
        list_width: f32 = 380.0,
        list_min_width: f32 = 280.0,
        list_share: f32 = 0.46,
        /// Between the page's edges and its content, and between the two columns.
        margin: f32 = 20.0,
        /// Between the parts of a column (header, search, list) and of a header row.
        gap: f32 = 12.0,
        /// A row of the list: height, side padding, and the gap between its parts.
        row_height: f32 = 64.0,
        row_padding_x: f32 = 10.0,
        row_gap: f32 = 12.0,
        /// Between a row's title and its detail line.
        line_gap: f32 = 2.0,
        /// The thumbnail (filled with the picture's middle, like CSS `cover`) and its radius.
        thumb_width: f32 = 80.0,
        thumb_height: f32 = 45.0,
        thumb_radius: f32 = 6.0,
        /// The site icon standing in for a missing thumbnail.
        thumb_icon: f32 = 20.0,
        /// The badge on a thumbnail (downloaded, watched): height, glyph, inset from the
        /// thumbnail's corner, side padding, and the black behind it.
        badge_height: f32 = 16.0,
        badge_glyph: f32 = 10.0,
        badge_inset: f32 = 3.0,
        badge_padding: f32 = 4.0,
        badge_opacity: f32 = 0.6,
        /// The list's box: corner radius, the separators between rows (stopping at the text).
        box_radius: f32 = 10.0,
        separator_width: f32 = 0.5,
        /// The speaker at the end of the row that plays.
        now_playing_glyph: f32 = 16.0,
        /// A download's bar under a row's detail line.
        progress_height: f32 = 3.0,
        /// The video area: corner radius, least height, the glyph over an empty area, and the gap
        /// between that glyph, the note and its buttons.
        video_radius: f32 = 12.0,
        video_min_height: f32 = 160.0,
        note_glyph: f32 = 40.0,
        note_gap: f32 = 10.0,
        /// The item's thumbnail behind the spinner while a video loads (its opacity), and the
        /// download bar under the video: its height and the gap to its text.
        backdrop_opacity: f32 = 0.22,
        transfer_height: f32 = 4.0,
        transfer_gap: f32 = 8.0,
        /// The player's flat round buttons (diameters): small (shuffle, repeat, sleep, the
        /// corner buttons), medium (previous, next) and play/pause; the glyph's share of the
        /// circle, and the gap between transport buttons.
        small_button: f32 = 30.0,
        button: f32 = 40.0,
        play_button: f32 = 52.0,
        glyph_share: f32 = 0.5,
        transport_gap: f32 = 18.0,
        /// The play button on the empty video area, and the play/pause glyph that flashes in
        /// the middle of the picture when a click on it plays or pauses.
        overlay_button: f32 = 64.0,
        /// Black under the overlay's glyph.
        overlay_opacity: f32 = 0.5,
        /// How long the play/pause flash takes to fade (s).
        flash_duration: f32 = 0.6,
        /// The timeline's and the volume's track thickness, their row's height, the volume's width.
        track: f32 = 4.0,
        track_row: f32 = 24.0,
        volume_width: f32 = 140.0,
        /// The empty list's glyph.
        empty_glyph: f32 = 44.0,
    }
}

tokens! {
    /// The empty state of a list: a centred glyph, a title and one line of explanation.
    EmptyState {
        glyph: f32 = 36.0,
        gap: f32 = 6.0,
        /// Space above and below.
        padding_y: f32 = 22.0,
        /// The explanation wraps at this width.
        text_width: f32 = 300.0,
    }
}

tokens! {
    /// Scroll views: overlay scrollbars, the rubber band and the hard edge (spec §1.4).
    Scroll {
        scrollbar_width: f32 = 7.0,
        /// Between the scrollbar and the view's edges.
        scrollbar_inset: f32 = 3.0,
        scrollbar_min_length: f32 = 24.0,
        /// Label colour of the scrollbar thumb.
        scrollbar_opacity: f32 = 0.45,
        /// Seconds the scrollbar stays after scrolling stopped.
        scrollbar_linger: f32 = 0.8,
        /// Resistance past the ends (see `axion_anim::RubberBand`); 0 stops hard.
        rubber_band: f32 = 0.55,
        /// Seconds without scrolling after which an overscrolled view springs back (wheels send
        /// no end-of-gesture).
        rubber_band_idle: f32 = 0.12,
        /// Scrolled this far (pt), the hard edge's separator is fully shown.
        edge_distance: f32 = 8.0,
        edge_width: f32 = 0.5,
        /// Arrow keys scroll by this (pt); Page Up/Down by the view less this.
        line_step: f32 = 40.0,
        /// `.reveal(..)`: the room (pt) kept around the revealed child.
        reveal_margin: f32 = 8.0,
        /// `.bottom_fade(..)`: the height (pt) of the fade at the bottom edge while there is
        /// more below, and its steps.
        fade_height: f32 = 22.0,
        fade_steps: u32 = 8,
    }
}

/// Size, radius and selection ring of one picture card size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PictureCard {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub ring_width: f32,
}

impl PictureCard {
    const fn new(width: f32, height: f32, radius: f32, ring_width: f32) -> Self {
        Self { width, height, radius, ring_width }
    }
}

tokens! {
    /// Picture pickers and accent dots (spec §5.2).
    Picker {
        /// Appearance-style cards.
        regular: PictureCard = PictureCard::new(96.0, 64.0, 9.0, 3.0),
        /// Tab-layout-style cards.
        large: PictureCard = PictureCard::new(114.0, 76.0, 11.0, 3.0),
        /// Between a card and its selection ring (the ring's corners stay concentric with the
        /// card's).
        ring_gap: f32 = 2.5,
        /// The outline of cards that are not selected.
        hairline_width: f32 = 1.0,
        /// The room between cards; cards that do not fit side by side wrap to a second line.
        card_gap: f32 = 28.0,
        /// Around a card and its label: the cell is one button, this much bigger than its
        /// content on every side (hover fill, focus ring, hit area).
        cell_pad: f32 = 10.0,
        /// The cell's hover fill while pressed, as a multiple of the hover fill.
        cell_press_fill: f32 = 1.8,
        /// Between a card and its label.
        label_gap: f32 = 8.0,
        /// The round choice mark under a card's label (iOS: an empty ring, or the accent with a
        /// check), its ring's width and its distance to the label.
        radio_size: f32 = 20.0,
        radio_ring_width: f32 = 1.5,
        radio_gap: f32 = 6.0,
        dot_size: f32 = 24.0,
        dot_pitch: f32 = 36.0,
        dot_ring_width: f32 = 2.0,
        /// The label under the chosen dot may be this wide.
        dot_label_width: f32 = 80.0,
    }
}

tokens! {
    /// Split views.
    Split {
        divider_width: f32 = 0.5,
        /// Width of the strip that resizes a resizable split.
        handle_width: f32 = 6.0,
    }
}

tokens! {
    /// The tab bars (Safari spec §4.3): the Separate strip under the toolbar and the Compact
    /// row's tabs. Widths are in `[layout]`.
    TabBar {
        /// Separate: the strip's row height under the toolbar and a tab cell's height in it.
        strip_height: f32 = 42.0,
        tab_height: f32 = 34.0,
        /// Separate: the strip is a capsule (Safari) inset from the window's (or sidebar's)
        /// sides by `strip_inset_x` and from its row's top and bottom by `strip_inset_y`.
        strip_inset_x: f32 = 10.0,
        strip_inset_y: f32 = 3.0,
        /// Room between the strip's rounded ends and its first and last tab.
        inset_x: f32 = 1.0,
        /// Separate: the strip's shade over the window colour (straight sRGB with alpha; light
        /// and dark scheme) and the hairline around it (`bar_border_width` pt).
        bar_fill_light: [f32; 4] = [0.0, 0.0, 0.0, 0.05],
        bar_fill_dark: [f32; 4] = [0.0, 0.0, 0.0, 0.22],
        bar_border_light: [f32; 4] = [0.0, 0.0, 0.0, 0.10],
        bar_border_dark: [f32; 4] = [0.0, 0.0, 0.0, 0.55],
        bar_border_width: f32 = 0.5,
        /// The selected tab's glass pill: its inset from its cell's edges.
        pill_inset: f32 = 3.0,
        /// Compact: the gap between tabs (cells are `layout.capsule_height` tall).
        compact_gap: f32 = 0.0,
        /// The hairline between two tabs that are neither selected nor hovered.
        separator_width: f32 = 1.0,
        separator_height: f32 = 18.0,
        separator_opacity: f32 = 0.18,
        favicon_size: f32 = 18.0,
        favicon_radius: f32 = 4.0,
        favicon_gap: f32 = 6.0,
        /// Room at a tab's ends; the hover close button sits in the left one.
        padding_x: f32 = 7.0,
        close_size: f32 = 21.0,
        close_glyph: f32 = 11.5,
        speaker_size: f32 = 16.0,
        /// The tab group's colour line under a grouped tab.
        group_marker_height: f32 = 2.0,
        group_marker_share: f32 = 0.6,
        /// Scrolling the overflowing strip with a vertical wheel: pt per wheel pt.
        wheel_factor: f32 = 1.0,
        /// Dragging a tab: its landing place moves past a neighbour once the dragged tab's
        /// leading edge is this far (pt) beyond the neighbour's midpoint, and back only as far
        /// before it (no flicker at the midpoint).
        drag_hysteresis: f32 = 6.0,
    }
}

tokens! {
    /// The tab overview (Safari's, iPad layout): a header with the set pill and the buttons, the
    /// Search Tabs field, then a grid of full-bleed thumbnails in the page's place; the toolbar
    /// stays above it.
    Overview {
        /// The grid's room at the area's sides (at least), and between cards.
        margin: f32 = 40.0,
        column_gap: f32 = 22.0,
        row_gap: f32 = 14.0,
        max_columns: u32 = 4,
        /// A card's width stays within these (the grid is centred).
        card_min_width: f32 = 220.0,
        card_max_width: f32 = 360.0,
        card_radius: f32 = 18.0,
        card_shadow: Shadow = Shadow::new(2.0, 10.0, 0.16),
        /// The thumbnail's width / height never goes outside these (it follows the page's).
        min_aspect: f32 = 1.0,
        max_aspect: f32 = 2.2,
        /// The caption under a card (favicon and title centred): its height and the gap above.
        title_height: f32 = 24.0,
        title_gap: f32 = 8.0,
        favicon_size: f32 = 16.0,
        /// Corner radius of the 16 pt favicon; larger placeholder icons keep the same proportion.
        favicon_radius: f32 = 3.5,
        favicon_gap: f32 = 6.0,
        /// The close button in a card's top-right corner: a small dark translucent circle.
        close_size: f32 = 24.0,
        close_glyph: f32 = 11.0,
        close_inset: f32 = 8.0,
        close_opacity: f32 = 0.55,
        /// A card without a picture yet (never shown, discarded): the site's icon this big on
        /// the page colour.
        placeholder_icon: f32 = 32.0,
        /// The header row (more button, set pill, new tab and done buttons): its height and the
        /// gap between its buttons.
        header_height: f32 = 56.0,
        button_gap: f32 = 10.0,
        /// The row of the Search Tabs field.
        search_height: f32 = 44.0,
        /// The space under the last row.
        bottom_padding: f32 = 24.0,
    }
}

tokens! {
    /// Axion's own window buttons (size and position are in `[layout]`, colours in `[window]`).
    WindowButtons {
        rim_darken: f32 = 0.2,
        /// Vertical gradient: the top this much lighter, the bottom this much darker.
        depth: f32 = 0.06,
        /// Extent and stroke of the glyphs as shares of the diameter.
        glyph_extent: f32 = 0.39,
        glyph_stroke: f32 = 0.09,
        /// Gap between the two triangles of the zoom glyph, as a share of the diameter.
        zoom_gap: f32 = 0.12,
    }
}

tokens! {
    /// Settings (spec §5.1: System Settings), a large panel centred in the browser window: its
    /// size, sidebar, toolbar and pane header.
    SettingsWindow {
        /// The panel's largest size, and the smallest it shrinks to before the window's own
        /// size limits it (pt).
        width: f32 = 1000.0,
        height: f32 = 700.0,
        min_width: f32 = 640.0,
        min_height: f32 = 420.0,
        /// Its size as shares of the window's (within the sizes above).
        width_share: f32 = 0.74,
        height_share: f32 = 0.86,
        /// The least room between the panel and the window's edges, and its corner radius.
        margin: f32 = 12.0,
        radius: f32 = 26.0,
        sidebar_width: f32 = 244.0,
        /// The sidebar is at most this share of the panel's width: in a small window the panes get
        /// the room instead of the list.
        sidebar_share: f32 = 0.3,
        /// The row of the window buttons and the pane's title bar.
        toolbar_height: f32 = 52.0,
        /// The round glass close button (X) in the top left corner of Settings and Passwords:
        /// its diameter, and its distance from the panel's left edge. Its centre lies on the
        /// header's centre line (`toolbar_height / 2` down), so with `x_inset + x_size / 2 =
        /// toolbar_height / 2` it is as far from the left edge as from the top, and with that
        /// equal to `radius` it sits concentric with the panel's rounded corner.
        x_size: f32 = 34.0,
        x_inset: f32 = 9.0,
        /// The sidebar's search field: its room at the sides and below.
        search_inset: f32 = 10.0,
        search_gap: f32 = 6.0,
        /// The account row on top of the sidebar and its avatar.
        account_height: f32 = 54.0,
        avatar_size: f32 = 36.0,
        /// The pane header: its icon tile (and the tile's corner radius), the gap beside it and
        /// the room below it.
        header_icon: f32 = 56.0,
        header_icon_radius: f32 = 13.0,
        header_gap: f32 = 14.0,
        header_bottom: f32 = 6.0,
        /// The pane header is an opaque strip; a hairline (width in pt) shows at its lower edge
        /// while the content is scrolled, fading in over this many seconds.
        header_line_width: f32 = 0.5,
        header_line_fade: f32 = 0.12,
        /// The back/forward pill beside the title: its height (the close button's size).
        nav_size: f32 = 34.0,
        /// A search field in a section's caption beside its title (Websites).
        header_search_width: f32 = 220.0,
        /// Websites: the list of sites scrolls once it has more rows than this.
        site_list_rows: u32 = 10,
        /// Search results shown at most (labelled settings and config keys).
        max_results: u32 = 40,
        /// Width of the value column of a config-only row.
        value_width: f32 = 180.0,
        /// Width of text fields in a form row.
        field_width: f32 = 260.0,
        /// Keyboard: the width of a shortcut's key button and of its conflict warning glyph.
        key_button_width: f32 = 170.0,
        key_warning: f32 = 16.0,
        /// The state dot of a network connection's row.
        status_dot: f32 = 10.0,
        /// Account: the large avatar of the account's header, the small ones of the list.
        profile_avatar: f32 = 64.0,
        /// Hovering the large avatar: the dark veil's opacity and the pencil's size (a share of
        /// the avatar).
        avatar_edit_veil: f32 = 0.45,
        avatar_edit_glyph: f32 = 0.38,
        list_avatar: f32 = 28.0,
        /// About: the app icon beside the version.
        about_icon: f32 = 64.0,
        /// A pane's sheets (Clear Browsing Data, a website's details): their content width and
        /// the most a list in them grows before it scrolls.
        sheet_width: f32 = 460.0,
        sheet_list_height: f32 = 300.0,
        /// Appearance › Liquid Glass: the live preview card (size, corner radius, the room
        /// between its edge and the glass buttons).
        glass_preview_width: f32 = 300.0,
        glass_preview_height: f32 = 108.0,
        glass_preview_radius: f32 = 10.0,
        glass_preview_inset: f32 = 12.0,
        /// Toolbar: the preview's room around the buttons, the address field's width in it,
        /// the width of a column of the "Add Item" popover and the room between its columns.
        toolbar_preview_inset: f32 = 10.0,
        toolbar_preview_field: f32 = 170.0,
        toolbar_add_column: f32 = 230.0,
        toolbar_add_gap: f32 = 12.0,
    }
}

tokens! {
    /// The welcome tour (first run, Settings › About › Welcome tour): a large modal panel
    /// centred in the window with one step at a time. Its share of the window, margin, corner
    /// radius and close button are Settings' (`controls.settings`).
    OnboardingWindow {
        /// The panel's largest and smallest size (pt).
        width: f32 = 760.0,
        height: f32 = 640.0,
        min_width: f32 = 560.0,
        min_height: f32 = 500.0,
        /// The width of a step's content (texts, cards, forms).
        content_width: f32 = 520.0,
        /// The width a step's two lines of text wrap at.
        text_width: f32 = 480.0,
        /// The big icon tile of a step, its corner radius and glyph as shares of its side; the
        /// first step shows the app icon larger.
        tile: f32 = 72.0,
        welcome_tile: f32 = 128.0,
        tile_radius_share: f32 = 0.23,
        tile_glyph_share: f32 = 0.56,
        /// Gaps: under the tile, under the title, under the text, between a step's parts.
        tile_gap: f32 = 16.0,
        title_gap: f32 = 8.0,
        text_gap: f32 = 26.0,
        part_gap: f32 = 26.0,
        /// The page indicator (a glass capsule of dots): a dot's diameter, the gap between dots
        /// and the room around them.
        dot_size: f32 = 7.0,
        dot_gap: f32 = 9.0,
        dots_padding_x: f32 = 13.0,
        dots_padding_y: f32 = 10.0,
        /// The footer: its room at the sides and above and below, and the width of the Back and Continue
        /// slots at its ends.
        footer_padding: f32 = 26.0,
        footer_bottom: f32 = 24.0,
        button_slot: f32 = 150.0,
        /// The last step's tips: the glyph tile and the gap to its text.
        tip_tile: f32 = 36.0,
        tip_gap: f32 = 14.0,
        /// The Look step's glass slider: its width, including the glyphs at its ends.
        slider_width: f32 = 300.0,
        /// The Import step lists at most this many browsers.
        import_rows: u32 = 4,
        /// A panel lower than this (pt) uses the compact sizes below: smaller tiles, gaps and
        /// footer room (the step's content scrolls above the pinned footer in any case).
        compact_below_height: f32 = 580.0,
        compact_tile: f32 = 40.0,
        compact_welcome_tile: f32 = 64.0,
        compact_tile_gap: f32 = 8.0,
        compact_title_gap: f32 = 4.0,
        compact_text_gap: f32 = 8.0,
        compact_part_gap: f32 = 8.0,
        compact_footer_padding: f32 = 16.0,
        compact_footer_bottom: f32 = 10.0,
    }
}

tokens! {
    /// The Passwords panel (Apple's Passwords app): a rounded sidebar column of category tiles,
    /// the list of items and the details of the selected one.
    PasswordsWindow {
        /// The panel's largest and smallest size (pt); its share of the window, its margin and
        /// corner radius are Settings' (`controls.settings`).
        width: f32 = 1040.0,
        height: f32 = 680.0,
        min_width: f32 = 760.0,
        min_height: f32 = 460.0,
        /// A panel narrower than this (pt) shows the categories sidebar over the list (opened
        /// with its toggle, closed by choosing a category) instead of beside it.
        compact_below_width: f32 = 840.0,
        /// The sidebar column: its width, its distance to the window's edges and its corners.
        sidebar_width: f32 = 248.0,
        sidebar_inset: f32 = 8.0,
        sidebar_radius: f32 = 16.0,
        /// The row of the window buttons and the toolbars.
        toolbar_height: f32 = 52.0,
        /// The middle column (the list of items).
        list_width: f32 = 300.0,
        /// The list's header: room at its sides, above and below.
        header_padding: f32 = 16.0,
        /// A list row: its height, its site icon (and that icon's corner radius as a share of
        /// it), the gap between icon and text, its room at the sides and its corners.
        row_height: f32 = 52.0,
        row_icon: f32 = 30.0,
        icon_radius_share: f32 = 0.24,
        row_gap: f32 = 10.0,
        row_padding: f32 = 10.0,
        /// Room around the rows inside the list.
        list_padding: f32 = 5.0,
        row_radius: f32 = 8.0,
        /// The category tiles: their height, the gap between them, the glyph circle, the corner
        /// radius and the room inside.
        tile_height: f32 = 66.0,
        tile_gap: f32 = 8.0,
        tile_icon: f32 = 26.0,
        tile_radius: f32 = 12.0,
        tile_padding: f32 = 8.0,
        /// The tiles' fill (the label colour at this opacity) when not selected.
        tile_fill: f32 = 0.06,
        /// The details: the big site icon, the content's widest extent, the room around it and
        /// between its cards.
        detail_icon: f32 = 64.0,
        detail_max_width: f32 = 560.0,
        detail_padding: f32 = 24.0,
        detail_gap: f32 = 16.0,
        /// The lock screen's field and its glyph.
        unlock_width: f32 = 260.0,
        unlock_icon: f32 = 48.0,
        /// Width of the value column of an edited row (its text field).
        field_width: f32 = 260.0,
    }
}

tokens! {
    /// The start page (`axion://home/`) on the kit: the clock and greeting as plain text over
    /// the wallpaper, the search field, the tiles, the Shields pill and the gear as glass, the
    /// gear's popover with the background thumbnails.
    StartPage {
        /// Free space at the page's sides; the content starts `top_share` of the window's height
        /// from the top, at least `top_min`.
        side_margin: f32 = 24.0,
        top_share: f32 = 0.09,
        top_min: f32 = 56.0,
        /// Between the clock block, the search field and the tiles; between clock and greeting.
        gap: f32 = 28.0,
        clock_gap: f32 = 2.0,
        /// Between the clock's digits and its AM/PM mark.
        ampm_gap: f32 = 8.0,
        /// The search field (a glass capsule) and the engine button at its start.
        search_width: f32 = 600.0,
        search_height: f32 = 48.0,
        engine_icon: f32 = 22.0,
        engine_radius: f32 = 6.0,
        engine_padding: f32 = 6.0,
        chevron: f32 = 9.0,
        /// The tiles: the area they use, one tile's cell, its glass face and the site icon on it.
        sites_width: f32 = 880.0,
        tile_width: f32 = 112.0,
        tile_height: f32 = 128.0,
        tile_gap_x: f32 = 14.0,
        tile_gap_y: f32 = 16.0,
        face: f32 = 72.0,
        face_radius: f32 = 20.0,
        icon: f32 = 40.0,
        icon_radius: f32 = 10.0,
        /// Between a face and the site's name.
        label_gap: f32 = 8.0,
        /// A column of the paging math (tile plus gap, the HTML page's 118).
        column_estimate: f32 = 118.0,
        /// The small caption over a row of tiles ("Top Sites", "Bookmarks"): the text's opacity
        /// on the picture (white) and its distance to the tiles, and the gap between the two
        /// blocks.
        caption_opacity: f32 = 0.7,
        caption_gap: f32 = 0.0,
        block_gap: f32 = 18.0,
        /// The buttons a hovered tile shows (pin, edit, remove): dark translucent circles.
        mini: f32 = 22.0,
        mini_glyph: f32 = 10.0,
        mini_gap: f32 = 4.0,
        mini_opacity: f32 = 0.55,
        /// The accent dot of a pinned site.
        pin_dot: f32 = 7.0,
        /// The page dots under the tiles (the current one wider) and the room each takes.
        dot: f32 = 7.0,
        dot_wide: f32 = 18.0,
        dot_gap: f32 = 6.0,
        dot_hit: f32 = 18.0,
        /// The gear button's distance from the page's top right corner (far enough in for its
        /// popover's arrow to point at its centre on the straight part of the panel's edge).
        gear_margin: f32 = 22.0,
        /// The Shields pill: distance from the bottom, height, side padding, gap between the
        /// stats and between a number and its label. It hides when the content above comes
        /// closer than `stats_clearance`.
        stats_bottom: f32 = 18.0,
        stats_height: f32 = 40.0,
        stats_padding_x: f32 = 20.0,
        stats_gap: f32 = 24.0,
        stat_gap: f32 = 6.0,
        stats_clearance: f32 = 12.0,
        /// The Shields pill's numbers on a dark and on a light glass face: trackers blocked
        /// (orange), bandwidth saved (blue), time saved (white; grey on light glass).
        stat_blocked_dark: Color = Color::rgb(0xFF9F0A),
        stat_blocked_light: Color = Color::rgb(0xC93400),
        stat_bandwidth_dark: Color = Color::rgb(0x64A8FF),
        stat_bandwidth_light: Color = Color::rgb(0x0A60D0),
        stat_time_dark: Color = Color::rgb(0xFFFFFF),
        stat_time_light: Color = Color::rgb(0x55555A),
        /// The gear's popover: its width, a row's height, the sliders' width.
        panel_width: f32 = 300.0,
        panel_row: f32 = 32.0,
        slider_width: f32 = 150.0,
        /// The largest dim (0-1) and blur (px) its sliders reach.
        dim_max: f32 = 0.8,
        blur_max: f32 = 30.0,
        /// The background thumbnails: size, corner radius (the selection ring's outside), the
        /// ring's width and its gap to the picture (the picture's corner follows the ring's), the
        /// gap between thumbnails, the glyph of the Add tile.
        thumb_width: f32 = 62.0,
        thumb_height: f32 = 40.0,
        thumb_radius: f32 = 10.0,
        thumb_ring: f32 = 2.0,
        thumb_ring_gap: f32 = 2.0,
        thumb_gap: f32 = 8.0,
        thumb_glyph: f32 = 16.0,
        /// The X on a hovered thumbnail (a dark translucent circle, no glass): diameter, glyph,
        /// inset from the picture's top right corner, the black's opacity.
        delete_size: f32 = 16.0,
        delete_glyph: f32 = 7.0,
        delete_inset: f32 = 2.0,
        delete_opacity: f32 = 0.6,
        /// The private tab's card.
        private_width: f32 = 520.0,
        private_padding: f32 = 20.0,
        private_radius: f32 = 20.0,
        private_glyph: f32 = 22.0,
        /// The widgets (Notes, Weather): a glass card's width, padding, corner radius, the gap
        /// between cards and between a card's rows, and the weather symbols (now, forecast).
        widget_width: f32 = 300.0,
        widget_padding: f32 = 16.0,
        widget_radius: f32 = 20.0,
        widget_gap: f32 = 14.0,
        widget_row_gap: f32 = 10.0,
        weather_icon: f32 = 40.0,
        forecast_icon: f32 = 22.0,
        /// The weather pill (it stands out of the page's flow in a corner and opens to a card on
        /// hover or click): its height, its least width (so it never changes size while the
        /// forecast loads), the card's width, the gap to the gear button and the bottom corners'
        /// distance from the Shields pill.
        weather_pill_height: f32 = 36.0,
        weather_pill_width: f32 = 92.0,
        weather_card_width: f32 = 280.0,
        weather_gap: f32 = 10.0,
    }
}

tokens! {
    /// How pointer input is read: what counts as a long press, a double click or a drag.
    Interaction {
        /// Seconds a press is held to count as a long press.
        long_press: f32 = 0.5,
        /// Two clicks within this many seconds are a double click.
        double_click: f32 = 0.4,
        /// A press that moves further than this (pt) is a drag, not a click.
        drag_threshold: f32 = 4.0,
    }
}

tokens! {
    /// `[controls]`: control metrics.
    Controls {
        sizes: Sizes = Sizes::default(),
        buttons: Buttons = Buttons::default(),
        hover_shine: HoverShine = HoverShine::default(),
        hover_fill: HoverFill = HoverFill::default(),
        text_button: TextButton = TextButton::default(),
        toolbar: Toolbar = Toolbar::default(),
        toolbar_edit: ToolbarEdit = ToolbarEdit::default(),
        text_field: TextField = TextField::default(),
        focus_ring: FocusRing = FocusRing::default(),
        switch: Switch = Switch::default(),
        slider: Slider = Slider::default(),
        checkbox: Checkbox = Checkbox::default(),
        stepper: Stepper = Stepper::default(),
        progress: Progress = Progress::default(),
        segmented: Segmented = Segmented::default(),
        menu: Menu = Menu::default(),
        popover: Popover = Popover::default(),
        sheet: Sheet = Sheet::default(),
        alert: Alert = Alert::default(),
        tooltip: Tooltip = Tooltip::default(),
        sidebar: SidebarRows = SidebarRows::default(),
        form: Form = Form::default(),
        list: List = List::default(),
        downloads: DownloadList = DownloadList::default(),
        dialogs: Dialogs = Dialogs::default(),
        overlay_button: OverlayButton = OverlayButton::default(),
        media: MediaControls = MediaControls::default(),
        playlist: PlaylistPage = PlaylistPage::default(),
        scroll: Scroll = Scroll::default(),
        empty_state: EmptyState = EmptyState::default(),
        picker: Picker = Picker::default(),
        split: Split = Split::default(),
        window_buttons: WindowButtons = WindowButtons::default(),
        tab_bar: TabBar = TabBar::default(),
        overview: Overview = Overview::default(),
        interaction: Interaction = Interaction::default(),
        settings: SettingsWindow = SettingsWindow::default(),
        passwords: PasswordsWindow = PasswordsWindow::default(),
        onboarding: OnboardingWindow = OnboardingWindow::default(),
        start_page: StartPage = StartPage::default(),
    }
}
