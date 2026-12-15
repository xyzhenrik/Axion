//! The Reading List in the browser: saving pages to it (keymap `add_to_reading_list`, the tab,
//! page and share menus), the sidebar panel's rows (unread dot, favicon, title, host) and what
//! the rows and their menu do (open, mark read or unread, remove, Clear Read Items). The list
//! itself lives in `axion-store`.

use axion_store::{ReadingFilter, ReadingItem};

use super::*;
use crate::chrome::PanelItem;

/// The Reading List panel's clear button and its confirmation.
pub(super) const CLEAR_READ: &str = tr_mark("Clear Read Items");
/// Row actions have ids for at most this many rows (`chrome::ChromeAction`'s ranges).
const MAX_PANEL_ROWS: usize = 1000;

/// The panel's rows: the unread pages first, then the read ones (each newest first), under
/// "Unread" and "Read" headings when both kinds are listed. A row's button marks it read or
/// unread, its × removes it.
pub(super) fn panel_items(items: Vec<ReadingItem>) -> Vec<PanelItem> {
    let (unread, read): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| !i.is_read());
    let headings = !unread.is_empty() && !read.is_empty();
    let row = |(n, item): (usize, ReadingItem), heading: &str| {
        let is_read = item.is_read();
        PanelItem {
            detail: display_host(&item.url),
            title: item.title,
            url: item.url,
            section: (headings && n == 0).then(|| heading.to_owned()),
            deletable: true,
            buttons: vec![if is_read { Icon::EyeOff } else { Icon::Eye }],
            unread: Some(!is_read),
            ..PanelItem::default()
        }
    };
    let unread_rows = unread.into_iter().enumerate().map(|r| row(r, tr("Unread")));
    let read_rows = read.into_iter().enumerate().map(|r| row(r, tr("Read")));
    unread_rows.chain(read_rows).collect()
}

/// Whether `url` can go on the reading list (a web page: http or https).
pub(crate) fn can_save(url: &str) -> bool {
    crate::page_menu::is_reading_list_address(url)
}

impl Browser {
    /// The rows of the Reading List panel for `query` (empty: every page).
    pub(super) fn reading_panel_items(&self, query: &str) -> Vec<PanelItem> {
        let Some(store) = self.store.as_ref() else { return Vec::new() };
        let sidebar = &self.config.sidebar;
        let filter = if sidebar.reading_list_show_read { ReadingFilter::All } else { ReadingFilter::Unread };
        let limit = (sidebar.reading_list_rows as usize).min(MAX_PANEL_ROWS);
        match store.reading_list(filter, query, limit) {
            Ok(items) => panel_items(items),
            Err(e) => {
                tracing::error!("reading the reading list failed: {e}");
                Vec::new()
            }
        }
    }

    /// Whether the panel's Clear Read Items button is shown.
    pub(super) fn reading_has_read(&self) -> bool {
        self.config.sidebar.reading_list_show_read
            && self.store.as_ref().is_some_and(|s| {
                s.reading_list(ReadingFilter::All, "", usize::MAX)
                    .is_ok_and(|items| items.iter().any(ReadingItem::is_read))
            })
    }

    /// Saves `url` to the reading list (`title` may be empty: the page's title fills it in when
    /// it is opened). The open panel shows it at once.
    pub(super) fn add_to_reading_list(&mut self, url: &str, title: &str) {
        let Some(store) = self.store.as_ref() else { return };
        if !can_save(url) {
            return;
        }
        match store.add_reading_item(url, title, None, unix_now()) {
            Ok(Some((id, added))) => tracing::info!(id, added, "saved to the reading list"),
            Ok(None) => {}
            Err(e) => tracing::error!("saving to the reading list failed: {e}"),
        }
        self.reading_list_changed();
    }

    /// The keymap's `add_to_reading_list` (and the menus' "Add to Reading List"): the shown page.
    pub(super) fn add_active_to_reading_list(&mut self) {
        let Some(tab) = self.tabs.active() else { return };
        let (url, title) = (tab.url.clone(), tab.label());
        self.add_to_reading_list(&url, &title);
    }

    /// Marks the page saved for `url` read or unread.
    pub(super) fn set_reading_read(&mut self, url: &str, read: bool) {
        let Some(store) = self.store.as_ref() else { return };
        let result = match store.reading_item_for(url) {
            Ok(Some(item)) => store.set_reading_read(item.id, read, unix_now()).map(|_| ()),
            Ok(None) => Ok(()),
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            tracing::error!("marking a reading list page failed: {e}");
        }
        self.reading_list_changed();
    }

    /// Whether the page saved for `url` is read.
    pub(super) fn reading_is_read(&self, url: &str) -> bool {
        self.store.as_ref().and_then(|s| s.reading_item_for(url).ok().flatten()).is_some_and(|i| i.is_read())
    }

    /// Flips the read state of the page saved for `url`.
    pub(super) fn toggle_reading_read(&mut self, url: &str) {
        let read = self.reading_is_read(url);
        self.set_reading_read(url, !read);
    }

