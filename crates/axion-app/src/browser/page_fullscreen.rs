//! Which page holds the window's fullscreen (HTML fullscreen: a video, a game) and when Axion
//! takes it back by itself.
//!
//! A page enters and leaves fullscreen through `EngineEvent::FullscreenRequested`. Leaving
//! can't be left to the page alone: when a link in a fullscreen player opens another tab (the
//! channel popup of YouTube's player), the new tab becomes the shown one and the old page's
//! "left fullscreen" was ignored for not being the shown view; Esc and the player's close
//! button then went to a page that had no fullscreen to leave, and the window stayed stuck.
//! So the page that went fullscreen is remembered ([`PageFullscreen::owner`]) and fullscreen
//! ends when:
//! - that page leaves it (whether it is shown or not),
//! - another tab is shown (a new tab from a link, a tab switch, the tab closing),
//! - that page's renderer is gone or it closed (a new document leaves fullscreen in Chromium,
//!   which reports it as the page leaving; a loading state is not used: an iframe loading in
//!   the background would end a film's fullscreen),
//! - Esc or the player's close button asks (always, whatever the page does).

use axion_engine::{Engine, ViewId};
use winit::window::Fullscreen;

use super::Browser;

/// What happened that may end (or start) a page's fullscreen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The page asked to enter (`true`) or leave fullscreen.
    Requested { view: ViewId, on: bool },
    /// The shown view is now this one (`None`: no page, e.g. the start page).
    Shown(Option<ViewId>),
    /// The view's renderer died or the view closed.
    Gone(ViewId),
    /// Esc, or the fullscreen player's close button.
    Leave,
}

/// What the browser does about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Nothing,
    /// The window goes fullscreen for this page.
    Enter,
    /// The window leaves fullscreen; the page (if still there) is told to leave it too.
    Leave(Option<ViewId>),
}

/// See the module docs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PageFullscreen {
    owner: Option<ViewId>,
}

impl PageFullscreen {
    /// The page that holds the fullscreen.
    pub(crate) fn owner(&self) -> Option<ViewId> {
        self.owner
    }

    /// Whether a page holds it.
    pub(crate) fn active(&self) -> bool {
        self.owner.is_some()
    }

    /// `shown`: the view shown now.
    pub(crate) fn handle(&mut self, event: Event, shown: Option<ViewId>) -> Outcome {
        match (event, self.owner) {
            // Only the shown page may take the window.
            (Event::Requested { view, on: true }, _) if Some(view) == shown => {
                self.owner = Some(view);
                Outcome::Enter
            }
            (Event::Requested { on: true, .. }, _) => Outcome::Nothing,
            // The page that has it leaves (also when it is not shown any more), or the shown
            // page says it isn't fullscreen while the window is.
            (Event::Requested { view, on: false }, Some(owner)) if view == owner || Some(view) == shown => {
                self.owner = None;
                Outcome::Leave(Some(owner))
            }
            (Event::Shown(now), Some(owner)) if now != Some(owner) => {
                self.owner = None;
                Outcome::Leave(Some(owner))
            }
            (Event::Gone(view), Some(owner)) if view == owner => {
                self.owner = None;
                Outcome::Leave(Some(owner))
            }
            (Event::Leave, Some(owner)) => {
                self.owner = None;
                Outcome::Leave(Some(owner))
            }
            _ => Outcome::Nothing,
        }
    }
}

impl Browser {
    /// Feeds `event` to the page fullscreen's state and carries out what follows.
    pub(super) fn page_fullscreen_event(&mut self, event: Event) {
        let shown = self.active_view();
        match self.page_fs.handle(event, shown) {
            Outcome::Nothing => {}
            Outcome::Enter => {
                tracing::info!(?shown, "a page went fullscreen");
                self.set_page_fullscreen_window(true);
            }
            Outcome::Leave(owner) => {
                tracing::info!(?owner, ?event, "page fullscreen ends");
                // The page leaves it too (off-screen pages don't on Esc by themselves); a page
                // that is gone, or that left by itself, has nothing to leave.
                if let Some(view) = owner
                    && !matches!(event, Event::Gone(_) | Event::Requested { on: false, .. })
                {
                    // Chromium's own exit (whatever the page's scripts do, shown or not), and
                    // the page's for a player that keeps a fullscreen state of its own.
                    self.engine.exit_fullscreen(view);
                    self.engine.run_script(
                        view,
                        "document.fullscreenElement && document.exitFullscreen();",
                        false,
                    );
                }
                self.set_page_fullscreen_window(false);
            }
        }
    }

