//! The named motions of the design and the Reduce Motion policy.
//!
//! The defaults here are the design's values; the caller overrides them from config through
//! [`MotionTable::from_lookup`] or [`MotionTable::set`], keyed by [`MotionToken::key`].

use crate::Spring;

/// How a value gets to its target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Spring(Spring),
    /// A linear fade (hover and classic menus; also the Reduce Motion cross-fade).
    Linear {
        duration: f32,
    },
    /// No animation.
    Instant,
}

impl Motion {
    pub const fn spring(duration: f32, bounce: f32) -> Self {
        Self::Spring(Spring::new(duration, bounce))
    }

    pub const fn linear(duration: f32) -> Self {
        Self::Linear { duration }
    }
}

macro_rules! tokens {
    ($($(#[$doc:meta])* $name:ident = $key:literal, $motion:expr;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum MotionToken {
            $($(#[$doc])* $name,)*
        }

        impl MotionToken {
            pub const ALL: [Self; [$($key),*].len()] = [$(Self::$name),*];

            /// The name of the token's config entry (under `motion`).
            pub const fn key(self) -> &'static str {
                match self {
                    $(Self::$name => $key,)*
                }
            }

            pub const fn default_motion(self) -> Motion {
                match self {
                    $(Self::$name => $motion,)*
                }
            }
        }
    };
}

tokens! {
    /// Hover fills and glyph reveals fading in.
    HoverIn = "hover_in", Motion::linear(0.12);
    HoverOut = "hover_out", Motion::linear(0.20);
    /// Press tint and scale going down.
    PressIn = "press_in", Motion::spring(0.20, 0.0);
    PressRelease = "press_release", Motion::spring(0.35, 0.25);
    /// Switch knob and checkbox.
    Toggle = "toggle", Motion::spring(0.30, 0.25);
    /// Slider or switch knob turning to glass and swelling.
    KnobLift = "knob_lift", Motion::spring(0.25, 0.2);
    /// Segmented lens, sidebar selection, tab pill.
    Selection = "selection", Motion::spring(0.35, 0.12);
    /// Sheets, alerts and toasts scaling in.
    MorphOpen = "morph_open", Motion::spring(0.48, 0.10);
    MorphClose = "morph_close", Motion::spring(0.38, 0.0);
    /// Popovers and menus appearing: a quick ease-out fade with a tiny scale from the anchor.
    PopoverIn = "popover_in", Motion::spring(0.18, 0.0);
    /// Popovers and menus leaving: a quicker fade.
    PopoverOut = "popover_out", Motion::linear(0.10);
    /// A glass button splitting into two (a new cell emerging from its neighbour) and back.
    Split = "split", Motion::spring(0.30, 0.0);
    /// A button swapping its glyph in place (a short swell and a cross-swap).
    Swap = "swap", Motion::spring(0.32, 0.0);
    /// Plain fades.
    MenuIn = "menu_in", Motion::linear(0.10);
    MenuOut = "menu_out", Motion::linear(0.20);
    Sheet = "sheet", Motion::spring(0.40, 0.0);
    /// Tab overview zoom.
    Overview = "overview", Motion::spring(0.30, 0.03);
    /// Generic layout changes.
    Layout = "layout", Motion::spring(0.5, 0.0);
    /// The sidebar sliding in and out (docked or floating).
    Sidebar = "sidebar", Motion::spring(0.5, 0.0);
    /// The toolbar's sidebar-closed items fading with the sidebar's slide.
    SidebarChrome = "sidebar_chrome", Motion::spring(0.22, 0.0);
    /// Items making room for a dragged one and settling after the drop (tabs).
    Reorder = "reorder", Motion::spring(0.28, 0.0);
    TooltipFade = "tooltip_fade", Motion::linear(0.12);
    /// The click bounce of glass controls (see [`MotionTable::bounce_scale`]).
    BounceClick = "bounce_click", Motion::spring(0.26, 0.3);
    /// The skip buttons' arrow turning once when tapped.
    SkipTurn = "skip_turn", Motion::spring(0.30, 0.0);
    /// The separate tab bar's strip coming and going (its height; the page follows).
    TabBar = "tab_bar", Motion::spring(0.28, 0.0);
    /// The switch between the separate and the compact tab bar (one spring for everything that moves).
    TabBarLayout = "tab_bar_layout", Motion::spring(0.34, 0.0);
    /// The strip's contents fading and sliding in as it opens.
    TabBarContent = "tab_bar_content", Motion::spring(0.22, 0.0);
    /// The selected tab's glass appearing on a newly selected tab (fade and scale, no travel).
    TabSelectIn = "tab_select_in", Motion::spring(0.14, 0.0);
    /// The glass leaving the tab that was selected.
    TabSelectOut = "tab_select_out", Motion::linear(0.08);
}

impl MotionToken {
    /// Motions that move or resize a surface; Reduce Motion replaces them with a cross-fade.
    pub const fn is_morph(self) -> bool {
        matches!(self, Self::MorphOpen | Self::MorphClose | Self::Overview)
    }
}

/// What the Reduce Motion setting does to every motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReduceMotion {
    pub enabled: bool,
    /// Springs become critically damped and their duration is multiplied by this.
    pub duration_scale: f32,
    /// Length of the cross-fade that replaces a morph, in seconds.
    pub crossfade: f32,
}

impl Default for ReduceMotion {
    fn default() -> Self {
        Self { enabled: false, duration_scale: 0.6, crossfade: 0.15 }
    }
}

/// All motions plus the few motion numbers that are not springs.
#[derive(Clone, Debug, PartialEq)]
pub struct MotionTable {
    motions: [Motion; MotionToken::ALL.len()],
    pub reduce: ReduceMotion,
    /// Peak scale of the click bounce.
    pub bounce_scale: f32,
    /// Seconds before the first tooltip shows (moving on to the next one has no delay).
    pub tooltip_delay: f32,
}

impl Default for MotionTable {
    fn default() -> Self {
        Self {
            motions: MotionToken::ALL.map(MotionToken::default_motion),
            reduce: ReduceMotion::default(),
            bounce_scale: 1.04,
            tooltip_delay: 0.8,
        }
    }
}

impl MotionTable {
    /// The defaults with every token `lookup` knows (by [`MotionToken::key`]) replaced.
    pub fn from_lookup(mut lookup: impl FnMut(&'static str) -> Option<Motion>) -> Self {
        let mut table = Self::default();
        for token in MotionToken::ALL {
            if let Some(motion) = lookup(token.key()) {
                table.set(token, motion);
            }
        }
        table
    }

    pub fn set(&mut self, token: MotionToken, motion: Motion) {
        self.motions[token as usize] = motion;
    }

    /// The motion to use for `token`, with Reduce Motion applied.
    pub fn resolve(&self, token: MotionToken) -> Motion {
        let motion = self.motions[token as usize];
        if !self.reduce.enabled {
            return motion;
        }
        // Bounces, splits and glyph swaps happen at once.
        if matches!(token, MotionToken::BounceClick | MotionToken::Split | MotionToken::Swap) {
            return Motion::Instant;
        }
        if token.is_morph() {
            return Motion::linear(self.reduce.crossfade);
        }
        match motion {
            Motion::Spring(s) => Motion::spring(s.duration * self.reduce.duration_scale, 0.0),
            other => other,
        }
    }

    /// A press or lift swell factor: 1 under Reduce Motion.
    pub fn scale(&self, factor: f32) -> f32 {
        if self.reduce.enabled { 1.0 } else { factor }
    }

    /// Whether surfaces may morph, zoom and rubber-band (not just cross-fade).
    pub fn moves(&self) -> bool {
        !self.reduce.enabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_design_values() {
        let table = MotionTable::default();
        assert_eq!(table.resolve(MotionToken::MorphOpen), Motion::spring(0.48, 0.10));
        assert_eq!(table.resolve(MotionToken::Toggle), Motion::spring(0.30, 0.25));
        assert_eq!(table.resolve(MotionToken::HoverOut), Motion::linear(0.20));
        let mut keys: Vec<_> = MotionToken::ALL.iter().map(|t| t.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), MotionToken::ALL.len());
    }

    #[test]
    fn config_overrides_by_key() {
        let table = MotionTable::from_lookup(|key| (key == "sheet").then_some(Motion::spring(1.0, 0.2)));
        assert_eq!(table.resolve(MotionToken::Sheet), Motion::spring(1.0, 0.2));
        assert_eq!(table.resolve(MotionToken::Layout), MotionToken::Layout.default_motion());
    }

    #[test]
    fn reduce_motion_removes_bounce_scale_and_morphs() {
        let mut table = MotionTable::default();
        table.reduce.enabled = true;
        assert_eq!(table.resolve(MotionToken::Toggle), Motion::spring(0.30 * 0.6, 0.0));
        assert_eq!(table.resolve(MotionToken::MorphOpen), Motion::linear(0.15));
        assert_eq!(table.resolve(MotionToken::Overview), Motion::linear(0.15));
        assert_eq!(table.resolve(MotionToken::BounceClick), Motion::Instant);
        assert_eq!(table.resolve(MotionToken::Split), Motion::Instant);
        assert_eq!(table.resolve(MotionToken::Swap), Motion::Instant);
        // Popovers still fade (critically damped, shorter); only their scale goes.
        assert_eq!(table.resolve(MotionToken::PopoverIn), Motion::spring(0.18 * 0.6, 0.0));
        assert_eq!(table.resolve(MotionToken::HoverIn), Motion::linear(0.12));
        assert_eq!(table.scale(1.18), 1.0);
        assert!(!table.moves());
        for token in MotionToken::ALL {
            if let Motion::Spring(s) = table.resolve(token) {
                assert_eq!(s.bounce, 0.0, "{token:?}");
            }
        }
    }

    #[test]
    fn the_overview_zoom_is_quick_monotone_and_retargets_smoothly() {
        use crate::Animated;
        let table = MotionTable::default();
        let motion = table.resolve(MotionToken::Overview);
        let Motion::Spring(spring) = motion else { panic!("a spring") };
        assert!((0.25..=0.4).contains(&spring.duration) && spring.bounce <= 0.05, "{spring:?}");
        // Opening: rises monotonically up to the target (a hint of overshoot after it).
        let dt = 1.0 / 120.0;
        let mut a = Animated::new(0.0_f32);
        a.animate_to(1.0, motion);
        let (mut last, mut t) = (0.0, 0.0);
        while a.step(dt) && a.value() < 1.0 {
            assert!(a.value() >= last, "{last} -> {}", a.value());
            last = a.value();
            t += dt;
        }
        assert!(t < 0.45, "reaches the grid in {t} s");
        // Closing while it opens: value and velocity carry over, no jump.
        let mut a = Animated::new(0.0_f32);
        a.animate_to(1.0, motion);
        for _ in 0..20 {
            a.step(dt);
        }
        let (x, v) = (a.value(), a.velocity());
        a.animate_to(0.0, table.resolve(MotionToken::Overview));
        assert_eq!((a.value(), a.velocity()), (x, v));
        a.step(dt);
        assert!((a.value() - x).abs() < 0.05, "{x} -> {}", a.value());
        // Reduce Motion: a plain cross-fade, no spring.
        let mut reduced = MotionTable::default();
        reduced.reduce.enabled = true;
        assert!(matches!(reduced.resolve(MotionToken::Overview), Motion::Linear { .. }));
    }
}
