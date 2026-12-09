//! Where a link that another app handed to the running Axion opens.
//!
//! Kept free of the window and the engine so the decision can be tested.

use axion_config::ExternalInNewWindow;

/// What to do with a link from another app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// A new tab in the existing window (the common case).
    NewTab,
    /// A window of its own.
    NewWindow,
}

/// The placement for a link, given the setting and whether the existing window is fullscreen
/// (the page, the player or the whole window): a fullscreen window shows nothing beside its
/// content, so `FullscreenOnly` gives the link a window of its own.
pub fn placement(policy: ExternalInNewWindow, window_fullscreen: bool) -> Placement {
    match policy {
        ExternalInNewWindow::Always => Placement::NewWindow,
        ExternalInNewWindow::FullscreenOnly if window_fullscreen => Placement::NewWindow,
        ExternalInNewWindow::FullscreenOnly | ExternalInNewWindow::Never => Placement::NewTab,
    }
}

/// The policy in force: `general.fullscreen_link_new_window = false` (the older switch) turns
/// `fullscreen_only` into `never`.
pub fn effective_policy(policy: ExternalInNewWindow, fullscreen_switch: bool) -> ExternalInNewWindow {
    match policy {
        ExternalInNewWindow::FullscreenOnly if !fullscreen_switch => ExternalInNewWindow::Never,
        other => other,
    }
}

/// Where a link goes while the policy puts it in a window of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// The one extra window opened for earlier links is still there: the link joins it as a tab.
    ExistingWindow,
    /// There is none (never opened, or closed since): open one.
    NewWindow,
}

/// `NewWindow` placements from the policy `FullscreenOnly` share one extra window (the user
/// wants one new window while the main window is fullscreen, not one per link); `Always` is
/// explicit and gives every link its own. `extra_alive`: the window opened for earlier links
/// still runs.
pub fn link_target(policy: ExternalInNewWindow, extra_alive: bool) -> LinkTarget {
    match policy {
        ExternalInNewWindow::FullscreenOnly if extra_alive => LinkTarget::ExistingWindow,
        _ => LinkTarget::NewWindow,
    }
}

/// A new extra window may take this long (seconds) to open its socket before it counts as lost.
pub const WINDOW_START_TIMEOUT_SECS: u64 = 30;
/// Links waiting for the extra window's socket are offered again this often (milliseconds).
pub const FORWARD_RETRY_MS: u64 = 100;

/// The extra window opened for links while the main window was fullscreen, and the links
/// waiting for it to start listening.
pub struct LinkWindow {
    pub pid: u32,
    pub started: std::time::Instant,
    pub last_try: std::time::Instant,
    pub queued: Vec<crate::instance::Request>,
}

impl LinkWindow {
    pub fn new(pid: u32) -> Self {
        let now = std::time::Instant::now();
        Self { pid, started: now, last_try: now, queued: Vec::new() }
    }
}

/// Whether a handed-over argument is something to open (not blank, not a switch).
pub fn is_openable(url: &str) -> bool {
    let url = url.trim();
    !url.is_empty() && !url.starts_with('-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_only_opens_a_window_just_for_fullscreen() {
        assert_eq!(placement(ExternalInNewWindow::FullscreenOnly, false), Placement::NewTab);
        assert_eq!(placement(ExternalInNewWindow::FullscreenOnly, true), Placement::NewWindow);
    }

    #[test]
    fn always_and_never_ignore_fullscreen() {
        for fullscreen in [false, true] {
            assert_eq!(placement(ExternalInNewWindow::Always, fullscreen), Placement::NewWindow);
            assert_eq!(placement(ExternalInNewWindow::Never, fullscreen), Placement::NewTab);
        }
    }

    #[test]
    fn the_older_switch_turns_fullscreen_only_off() {
        use ExternalInNewWindow::*;
        assert_eq!(effective_policy(FullscreenOnly, false), Never);
        assert_eq!(effective_policy(FullscreenOnly, true), FullscreenOnly);
        assert_eq!(effective_policy(Always, false), Always);
    }

    #[test]
    fn the_default_is_fullscreen_only() {
        assert_eq!(ExternalInNewWindow::default(), ExternalInNewWindow::FullscreenOnly);
    }

    #[test]
    fn fullscreen_links_share_one_extra_window() {
        use ExternalInNewWindow::*;
        assert_eq!(link_target(FullscreenOnly, false), LinkTarget::NewWindow);
        assert_eq!(link_target(FullscreenOnly, true), LinkTarget::ExistingWindow);
        // Closed since: the next one opens a window again.
        assert_eq!(link_target(FullscreenOnly, false), LinkTarget::NewWindow);
        assert_eq!(link_target(Always, true), LinkTarget::NewWindow);
    }

    #[test]
    fn switches_and_blanks_are_not_urls() {
        assert!(is_openable("https://example.com"));
        assert!(!is_openable("  "));
        assert!(!is_openable("--new-window"));
    }
}
