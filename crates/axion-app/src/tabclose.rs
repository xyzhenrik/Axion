//! Closing a tab: the widths the tab bar holds while the pointer stays on it
//! (`tabs.keep_width_while_closing`), so the next close button is under the pointer.

/// The width a tab gets while the bar holds the widths of the tabs it had before a close: the
/// width it would get anyway, but never wider than the held one.
pub fn held_width(wanted: f32, held: Option<f32>) -> f32 {
    held.map_or(wanted, |h| wanted.min(h))
}

/// Whether a width hold ends at once: the setting is off, a drag started, or one tab is left (the
/// single-tab bar hides, nothing is held for the next close).
pub fn release_hold_now(keep: bool, dragging: bool, tabs: usize) -> bool {
    !keep || dragging || tabs <= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_widths_never_grow_the_tabs() {
        assert_eq!(held_width(240.0, None), 240.0);
        assert_eq!(held_width(240.0, Some(180.0)), 180.0);
        // Not enough room even for the held width: the tabs shrink as usual.
        assert_eq!(held_width(120.0, Some(180.0)), 120.0);
    }

    #[test]
    fn hold_ends_when_off_dragging_or_one_tab_left() {
        assert!(release_hold_now(false, false, 5));
        assert!(release_hold_now(true, true, 5));
        assert!(release_hold_now(true, false, 1));
        assert!(release_hold_now(true, false, 0));
        assert!(!release_hold_now(true, false, 2));
    }

    #[test]
    fn no_hold_means_the_row_takes_its_new_widths() {
        // Without a hold the width is exactly what the new tab count gets, pointer or not.
        assert_eq!(held_width(300.0, None), 300.0);
        assert!(!axion_config::Config::default().tabs.keep_width_while_closing);
    }
}
