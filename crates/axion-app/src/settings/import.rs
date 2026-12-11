//! The "Import from another browser" group of Data & Downloads: the browsers found on this
//! machine (with their profiles and what they hold), what to import from them, the Import
//! button with its result, importing from a file, and the pointer to the Passwords page.

#![allow(dead_code)] // Logic of a pane E6b–d rebuild on the kit: unused until they do.

/// What the browser asks of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportRequest {
    /// Import these browser profiles (indexes into the listed ones).
    Run { sources: Vec<usize>, bookmarks: bool, history: bool, icons: bool },
    /// Pick a bookmarks file to import.
    ChooseFile,
}

/// A detected browser profile as the group lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportSource {
    /// "Google Chrome · Person 1".
    pub label: String,
    pub bookmarks: Option<usize>,
    pub history: Option<usize>,
}

/// The result line under the group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportStatus {
    pub text: String,
    pub error: bool,
}

/// What the group shows and the choices made in it.
#[derive(Clone, Debug)]
pub struct ImportView {
    /// `None` while the browsers are being looked for.
    pub sources: Option<Vec<ImportSource>>,
    pub selected: Vec<bool>,
    pub bookmarks: bool,
    pub history: bool,
    /// Site icons come along (starts as `import.favicons`).
    pub icons: bool,
    /// An import is running.
    pub busy: bool,
    /// Without a history database nothing can be imported.
    pub available: bool,
    pub status: Option<ImportStatus>,
}

impl Default for ImportView {
    fn default() -> Self {
        Self {
            sources: None,
            selected: Vec::new(),
            bookmarks: true,
            history: true,
            icons: true,
            busy: false,
            available: true,
            status: None,
        }
    }
}

impl ImportView {
    /// Whether the Import button can be pressed.
    pub fn can_run(&self) -> bool {
        self.available && !self.busy && (self.bookmarks || self.history) && self.selected.iter().any(|&s| s)
    }
}

/// "3 bookmarks · 4 history entries" for what a profile holds.
pub fn describe(source: &ImportSource) -> String {
    let mut parts = Vec::new();
    if let Some(n) = source.bookmarks {
        parts.push(crate::import::bookmarks_text(n));
    }
    if let Some(n) = source.history {
        parts.push(crate::import::history_text(n));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_needs_a_source_and_a_kind() {
        let mut view = ImportView { selected: vec![true, false], ..ImportView::default() };
        assert!(view.can_run());
        view.bookmarks = false;
        assert!(view.can_run());
        view.history = false;
        assert!(!view.can_run());
        view.history = true;
        view.selected = vec![false, false];
        assert!(!view.can_run());
        view.selected = vec![true];
        view.busy = true;
        assert!(!view.can_run());
        view.busy = false;
        view.available = false;
        assert!(!view.can_run());
    }

    #[test]
    fn profiles_are_described_by_their_counts() {
        let source = |bookmarks, history| ImportSource { label: String::new(), bookmarks, history };
        assert_eq!(describe(&source(Some(3), Some(1))), "3 bookmarks · 1 history entry");
        assert_eq!(describe(&source(Some(1), None)), "1 bookmark");
        assert_eq!(describe(&source(None, None)), "");
    }
}
