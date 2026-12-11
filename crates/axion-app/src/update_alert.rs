//! The updater's alert: asks before anything is changed ("Update Axion to 0.2.0?"),
//! then shows what happens (a progress bar for downloads, a log panel for the commands of a
//! source update) and ends with Relaunch or the reason it failed. One alert whose content is
//! rebuilt for every state (see [`AlertView`]); the texts and states come from `update.rs`.
//! The same alert asks the restart notice's, the GPU setting's and the History sheet's
//! confirmations.

use axion_compositor::Icon;

/// The log panel shows this many of the newest output lines.
pub const LOG_LINES: usize = 10;

/// A click in the alert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertAction {
    Primary,
    Secondary,
    /// Esc (when the alert is dismissable).
    Backdrop,
}

/// How a button looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Plain,
    /// Red (Delete).
    Destructive,
}

/// What the alert shows now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AlertView {
    pub icon: Option<Icon>,
    pub title: String,
    /// Paragraphs under the title.
    pub lines: Vec<String>,
    /// Output of the commands being run (the panel shows when `show_log`).
    pub log: Vec<String>,
    pub show_log: bool,
    /// A bar from 0 to 1, for a download of known size.
    pub progress: Option<f32>,
    /// A line under the bar or log ("Downloading… 12 of 45 MB").
    pub status: Option<String>,
    pub primary: Option<(String, Tone)>,
    pub secondary: Option<String>,
    /// The title is an error (red icon).
    pub error: bool,
    /// Escape and a click outside close the alert.
    pub dismissable: bool,
}

/// The alert as shown (`None`: closed). The kit draws it (`browser/screens/alerts.rs`).
#[derive(Default)]
pub struct UpdateAlert {
    view: Option<AlertView>,
}

impl UpdateAlert {
    pub fn is_open(&self) -> bool {
        self.view.is_some()
    }

    /// Whether Escape may close the alert now.
    pub fn is_dismissable(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.dismissable)
    }

    pub fn view(&self) -> Option<&AlertView> {
        self.view.as_ref()
    }

    /// Shows `view`: opens the alert, or replaces its content while it is open.
    pub fn show(&mut self, view: AlertView) {
        self.view = Some(view);
    }

    pub fn close(&mut self) {
        self.view = None;
    }
}
