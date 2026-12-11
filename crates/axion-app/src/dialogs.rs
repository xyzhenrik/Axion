//! The page's dialogs as data: JavaScript alert / confirm / prompt, "Leave site?", HTTP logins,
//! the certificate error interstitial and the client certificate picker. What each dialog says
//! comes from `crate::browser::dialogs` as a [`SheetView`]; the kit draws it
//! (`browser/screens/dialogs.rs`: an alert, or a sheet when it lists details or choices). The
//! pure rules (queueing, flood protection, message cutting) are here and tested.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use axion_compositor::Icon;
use axion_engine::{DialogId, ViewId};

/// How a button looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Plain,
    /// Red.
    Destructive,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ButtonSpec {
    pub text: String,
    pub tone: Tone,
}

impl ButtonSpec {
    pub fn new(text: impl Into<String>, tone: Tone) -> Self {
        Self { text: text.into(), tone }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldSpec {
    pub placeholder: String,
    /// A password: bullets.
    pub secret: bool,
    pub text: String,
}

/// One row of a list the user picks from.
#[derive(Clone, Debug, PartialEq)]
pub struct ChoiceSpec {
    pub title: String,
    pub subtitle: String,
}

/// What the dialog shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetView {
    pub icon: Option<Icon>,
    pub warning: bool,
    pub title: String,
    /// Paragraphs under the title (the page's message first).
    pub lines: Vec<String>,
    /// A panel of "name  value" rows (certificate details).
    pub details: Vec<(String, String)>,
    pub fields: Vec<FieldSpec>,
    pub choices: Vec<ChoiceSpec>,
    pub selected: Option<usize>,
    /// A check row ("Don't show more dialogs") and whether it is ticked.
    pub toggle: Option<(String, bool)>,
    pub buttons: Vec<ButtonSpec>,
    /// Buttons one above the other (long labels, three or more).
    pub stacked: bool,
    pub wide: bool,
}

impl SheetView {
    /// The button Return chooses: the first accent one (else the first).
    pub fn primary(&self) -> usize {
        self.buttons.iter().position(|b| b.tone == Tone::Accent).unwrap_or(0)
    }

    /// Shown as a sheet (details or a list to pick from), else as an alert.
    pub fn is_sheet(&self) -> bool {
        !self.details.is_empty() || !self.choices.is_empty()
    }
}

/// What the user did in the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetAction {
    Button(usize),
    Choice(usize),
}

// ---- pure rules -------------------------------------------------------------------------

/// Cuts a page's dialog text to `max` characters (on a character boundary), marking the cut.
pub fn cut_message(text: &str, max: usize) -> String {
    let max = max.max(1);
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(max).collect();
    cut.push('…');
    cut
}

