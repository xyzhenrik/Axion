//! Tearing a tab off the strip into a window of its own, the way Brave and Chrome do it.
//!
//! No system drag-and-drop is involved (that is what showed a ghost card and made file-drop
//! targets of other apps light up): as soon as the pointer is off the strip the tab becomes a
//! window of its own that is under the pointer at once and, where the display server lets a
//! client place its windows (X11, XWayland), follows it until the button goes up. Where it does
//! not (native Wayland: a client cannot position its windows, and `xdg_toplevel.move` takes the
//! serial of a press on the window's own surface) the window is prepared the same way but opens
//! when the button goes up, and the torn tab floats in the source window meanwhile.
//!
//! The window process starts when the drag starts (Chromium takes a second to come up, far
//! more than the budget between crossing the threshold and seeing the window), waits hidden,
//! takes the tab when it is torn off (`Adopt`), shows when told (`Go`), and quits when the drag
//! ends on the strip (`Cancel`). This module is the pure state of that dance; the browser acts
//! on the [`Action`]s.

/// How a new window can be put under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    /// The client sets its window's position (X11, XWayland): the window follows the pointer.
    Follow,
    /// It cannot: the window shows where the compositor puts it, when the button goes up.
    OnRelease,
}

/// Where a tab drag is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Nothing is torn or prepared.
    Idle,
    /// The tab is dragged on its strip; its window process is starting (or is up) hidden.
    Prepared,
    /// Off the strip, the window has the tab but is not shown ([`Platform::OnRelease`]).
    Torn,
    /// Off the strip, the window is shown and follows the pointer ([`Platform::Follow`]).
    Following,
    /// Over another window's strip: letting go re-attaches the tab there.
    Merging,
    /// The button went up; the window stays where it is.
    Released,
}

/// What the browser does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Start the window process (hidden, holding for its tab).
    Prepare,
    /// The tab left the strip: the window takes it (hidden).
    Adopt,
    /// Show the window.
    Go,
    /// The drag ended on the strip (or was cancelled): the prepared window goes away.
    Cancel,
    /// Hand the tab back to the window under the pointer.
    Merge,
}

#[derive(Debug)]
pub struct Tear {
    phase: Phase,
    platform: Platform,
    /// Start the window process when the drag starts (else when the tab is torn off).
    prewarm: bool,
    prepared: bool,
}