    pub(super) fn remove_from_reading_list(&mut self, url: &str) {
        let Some(store) = self.store.as_ref() else { return };
        let result = match store.reading_item_for(url) {
            Ok(Some(item)) => store.remove_reading_item(item.id).map(|_| ()),
            Ok(None) => Ok(()),
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            tracing::error!("removing a reading list page failed: {e}");
        }
        self.reading_list_changed();
    }

    pub(super) fn clear_read_reading_items(&mut self) {
        if let Some(store) = self.store.as_ref() {
            match store.clear_read_reading_items() {
                Ok(n) => tracing::info!(removed = n, "cleared the read reading list pages"),
                Err(e) => tracing::error!("clearing the read reading list pages failed: {e}"),
            }
        }
        self.reading_list_changed();
    }

    /// Opens a page of the reading list in the current tab (marking it read, unless
    /// `sidebar.reading_list_mark_read_on_open` is off).
    pub(super) fn open_reading_item(&mut self, url: &str) {
        if self.config.sidebar.reading_list_mark_read_on_open {
            self.set_reading_read(url, true);
        }
        self.navigate_to(url.to_owned());
    }

    /// A page's title arrived: a reading list page saved without one takes it.
    pub(super) fn reading_title_changed(&mut self, url: &str, title: &str) {
        let changed =
            self.store.as_ref().is_some_and(|s| s.set_reading_title_if_empty(url, title).unwrap_or(false));
        if changed {
            self.reading_list_changed();
        }
    }

    /// Capture aids (`--open=`): "reading-list" opens the panel, "reading-add-tabs" saves every
    /// tab of the shown set, "reading-read:N" marks the panel's row N read. Returns whether
    /// `aid` was one of them.
    pub(super) fn reading_list_aid(&mut self, aid: &str) -> bool {
        match aid {
            "reading-list" => {
                if !self.chrome.sidebar_open() {
                    self.chrome.toggle_sidebar();
                    self.update_layout();
                }
                self.show_panel(Panel::ReadingList);
            }
            "reading-add-tabs" => {
                let pages: Vec<(String, String)> =
                    self.tabs.all().iter().map(|t| (t.url.clone(), t.label())).collect();
                for (url, title) in pages {
                    self.add_to_reading_list(&url, &title);
                }
            }
            row if row.starts_with("reading-read:") => {
                let url =
                    row["reading-read:".len()..].parse::<usize>().ok().and_then(|i| self.panel_urls.get(i));
                if let Some(url) = url.cloned() {
                    self.set_reading_read(&url, true);
                }
            }
            _ => return false,
        }
        tracing::info!(aid, "test aid: reading list");
        true
    }

    /// The reading list changed: the open panel shows it.
    fn reading_list_changed(&mut self) {
        if let Some((Panel::ReadingList, _)) = self.panel {
            self.show_panel_with(Panel::ReadingList, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i64, url: &str, read: bool) -> ReadingItem {
        ReadingItem {
            id,
            url: url.to_owned(),
            title: format!("Page {id}"),
            added_at: 100 - id,
            read_at: read.then_some(200),
            preview: None,
            position: id,
        }
    }

    #[test]
    fn rows_list_unread_first_under_headings() {
        let rows = panel_items(vec![
            item(1, "https://www.a.example/x", true),
            item(2, "https://b.example/", false),
            item(3, "https://c.example/", false),
        ]);
        let urls: Vec<&str> = rows.iter().map(|r| r.url.as_str()).collect();
        assert_eq!(urls, ["https://b.example/", "https://c.example/", "https://www.a.example/x"]);
        let sections: Vec<Option<&str>> = rows.iter().map(|r| r.section.as_deref()).collect();
        assert_eq!(sections, [Some("Unread"), None, Some("Read")]);
        assert_eq!(rows.iter().map(|r| r.unread).collect::<Vec<_>>(), [Some(true), Some(true), Some(false)]);
        assert_eq!(rows[0].buttons, [Icon::Eye]);
        assert_eq!(rows[2].buttons, [Icon::EyeOff]);
        assert!(rows.iter().all(|r| r.deletable));
        assert_eq!(rows[2].detail, display_host("https://www.a.example/x"));
    }

    #[test]
    fn one_kind_has_no_headings() {
        let rows =
            panel_items(vec![item(1, "https://a.example/", false), item(2, "https://b.example/", false)]);
        assert!(rows.iter().all(|r| r.section.is_none()));
        assert!(panel_items(Vec::new()).is_empty());
    }

    #[test]
    fn only_web_pages_are_saved() {
        assert!(can_save("https://a.example/"));
        assert!(can_save("http://a.example/"));
        assert!(can_save("HTTPS://A.example/"));
        assert!(!can_save("file:///home/x.html"));
        assert!(!can_save("ftp://a.example/"));
        assert!(!can_save("axion:settings"));
        assert!(!can_save("about:blank"));
        assert!(!can_save(""));
    }
}