/// "example.com" out of an origin or URL, for the dialog's title.
pub fn origin_host(origin: &str) -> String {
    let rest = origin.split_once("://").map_or(origin, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    authority.to_owned()
}

/// Counts the dialogs a view opens in a row, to offer "prevent more dialogs" once a page
/// overdoes it.
#[derive(Debug, Default)]
pub struct FloodGuard {
    recent: VecDeque<Instant>,
    /// Dialogs of this view are dismissed unseen until the page navigates.
    muted: bool,
}

impl FloodGuard {
    /// A dialog is about to be shown at `now`: whether the sheet should offer to stop more
    /// (`after` dialogs within `window`; `after == 0` never offers).
    pub fn record(&mut self, now: Instant, after: u32, window: Duration) -> bool {
        while self.recent.front().is_some_and(|t| now.duration_since(*t) > window) {
            self.recent.pop_front();
        }
        self.recent.push_back(now);
        after > 0 && self.recent.len() > after as usize
    }

    pub fn mute(&mut self) {
        self.muted = true;
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// The page navigated: a new page starts clean.
    pub fn reset(&mut self) {
        self.recent.clear();
        self.muted = false;
    }
}

/// The dialogs waiting for the sheet (it shows one at a time).
#[derive(Debug, Default)]
pub struct DialogQueue<T> {
    items: VecDeque<(ViewId, DialogId, T)>,
}

impl<T> DialogQueue<T> {
    pub fn new() -> Self {
        Self { items: VecDeque::new() }
    }

    pub fn push(&mut self, view: ViewId, id: DialogId, item: T) {
        self.items.push_back((view, id, item));
    }

    /// The first dialog of `view` (shown when its tab is the active one), if any.
    pub fn first_of(&self, view: ViewId) -> Option<&(ViewId, DialogId, T)> {
        self.items.iter().find(|(v, ..)| *v == view)
    }

    pub fn take(&mut self, view: ViewId, id: DialogId) -> Option<T> {
        let at = self.items.iter().position(|(v, i, _)| *v == view && *i == id)?;
        self.items.remove(at).map(|(_, _, t)| t)
    }

    /// Removes every dialog of `view`.
    pub fn take_view(&mut self, view: ViewId) -> Vec<(DialogId, T)> {
        let mut gone = Vec::new();
        let mut kept = VecDeque::new();
        for (v, id, item) in self.items.drain(..) {
            if v == view {
                gone.push((id, item));
            } else {
                kept.push_back((v, id, item));
            }
        }
        self.items = kept;
        gone
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_messages_are_cut_on_characters() {
        assert_eq!(cut_message("short", 10), "short");
        assert_eq!(cut_message("äöüäöü", 3), "äöü…");
        assert_eq!(cut_message("abc", 0), "a…");
    }

    #[test]
    fn hosts_of_origins() {
        assert_eq!(origin_host("https://example.com"), "example.com");
        assert_eq!(origin_host("https://example.com:8443/path?q"), "example.com:8443");
        assert_eq!(origin_host("example.com"), "example.com");
        assert_eq!(origin_host(""), "");
    }

    #[test]
    fn flood_guard_offers_after_n_dialogs_in_the_window() {
        let mut g = FloodGuard::default();
        let t0 = Instant::now();
        let w = Duration::from_secs(10);
        assert!(!g.record(t0, 3, w));
        assert!(!g.record(t0 + Duration::from_secs(1), 3, w));
        assert!(!g.record(t0 + Duration::from_secs(2), 3, w));
        assert!(g.record(t0 + Duration::from_secs(3), 3, w));
        // Old dialogs fall out of the window.
        assert!(!g.record(t0 + Duration::from_secs(30), 3, w));
        // Zero never offers.
        let mut g = FloodGuard::default();
        for i in 0..10 {
            assert!(!g.record(t0 + Duration::from_millis(i), 0, w));
        }
        g.mute();
        assert!(g.is_muted());
        g.reset();
        assert!(!g.is_muted());
    }

    #[test]
    fn queue_keeps_order_and_removes_by_view() {
        let mut q = DialogQueue::new();
        q.push(ViewId(1), DialogId(1), "a");
        q.push(ViewId(2), DialogId(2), "b");
        q.push(ViewId(1), DialogId(3), "c");
        assert_eq!(q.first_of(ViewId(1)).map(|f| f.2), Some("a"));
        assert_eq!(q.first_of(ViewId(2)).map(|f| f.2), Some("b"));
        assert_eq!(q.take(ViewId(2), DialogId(2)), Some("b"));
        assert_eq!(q.take(ViewId(2), DialogId(2)), None);
        let gone = q.take_view(ViewId(1));
        assert_eq!(gone.len(), 2);
        assert!(q.is_empty());
    }

    #[test]
    fn the_primary_button_is_the_accent_one_and_details_make_a_sheet() {
        let view = SheetView {
            buttons: vec![ButtonSpec::new("Cancel", Tone::Plain), ButtonSpec::new("OK", Tone::Accent)],
            ..SheetView::default()
        };
        assert_eq!(view.primary(), 1);
        assert!(!view.is_sheet());
        let details = SheetView { details: vec![("Issuer".into(), "CN=x".into())], ..view };
        assert!(details.is_sheet());
    }
}