impl Tear {
    pub fn new(platform: Platform, prewarm: bool) -> Self {
        Self { phase: Phase::Idle, platform, prewarm, prepared: false }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Whether the window process exists (started and not cancelled).
    pub fn prepared(&self) -> bool {
        self.prepared
    }

    /// A tab drag started on the strip.
    pub fn drag_started(&mut self) -> Vec<Action> {
        if self.phase != Phase::Idle {
            return Vec::new();
        }
        self.phase = Phase::Prepared;
        if self.prewarm {
            self.prepared = true;
            vec![Action::Prepare]
        } else {
            Vec::new()
        }
    }

    /// The pointer is off the strip (`torn`) or back on it.
    pub fn zone(&mut self, torn: bool) -> Vec<Action> {
        match (self.phase, torn) {
            (Phase::Prepared, true) => {
                let mut actions = Vec::new();
                if !self.prepared {
                    self.prepared = true;
                    actions.push(Action::Prepare);
                }
                actions.push(Action::Adopt);
                match self.platform {
                    Platform::Follow => {
                        self.phase = Phase::Following;
                        actions.push(Action::Go);
                    }
                    Platform::OnRelease => self.phase = Phase::Torn,
                }
                actions
            }
            // Back on the strip before the window showed: it is only prepared again.
            (Phase::Torn, false) => {
                self.phase = Phase::Prepared;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// The pointer is over another window's strip (or left it): only a shown window follows,
    /// and only it can be handed back.
    pub fn over_strip_of_another_window(&mut self, over: bool) {
        match (self.phase, over) {
            (Phase::Following, true) => self.phase = Phase::Merging,
            (Phase::Merging, false) => self.phase = Phase::Following,
            _ => {}
        }
    }

    /// The button went up.
    pub fn released(&mut self) -> Vec<Action> {
        let phase = std::mem::replace(&mut self.phase, Phase::Released);
        match phase {
            // Let go on the strip: a reorder, the window process is not needed.
            Phase::Prepared => self.idle(true),
            Phase::Torn => vec![Action::Go],
            Phase::Merging => vec![Action::Merge],
            Phase::Following => Vec::new(),
            Phase::Idle | Phase::Released => {
                self.phase = phase;
                Vec::new()
            }
        }
    }

    /// Escape (or the tab went away) while dragging.
    pub fn cancelled(&mut self) -> Vec<Action> {
        match self.phase {
            // The window already shows and follows the pointer: it stays (it is the tab now).
            Phase::Following | Phase::Merging => self.released(),
            Phase::Idle | Phase::Released => Vec::new(),
            Phase::Prepared | Phase::Torn => self.idle(true),
        }
    }

    /// The drag is over and its window was dealt with: ready for the next drag.
    pub fn finished(&mut self) {
        self.phase = Phase::Idle;
        self.prepared = false;
    }

    fn idle(&mut self, cancel: bool) -> Vec<Action> {
        let prepared = std::mem::replace(&mut self.prepared, false);
        self.phase = Phase::Idle;
        if cancel && prepared { vec![Action::Cancel] } else { Vec::new() }
    }
}

/// Where a window follows the pointer: the source window's top-left (physical px) moved by how
/// far the pointer went from where the tab was pressed (`start` to `now`, logical px).
pub fn follow_position(
    source_origin: (i32, i32),
    start: glam::Vec2,
    now: glam::Vec2,
    scale: f32,
) -> (i32, i32) {
    crate::tabdrag::torn_off_origin(source_origin, start, now, scale)
}

/// Where a following window goes given the pointer's place on the screen (physical px) and the
/// offset (logical px) of the press inside the window it left: the pointer stays on the same
/// spot of the new window as it was on the old one.
pub fn follow_from_pointer(pointer: (i32, i32), grab: glam::Vec2, scale: f32) -> (i32, i32) {
    let g = grab * scale;
    (pointer.0 - g.x.round() as i32, pointer.1 - g.y.round() as i32)
}

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::*;

    #[test]
    fn x11_follows_from_the_moment_the_tab_is_torn() {
        let mut t = Tear::new(Platform::Follow, true);
        assert_eq!(t.drag_started(), [Action::Prepare], "the process starts with the drag");
        assert_eq!(t.phase(), Phase::Prepared);
        assert!(t.zone(false).is_empty(), "on the strip nothing happens");
        assert_eq!(t.zone(true), [Action::Adopt, Action::Go], "off it: the window takes the tab and shows");
        assert_eq!(t.phase(), Phase::Following);
        assert!(t.zone(true).is_empty(), "no second hand-off");
        assert!(t.zone(false).is_empty(), "a window that shows does not go back");
        assert_eq!(t.phase(), Phase::Following);
        assert!(t.released().is_empty(), "let go: the window stays where it is");
        assert_eq!(t.phase(), Phase::Released);
        t.finished();
        assert_eq!(t.phase(), Phase::Idle);
    }

    #[test]
    fn wayland_prepares_and_opens_the_window_on_release() {
        let mut t = Tear::new(Platform::OnRelease, true);
        assert_eq!(t.drag_started(), [Action::Prepare]);
        assert_eq!(t.zone(true), [Action::Adopt], "the window takes the tab but stays hidden");
        assert_eq!(t.phase(), Phase::Torn);
        // Back on the strip: still only prepared (nothing was shown).
        assert!(t.zone(false).is_empty());
        assert_eq!(t.phase(), Phase::Prepared);
        assert_eq!(t.zone(true), [Action::Adopt]);
        assert_eq!(t.released(), [Action::Go], "the button goes up: it shows");
    }

    #[test]
    fn letting_go_on_the_strip_cancels_the_prepared_window() {
        for platform in [Platform::Follow, Platform::OnRelease] {
            let mut t = Tear::new(platform, true);
            t.drag_started();
            assert_eq!(t.released(), [Action::Cancel], "{platform:?}");
            assert_eq!(t.phase(), Phase::Idle);
            t.drag_started();
            assert_eq!(t.cancelled(), [Action::Cancel], "{platform:?}: Escape too");
        }
        // Escape after the window showed: it is the tab now.
        let mut t = Tear::new(Platform::Follow, true);
        t.drag_started();
        t.zone(true);
        assert!(t.cancelled().is_empty());
        assert_eq!(t.phase(), Phase::Released);
        // Escape while torn but hidden: nothing was shown, so it goes.
        let mut t = Tear::new(Platform::OnRelease, true);
        t.drag_started();
        t.zone(true);
        assert_eq!(t.cancelled(), [Action::Cancel]);
    }

    #[test]
    fn without_prewarming_the_process_starts_at_the_tear() {
        let mut t = Tear::new(Platform::Follow, false);
        assert!(t.drag_started().is_empty());
        assert!(!t.prepared());
        assert!(t.released().is_empty(), "a reorder starts and cancels nothing");
        t.finished();
        t.drag_started();
        assert_eq!(t.zone(true), [Action::Prepare, Action::Adopt, Action::Go]);
        assert!(t.prepared());
    }

    #[test]
    fn over_another_windows_strip_letting_go_hands_the_tab_back() {
        let mut t = Tear::new(Platform::Follow, true);
        t.drag_started();
        t.zone(true);
        t.over_strip_of_another_window(true);
        assert_eq!(t.phase(), Phase::Merging);
        t.over_strip_of_another_window(false);
        assert_eq!(t.phase(), Phase::Following);
        t.over_strip_of_another_window(true);
        assert_eq!(t.released(), [Action::Merge]);
        // A window that is not shown yet cannot merge.
        let mut t = Tear::new(Platform::OnRelease, true);
        t.drag_started();
        t.zone(true);
        t.over_strip_of_another_window(true);
        assert_eq!(t.phase(), Phase::Torn);
    }

    #[test]
    fn the_window_keeps_the_pointer_on_the_spot_where_the_tab_was_grabbed() {
        // Source window at (100, 50); pressed at (300, 70) (window pt); scale 2.
        let source = (100, 50);
        let start = Vec2::new(300.0, 70.0);
        // The pointer is dragged 200 pt right and 400 pt down inside the source's coordinates.
        let now = Vec2::new(500.0, 470.0);
        let origin = follow_position(source, start, now, 2.0);
        assert_eq!(origin, (500, 850));
        // The pointer on the screen: the source's origin plus the pointer in it.
        let pointer = (source.0 + (now.x * 2.0) as i32, source.1 + (now.y * 2.0) as i32);
        assert_eq!(follow_from_pointer(pointer, start, 2.0), origin, "both ways agree");
    }
}