    /// The window and the chrome follow a page's fullscreen (the Playlist's own fullscreen
    /// player keeps them while it is up).
    fn set_page_fullscreen_window(&mut self, on: bool) {
        if self.playlist.fullscreen {
            return;
        }
        self.release_pointer_holds();
        self.chrome.set_page_fullscreen(on);
        // In F11 fullscreen the window stays fullscreen after the video.
        let window = on || self.chrome.presentation();
        self.window.set_fullscreen(window.then_some(Fullscreen::Borderless(None)));
        self.update_layout();
        self.kit.invalidate();
    }

    /// Every frame while a page holds the fullscreen: showing another tab ends it.
    pub(super) fn sync_page_fullscreen(&mut self) {
        if self.page_fs.active() {
            self.page_fullscreen_event(Event::Shown(self.active_view()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: ViewId = ViewId(1);
    const B: ViewId = ViewId(2);

    fn entered() -> PageFullscreen {
        let mut fs = PageFullscreen::default();
        assert_eq!(fs.handle(Event::Requested { view: A, on: true }, Some(A)), Outcome::Enter);
        assert_eq!(fs.owner(), Some(A));
        fs
    }

    #[test]
    fn only_the_shown_page_enters_and_the_owner_leaves() {
        let mut fs = PageFullscreen::default();
        assert_eq!(fs.handle(Event::Requested { view: B, on: true }, Some(A)), Outcome::Nothing);
        assert!(!fs.active());
        let mut fs = entered();
        assert_eq!(fs.handle(Event::Requested { view: B, on: false }, Some(A)), Outcome::Nothing);
        assert_eq!(fs.handle(Event::Requested { view: A, on: false }, Some(A)), Outcome::Leave(Some(A)));
        assert!(!fs.active());
        // Nothing left to leave.
        assert_eq!(fs.handle(Event::Leave, Some(A)), Outcome::Nothing);
    }

    #[test]
    fn a_link_that_opens_another_tab_ends_it() {
        // The fullscreen player's channel link opens a new tab, which is shown: the window
        // leaves fullscreen and the old page is told to leave it.
        let mut fs = entered();
        assert_eq!(fs.handle(Event::Shown(Some(B)), Some(B)), Outcome::Leave(Some(A)));
        // Its late "left fullscreen" changes nothing more.
        assert_eq!(fs.handle(Event::Requested { view: A, on: false }, Some(B)), Outcome::Nothing);
        // Showing the start page (no view) ends it too.
        let mut fs = entered();
        assert_eq!(fs.handle(Event::Shown(None), None), Outcome::Leave(Some(A)));
        // Still the same tab shown: nothing.
        let mut fs = entered();
        assert_eq!(fs.handle(Event::Shown(Some(A)), Some(A)), Outcome::Nothing);
        assert!(fs.active());
    }

    #[test]
    fn a_late_leave_from_a_page_no_longer_shown_still_counts() {
        // The page left fullscreen while another tab was being shown: the owner's leave counts.
        let mut fs = entered();
        assert_eq!(fs.handle(Event::Requested { view: A, on: false }, Some(B)), Outcome::Leave(Some(A)));
    }

    #[test]
    fn a_crash_closing_and_esc_end_it() {
        let mut fs = entered();
        assert_eq!(fs.handle(Event::Gone(B), Some(A)), Outcome::Nothing, "another view closed");
        assert_eq!(fs.handle(Event::Gone(A), Some(A)), Outcome::Leave(Some(A)));
        let mut fs = entered();
        assert_eq!(fs.handle(Event::Leave, Some(A)), Outcome::Leave(Some(A)), "Esc always leaves");
        assert!(!fs.active());
    }
}
